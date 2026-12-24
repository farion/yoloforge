use super::*;
use factory_core::statistics::*;
use std::collections::{BTreeMap,BTreeSet};
#[path="statistics_intervals.rs"]
mod intervals;

pub(super) fn user_prompt(tx:&Transaction<'_>,request:RequestId,kind:&str,id:&str)->Result<()> {
    let (table,column,work)=match kind {
        "intent"=>("statistics_intent_prompts","ticket_id","intent_prompt"),
        "chat"=>("statistics_chat_prompts","direct_id","chat_prompt"),
        _=>return Err(StoreError::Invalid("Invalid prompt statistics scope")),
    };
    if tx.execute(&format!("INSERT INTO {table}(request_id,{column},created_ms) VALUES($1,$2,$3) ON CONFLICT DO NOTHING"),
        params![request.to_string(),id,super::super::unix_ms()])?>0 {
        tx.execute("INSERT INTO statistics_work(kind,source) VALUES($1,$2)
            ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision",
            params![work,request.to_string()])?;
    }
    Ok(())
}
pub(super) fn user_prompt_for_command(tx:&Transaction<'_>,request:RequestId,command:CommandId)->Result<()> {
    for (kind,id) in scopes(tx,command)? {user_prompt(tx,request,&kind,&id)?;}
    Ok(())
}

pub(super) fn scopes(tx: &Connection, command: CommandId) -> Result<Vec<(String, String)>> {
    let rows = tx.prepare("SELECT 'intent',t.id FROM commands c JOIN streams s ON s.id=c.stream_id
        LEFT JOIN command_agents a ON a.command_id=c.id JOIN tickets t ON t.project_id=s.project_id
        WHERE c.id=$1 AND
          (t.id=a.review_of OR (NULLIF(c.intent_key,'') IS NOT NULL AND t.key=c.intent_key)
            OR t.execution_command=c.id OR (NULLIF(c.intent_key,'') IS NULL AND t.id=(
              SELECT min(ticket_id) FROM stream_tickets WHERE stream_id=c.stream_id HAVING count(*)=1)))
        UNION SELECT 'chat',d.id FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
        JOIN directs d ON d.root_command_id=COALESCE(a.continuation_root,c.id) WHERE c.id=$1")?
        .query_map([command.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<pg::Result<Vec<_>>>()?;
    Ok(rows)
}

pub(super) fn replace(tx: &Transaction<'_>, scope: &(String,String), source: &str,
    order: u64, revision: u64, observation: &Observation) -> Result<bool> {
    let previous: Option<(u64,u64,u64)> = tx.query_row(
        "SELECT id,source_order,source_revision FROM statistics_sources
         WHERE scope_kind=$1 AND scope_id=$2 AND source=$3 FOR UPDATE",
        params![scope.0,scope.1,source], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    // A continuation can archive old conversation data after a newer turn.
    if !accepts_source(previous.map(|(_,o,r)|(o,r)),(order,revision)) { return Ok(false); }
    tx.execute("INSERT INTO statistics_scopes VALUES($1,$2,$3,$4) ON CONFLICT(kind,id) DO NOTHING",
        params![scope.0,scope.1,STATISTICS_VERSION,super::super::unix_ms()])?;
    let id = if let Some((id,_,_)) = previous {
        tx.execute("UPDATE statistics_sources SET source_order=$2,source_revision=$3,version=$4
            WHERE id=$1 AND (source_order,source_revision,version) IS DISTINCT FROM ($2,$3,$4)",
            params![id,order,revision,STATISTICS_VERSION])?;
        id
    } else {
        tx.query_row("INSERT INTO statistics_sources(scope_kind,scope_id,source,source_order,source_revision,version)
            VALUES($1,$2,$3,$4,$5,$6) RETURNING id",
            params![scope.0,scope.1,source,order,revision,STATISTICS_VERSION], |r|r.get(0))?
    };
    let old=tx.prepare("SELECT section,metric,dimension,amount::text FROM statistics_values WHERE source_id=$1")?
        .query_map([id],|r|Ok(((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?),r.get::<_,String>(3)?)))?
        .collect::<pg::Result<BTreeMap<_,_>>>()?;
    let mut new: BTreeMap<_,_>=observation.counts.iter().map(|(key,value)|(key.clone(),value.to_string())).collect();
    if let Some(cost) = observation.reported_cost_usd {
        new.insert(("cost".into(),"reported_usd".into(),"".into()),cost.to_string());
    }
    // Workflow/open-interval sources carry no file material. Their identical
    // observations must not rewrite segments or publish statistics.updated.
    // Message/native fact sources may contain corrected files at equal counts.
    if source.starts_with("execution/") || source.starts_with("workflow/")
        || source.starts_with("activity/open/") || source.starts_with("native/open/") {
        let intervals=tx.prepare("SELECT kind,start_ms,end_ms FROM statistics_intervals
            WHERE source_id=$1 ORDER BY position")?
            .query_map([id],|r|Ok(Interval {kind:r.get(0)?,start:r.get(1)?,end:r.get(2)?}))?
            .collect::<pg::Result<Vec<_>>>()?;
        if old==new && intervals==observation.intervals {return Ok(false);}
    }
    for change in metric_changes(&old,&new) {
        let (section,metric,dimension)=change.key;
        let before=change.before.as_ref();
        let after=change.after.as_ref();
        tx.execute("INSERT INTO statistics_totals(scope_kind,scope_id,section,metric,dimension,amount,observations)
            VALUES($1,$2,$3,$4,$5,$6::numeric-$7::numeric,$8)
            ON CONFLICT(scope_kind,scope_id,section,metric,dimension) DO UPDATE
            SET amount=statistics_totals.amount+excluded.amount,
                observations=statistics_totals.observations+excluded.observations",
            params![scope.0,scope.1,section,metric,dimension,after.map_or("0",String::as_str),
                before.map_or("0",String::as_str),i64::from(after.is_some())-i64::from(before.is_some())])?;
        if let Some(amount)=after {
            tx.execute("INSERT INTO statistics_values VALUES($1,$2,$3,$4,$5::numeric)
                ON CONFLICT(source_id,section,metric,dimension) DO UPDATE SET amount=excluded.amount",
                params![id,section,metric,dimension,amount])?;
        } else {
            tx.execute("DELETE FROM statistics_values WHERE source_id=$1 AND section=$2 AND metric=$3 AND dimension=$4",
                params![id,section,metric,dimension])?;
        }
    }
    tx.execute("DELETE FROM statistics_totals WHERE scope_kind=$1 AND scope_id=$2 AND observations=0",params![scope.0,scope.1])?;
    intervals::replace(tx,scope,id,&observation.intervals)?;
    tx.execute("DELETE FROM statistics_intervals WHERE source_id=$1", [id])?;
    for (position, interval) in observation.intervals.iter().enumerate() {
        tx.execute("INSERT INTO statistics_intervals VALUES($1,$2,$3,$4,$5)",
            params![id,position,interval.kind,interval.start,interval.end])?;
    }
    Ok(true)
}

impl Store {
    /// Dedicated background consumer. Bounded source pages, no external calls,
    /// no request-time computation. Queue removal and projection commit together.
    pub fn refresh_statistics_step(&self) -> Result<usize> {
        let Some(mut db) = self.0.try_projection() else {return Err(StoreError::WorkConflict);};
        let tx = db.projection_transaction()?;
        let locked: bool = tx.query_row("SELECT pg_try_advisory_xact_lock(74320152)", [], |r|r.get(0))?;
        if !locked { return Err(StoreError::WorkConflict); }
        prepare_projection(&tx)?;
        let live_work = tx.prepare("SELECT kind,source,revision FROM statistics_work ORDER BY
            CASE kind WHEN 'intent_prompt' THEN 0 WHEN 'chat_prompt' THEN 0 WHEN 'command' THEN 1 ELSE 2 END,
            CASE WHEN kind='archive' THEN source::bigint ELSE 0 END DESC,source LIMIT 16")?
            .query_map([], |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,u64>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut work=live_work.iter().map(|(kind,key,_)|(kind.clone(),key.clone())).collect::<Vec<_>>();
        backfill_page(&tx,&mut work)?;
        let mut changed = BTreeSet::new();
        for (kind,key) in &work {
            if kind == "archive" {
                let sequence: u64 = key.parse().map_err(|_|StoreError::Internal)?;
                let header: Option<(String,String,Option<String>,u64)> = tx.query_row(
                    "SELECT command_id,message_id,child_session_id,sample_revision FROM archive_messages WHERE sequence=$1",
                    [sequence], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
                if let Some((command_id,message_id,child,revision)) = header {
                    let id = command_id.parse().map_err(|_|StoreError::Internal)?;
                    let header:Option<(u64,String,u64,String,String)>=tx.query_row(
                        "SELECT c.rowid,c.stream_id,c.created_ms::text,COALESCE(NULLIF(a.role,''),'work'),
                            COALESCE(a.continuation_root,c.id) FROM commands c
                         LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=$1",
                        [command_id],|r|Ok((r.get(0)?,r.get(1)?,
                            r.get::<_,String>(2)?.parse().map_err(|_|pg::Error::Conversion)?,r.get(3)?,r.get(4)?))).optional()?;
                    if let Some((order,stream,created,role,root_command))=header {
                        let mut messages = super::structured_storage::archive_messages_by_sequences(&tx,&[sequence])?;
                        if let Some(message) = messages.remove(&sequence) {
                            let factory = if child.is_some() { None } else {
                                // The native message identity binds the original prompt to
                                // its originating execution, not the latest archive owner.
                                let origin=if let Some(id)=message_id.strip_prefix("msg_factory_")
                                    .and_then(|id|id.parse::<CommandId>().ok()) {
                                    tx.query_row("SELECT EXISTS(SELECT 1 FROM command_agents WHERE command_id=$1)",
                                        [id.to_string()],|r|r.get::<_,bool>(0))?
                                } else {false};
                                // Initial prompts are counted on input receipt,
                                // before an archive or LLM result exists.
                                let received=if let Some(request)=message_id.strip_prefix("msg_factory_queue_")
                                    .and_then(|id|id.parse::<RequestId>().ok()) {
                                    tx.query_row("SELECT EXISTS(SELECT 1 FROM statistics_intent_prompts WHERE request_id=$1
                                        UNION ALL SELECT 1 FROM statistics_chat_prompts WHERE request_id=$1)",
                                        [request.to_string()],|r|r.get::<_,bool>(0))?
                                } else {false};
                                if origin || received {None} else {Some(false)}
                            };
                            let mut observation = observe_message(&message,&role,factory);
                            let root:Option<String>=tx.query_row("SELECT r.workspace_path FROM commands c
                                JOIN command_results r ON r.command_id=c.id WHERE c.stream_id=$1
                                AND c.kind='prepare_workspace' AND c.created_ms<=$2 AND r.workspace_path IS NOT NULL
                                ORDER BY c.rowid DESC LIMIT 1",params![stream,created],
                                |r|r.get(0)).optional()?;
                            let native_root=agent_session_id(root_command.parse().map_err(|_|StoreError::Internal)?);
                            let native_session=child.as_deref().unwrap_or(&native_root);
                            let tool_ids=message["content"].as_array().into_iter().flatten()
                                .chain(message["parts"].as_array().into_iter().flatten())
                                .filter(|p|p["type"]=="tool").filter_map(|p|p["id"].as_str().map(str::to_owned))
                                .collect::<BTreeSet<_>>();
                            let captured=tx.prepare("SELECT DISTINCT tool_id FROM statistics_native_events
                                WHERE session_id=$1 AND tool_id=ANY($2::text[])")?
                                .query_map(params![native_session,tool_ids.into_iter().collect::<Vec<_>>()],|r|r.get::<_,String>(0))?
                                .collect::<pg::Result<BTreeSet<_>>>()?;
                            factory_core::statistics_native::captured_file_coverage(&message,&captured,&mut observation);
                            let files=file_observations(&message,root.as_deref()).into_iter()
                                .filter(|f|!captured.contains(&f.tool_id)).collect::<Vec<_>>();
                            for file in &files {
                                if !file.binary() {
                                    let ty=file_type(&file.path,false);
                                    let (added,removed)=file.delta();
                                    for dimension in ["",ty.as_str()] {
                                        observation.count("files","volume_added",dimension,added);
                                        observation.count("files","volume_removed",dimension,removed);
                                    }
                                }
                            }
                            let source = message_source(&native_root,child.as_deref(),&message_id);
                            for scope in scopes(&tx,id)? {
                                if replace(&tx,&scope,&source,order,revision,&observation)? {
                                    replace_files(&tx,&scope,&source,Some(sequence),None,&files)?;
                                    changed.insert(scope);
                                }
                            }
                        }
                    }
                }
            } else if matches!(kind.as_str(),"intent_prompt"|"chat_prompt") {
                let (table,column,scope_kind)=if kind=="intent_prompt" {("statistics_intent_prompts","ticket_id","intent")}
                    else {("statistics_chat_prompts","direct_id","chat")};
                let ids=tx.prepare(&format!("SELECT {column} FROM {table} WHERE request_id=$1"))?
                    .query_map([key],|r|r.get::<_,String>(0))?.collect::<pg::Result<Vec<_>>>()?;
                for id in ids {
                    let scope=(scope_kind.to_owned(),id);
                    let mut observation=Observation::default();
                    observation.count("workflow","user_prompts","",1);
                    if replace(&tx,&scope,&format!("prompt/{key}"),0,0,&observation)? {changed.insert(scope);}
                }
            } else {
                let id = key.parse().map_err(|_|StoreError::Internal)?;
                if let Some(command) = super::command_storage::list_for_ids(&tx,&[id])?.pop() {
                    let implementation: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM validations WHERE source_id=$1)", [key], |r|r.get(0))?;
                    let review: Option<(Option<String>,u64)> = tx.query_row(
                        "SELECT followup,retired FROM validations WHERE reviewer_id=$1", [key],
                        |r|Ok((r.get(0)?,r.get(1)?))).optional()?;
                    let observation = workflow_observation(&command,review);
                    for scope in scopes(&tx,command.id)? {
                        if replace(&tx,&scope,&format!("execution/{key}"),0,0,&observation)? { changed.insert(scope.clone()); }
                        if implementation {
                            let mut round=Observation::default();
                            round.count("workflow","implementation_rounds","",1);
                            if replace(&tx,&scope,&format!("workflow/implementation/{key}"),0,0,&round)? {changed.insert(scope);}
                        }
                    }
                    if command.kind==CommandKind::RunAgent {
                        let after=tx.query_row("SELECT sequence FROM statistics_activity WHERE command_id=$1",
                            [command.id.to_string()],|r|r.get::<_,u64>(0)).optional()?.unwrap_or(0);
                        for event in event_headers(&tx,after,Some(command.id))? {
                            process_statistic_event(&tx,&event,&mut changed)?;
                        }
                    }
                }
            }
        }
        let mut activity_commands=consume_events(&tx,&mut changed)?;
        activity_commands.extend(work.iter().filter(|(kind,_)|kind=="command").map(|(_,id)|id.clone()));
        activity_commands.sort();
        activity_commands.dedup();
        update_open_activity(&tx,&mut changed,&activity_commands)?;
        super::statistics_native::consume(&tx,&mut changed,&activity_commands)?;
        consume_file_work(&tx,&mut changed)?;
        // Commit observations before acknowledging their source generations.
        // Busy source rows cannot invalidate this long-lived MVCC snapshot.
        for scope in changed {
            summarize(&tx,&scope)?;
        }
        tx.commit()?;
        if !live_work.is_empty() {
            let ack=db.projection_ack_transaction()?;
            ack.execute("DELETE FROM statistics_work w USING unnest($1::text[],$2::text[],$3::text[]) AS observed(kind,source,revision)
                WHERE w.kind=observed.kind AND w.source=observed.source AND w.revision=observed.revision::bigint",
                params![live_work.iter().map(|(kind,_,_)|kind.clone()).collect::<Vec<_>>(),
                    live_work.iter().map(|(_,key,_)|key.clone()).collect::<Vec<_>>(),
                    live_work.iter().map(|(_,_,revision)|revision.to_string()).collect::<Vec<_>>()])?;
            ack.commit()?;
        }
        Ok(work.len())
    }

    pub fn publish_statistics_updates(&self)->Result<usize> {
        // An empty outbox is the common case. Do not acquire the global workflow
        // writer every statistics tick just to discover there is nothing to send.
        {
            let Some(db)=self.0.try_projection() else {return Err(StoreError::WorkConflict);};
            let pending:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM statistics_notifications)",
                [],|row|row.get(0))?;
            if !pending {return Ok(0);}
        }
        let Some(mut db)=self.0.try_write().map_err(|_|StoreError::Internal)? else {return Err(StoreError::WorkConflict);};
        let tx=db.transaction()?;
        let notifications=tx.prepare("SELECT scope_kind,scope_id,updated_ms FROM statistics_notifications
            ORDER BY queued_ms,scope_kind,scope_id LIMIT 16 FOR UPDATE SKIP LOCKED")?
            .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,u64>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (kind,id,updated) in &notifications {
            event(&tx,"statistics.updated",id.clone(),&Revision(*updated))?;
            tx.execute("DELETE FROM statistics_notifications WHERE scope_kind=$1 AND scope_id=$2",params![kind,id])?;
        }
        tx.commit()?;
        Ok(notifications.len())
    }

    /// Read only the prepared projection, including during initial backfill.
    pub fn statistics(&self, kind: &str, id: &str) -> Result<Statistics> {
        if !matches!(kind,"intent"|"chat") { return Err(StoreError::Invalid("Invalid statistics scope")); }
        let db = self.0.read().map_err(|_|StoreError::Internal)?;
        let updated = db.query_row("SELECT updated_ms FROM statistics_scopes WHERE kind=$1 AND id=$2",
            params![kind,id], |r|r.get(0)).optional()?;
        let rows = db.prepare("SELECT section,metric,dimension,amount::text FROM statistics_totals
            WHERE scope_kind=$1 AND scope_id=$2 ORDER BY section,metric,dimension")?
            .query_map(params![kind,id], |r|Ok(StatisticRow {
                section:r.get(0)?,metric:r.get(1)?,dimension:r.get(2)?,value:Some(r.get(3)?),
            }))?.collect::<pg::Result<Vec<_>>>()?;
        Ok(Statistics { version:STATISTICS_VERSION, file_types_version:FILE_TYPES_VERSION,updated_unix_ms:updated, rows })
    }
}

fn prepare_projection(tx:&Transaction<'_>)->Result<()> {
    let version:u32=tx.query_row("SELECT version FROM statistics_projection WHERE singleton",[],|r|r.get(0))?;
    if version==STATISTICS_VERSION {return Ok(());}
    // Only derived data is discarded. Authoritative requests, archives,
    // workflow history and ingress facts are never modified by a rebuild.
    tx.execute_batch("DELETE FROM statistics_sources; DELETE FROM statistics_scopes;
        DELETE FROM statistics_time_state; DELETE FROM statistics_time_segments;
        DELETE FROM statistics_activity; DELETE FROM statistics_native_waits; DELETE FROM statistics_native_activity; DELETE FROM statistics_file_work; DELETE FROM statistics_notifications;
        UPDATE statistics_event_cursor SET sequence=0;
        UPDATE statistics_projection SET archive_after=0,command_after=0,native_after=0,backfill_complete=false;")?;
    tx.execute("UPDATE statistics_projection SET version=$1 WHERE singleton",[STATISTICS_VERSION])?;
    // Ingress facts have no archive equivalent and must participate in rebuilds.
    tx.execute_batch("INSERT INTO statistics_work(kind,source)
        SELECT 'intent_prompt',request_id FROM statistics_intent_prompts
        UNION SELECT 'chat_prompt',request_id FROM statistics_chat_prompts ON CONFLICT DO NOTHING;")?;
    Ok(())
}

fn backfill_page(tx:&Transaction<'_>,work:&mut Vec<(String,String)>)->Result<()> {
    if work.len()>=16 {return Ok(());}
    let (archive_after,command_after,complete):(u64,u64,bool)=tx.query_row(
        "SELECT archive_after,command_after,backfill_complete FROM statistics_projection WHERE singleton",[],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if complete {return Ok(());}
    let archives=tx.prepare("SELECT sequence FROM archive_messages WHERE sequence>$1 ORDER BY sequence LIMIT $2")?
        .query_map(params![archive_after,16-work.len()],|r|r.get::<_,u64>(0))?.collect::<pg::Result<Vec<_>>>()?;
    let had_archives=!archives.is_empty();
    for sequence in &archives {
        let key=("archive".to_owned(),sequence.to_string());
        if !work.contains(&key) {work.push(key);}
    }
    if let Some(last)=archives.last() {
        tx.execute("UPDATE statistics_projection SET archive_after=$1 WHERE singleton",[*last])?;
    }
    if work.len()>=16 {return Ok(());}
    let commands=tx.prepare("SELECT rowid,id FROM commands WHERE rowid>$1 ORDER BY rowid LIMIT $2")?
        .query_map(params![command_after,16-work.len()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    for (_,id) in &commands {
        let key=("command".to_owned(),id.clone());
        if !work.contains(&key) {work.push(key);}
    }
    if let Some((last,_))=commands.last() {
        tx.execute("UPDATE statistics_projection SET command_after=$1 WHERE singleton",[*last])?;
    } else if !had_archives {
        tx.execute("UPDATE statistics_projection SET backfill_complete=true WHERE singleton",[])?;
    }
    Ok(())
}

fn workflow_observation(command: &RunnerCommand,
    review: Option<(Option<String>,u64)>) -> Observation {
    let factory=command.agent_spec.as_ref().map(|spec| {
        spec.user_prompt.as_ref().map(|prompt|prompt.is_empty()&&spec.images.is_empty()&&spec.files.is_empty())
            .unwrap_or_else(||!spec.manual_turn && !spec.discussion && matches!(spec.role.as_str(),
                "reviewer"|"orchestrator"|"orchestrator-question"|"orchestrator-memory"|
                "supervisor"|"memorizer"|"merger"|"approved-publication"))
    });
    let review_finished=review.is_some() && matches!(command.state,CommandState::Succeeded|CommandState::Failed);
    let aborted=review_finished && (command.agent_progress.as_ref().is_some_and(|p|p.phase==AgentPhase::Interrupted)
        || matches!(&command.result,Some(CommandOutput::Agent {agent}) if agent.phase==AgentPhase::Interrupted));
    observe_workflow(false,review_finished,factory,aborted)
}

fn summarize(tx: &Transaction<'_>, scope: &(String,String)) -> Result<()> {
    let now = super::super::unix_ms();
    tx.execute("INSERT INTO statistics_scopes VALUES($1,$2,$3,$4) ON CONFLICT(kind,id)
        DO UPDATE SET version=excluded.version,updated_ms=excluded.updated_ms",
        params![scope.0,scope.1,STATISTICS_VERSION,now])?;
    tx.execute("INSERT INTO statistics_notifications VALUES($1,$2,$3,$3) ON CONFLICT(scope_kind,scope_id)
        DO UPDATE SET updated_ms=excluded.updated_ms",params![scope.0,scope.1,now])?;
    Ok(())
}

pub(super) fn replace_files(tx:&Transaction<'_>,scope:&(String,String),source:&str,
    sequence:Option<u64>,native:Option<u64>,files:&[FileObservation])->Result<()> {
    let id:u64=tx.query_row("SELECT id FROM statistics_sources WHERE scope_kind=$1 AND scope_id=$2 AND source=$3",
        params![scope.0,scope.1,source],|r|r.get(0))?;
    let mut paths=tx.prepare("SELECT DISTINCT path FROM statistics_files WHERE source_id=$1")?
        .query_map([id],|r|r.get::<_,String>(0))?.collect::<pg::Result<BTreeSet<_>>>()?;
    tx.execute("DELETE FROM statistics_files WHERE source_id=$1",[id])?;
    for file in files {
        paths.insert(file.path.clone());
        let binary=file.binary();
        tx.execute("INSERT INTO statistics_files VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
            params![id,file.source_position,sequence,file.path,file_type(&file.path,binary),binary,
                file.complete.then(||file.measurement.as_ref().map_or_else(
                    ||format!("{}:{:x}",u8::from(file.before_exists),Sha256::digest(&file.before)),|m|m.before_hash.clone())),
                file.complete.then(||file.measurement.as_ref().map_or_else(
                    ||format!("{}:{:x}",u8::from(file.after_exists),Sha256::digest(&file.after)),|m|m.after_hash.clone())),
                file.at_ms,native,file.changed()])?;
    }
    for path in paths {
        tx.execute("INSERT INTO statistics_file_work VALUES($1,$2,$3) ON CONFLICT DO NOTHING",params![scope.0,scope.1,path])?;
    }
    Ok(())
}

fn summarize_file(tx:&Transaction<'_>,scope:&(String,String),path:&str)->Result<()> {
    struct File {sequence:Option<u64>,native:Option<u64>,final_boundary:bool,change_observed:Option<bool>,
        position:usize,path:String,ty:String,binary:bool,
        before:Option<String>,after:Option<String>}
    let files=tx.prepare("SELECT f.archive_sequence,f.position,f.path,f.file_type,f.\"binary\",f.before_hash,f.after_hash,f.native_event_id,
            COALESCE(e.kind='intent.final',false),f.change_observed
         FROM statistics_files f JOIN statistics_sources s ON s.id=f.source_id
         LEFT JOIN statistics_native_events e ON e.id=f.native_event_id
        WHERE s.scope_kind=$1 AND s.scope_id=$2 AND f.path=$3 ORDER BY f.at_ms,s.source_order,e.sequence,e.part,f.position")?
        .query_map(params![scope.0,scope.1,path],|r|Ok(File {sequence:r.get(0)?,position:r.get::<_,u64>(1)? as usize,
             path:r.get(2)?,ty:r.get(3)?,binary:r.get(4)?,before:r.get(5)?,after:r.get(6)?,native:r.get(7)?,
             final_boundary:r.get(8)?,change_observed:r.get(9)?}))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut observation=Observation::default();
    if files.is_empty() {
        replace(tx,scope,&format!("file/{path}"),0,0,&observation)?;
        return Ok(());
    }
    if files.iter().all(|file|file.final_boundary) {
        replace(tx,scope,&format!("file/{path}"),0,0,&observation)?;
        return Ok(());
    }
    if let Some(count)=observed_file_count(files.iter().filter(|file|!file.final_boundary).map(|file|file.change_observed)) {
        observation.count("files","volume_files","",count);
    }
    for ty in files.iter().filter(|file|!file.final_boundary&&file.change_observed==Some(true)).map(|f|f.ty.as_str()).collect::<BTreeSet<_>>() {
        observation.count("files","volume_files",ty,1);
    }
    // Only the two required existing source records per file are decoded.
    // Intervening observations already have prepared deltas and fingerprints.
        let first=&files[0];
        let last=&files[files.len()-1];
        if !factory_core::statistics_native::file_chain_complete(&files.iter().map(|file|
            factory_core::statistics_native::FileChainLink {before:file.before.clone(),after:file.after.clone(),
                final_boundary:file.final_boundary}).collect::<Vec<_>>()) {
            observation.count("coverage","files_without_contiguous_baseline","",1);
            replace(tx,scope,&format!("file/{path}"),0,0,&observation)?;
            return Ok(());
        }
        let local_summary:Option<(bool,u64,u64)>=tx.query_row("SELECT \"binary\",added,removed FROM statistics_local_file_summaries
            WHERE scope_kind=$1 AND scope_id=$2 AND path=$3 AND before_hash=$4 AND after_hash=$5
            ORDER BY revision DESC,runner_id LIMIT 1",params![scope.0,scope.1,path,first.before,last.after],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let binary=local_summary.as_ref().map_or(first.binary||last.binary,|summary|summary.0);
        let ty=file_type(&first.path,binary);
        let changed=first.before!=last.after;
        for dimension in ["",ty.as_str()] {observation.count("files","net_files",dimension,u64::from(changed));}
        if binary {
            replace(tx,scope,&format!("file/{path}"),0,0,&observation)?;
            return Ok(());
        }
        let load=|file:&File|->Result<FileObservation> {
            if let Some(native)=file.native {return super::statistics_native::file(tx,native,file.position);}
            let sequence=file.sequence.ok_or(StoreError::Internal)?;
            let mut messages=super::structured_storage::archive_messages_by_sequences(tx,&[sequence])?;
            let message=messages.remove(&sequence).ok_or(StoreError::Internal)?;
            file_observations(&message,None).get(file.position).cloned().ok_or(StoreError::Internal)
        };
         let initial=load(first)?;
         let final_file=load(last)?;
         if initial.measurement.is_some() || final_file.measurement.is_some() {
             if let Some((_,added,removed))=local_summary {
                 for dimension in ["",ty.as_str()] {
                     observation.count("files","net_added",dimension,added);
                     observation.count("files","net_removed",dimension,removed);
                 }
             } else {
                 observation.count("coverage","files_without_contiguous_baseline","",1);
             }
             replace(tx,scope,&format!("file/{path}"),0,0,&observation)?;
             return Ok(());
         }
         let net=FileObservation {measurement:None,source_position:0,tool_id:String::new(),path:first.path.clone(),before:initial.before,after:final_file.after,at_ms:0,
            before_exists:initial.before_exists,after_exists:final_file.after_exists,
            complete:true,reported_delta:None,reported_binary:false};
        let (added,removed)=net.delta();
        for dimension in ["",ty.as_str()] {
            observation.count("files","net_added",dimension,added);
            observation.count("files","net_removed",dimension,removed);
        }
    replace(tx,scope,&format!("file/{path}"),0,0,&observation)?;
    Ok(())
}

fn consume_file_work(tx:&Transaction<'_>,changed:&mut BTreeSet<(String,String)>)->Result<()> {
    let work=tx.prepare("SELECT scope_kind,scope_id,path FROM statistics_file_work ORDER BY scope_kind,scope_id,path LIMIT 16")?
        .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    for (kind,id,path) in work {
        let scope=(kind,id);
        summarize_file(tx,&scope,&path)?;
        tx.execute("DELETE FROM statistics_file_work WHERE scope_kind=$1 AND scope_id=$2 AND path=$3",params![scope.0,scope.1,path])?;
        changed.insert(scope);
    }
    Ok(())
}

struct StatisticEvent {
    sequence:u64,
    kind:String,
    aggregate:String,
    at:u64,
    command_kind:Option<CommandKind>,
    state:Option<CommandState>,
    phase:Option<AgentPhase>,
    command:Option<String>,
    source:Option<String>,
}

fn event_headers(tx:&Transaction<'_>,after:u64,command:Option<CommandId>)->Result<Vec<StatisticEvent>> {
    // Historical headers are authoritative typed event attributes. Never
    // reconstruct old command prompts/attachments just to read their phase.
    Ok(tx.prepare("SELECT sequence,kind,aggregate_id,created_unix_ms,command_kind,entity_state,agent_phase,command_id,source_command_id FROM events
         WHERE sequence>$1 AND (kind IN ('command.created','command.updated','validation.pending','validation.approved',
              'validation.rework_queued','validation.retry_queued'))
         AND ($2::text IS NULL OR (aggregate_id=$2 AND kind IN ('command.created','command.updated')))
         ORDER BY sequence LIMIT 64")?
        .query_map(params![after,command.map(|id|id.to_string())],|r|Ok(StatisticEvent {
            sequence:r.get(0)?,kind:r.get(1)?,aggregate:r.get(2)?,at:r.get(3)?,
            command_kind:r.get::<_,Option<String>>(4)?.map(|kind|super::command_storage::read_kind(&kind)).transpose()?,
            state:r.get::<_,Option<String>>(5)?.map(|state|super::command_storage::read_state(&state)).transpose()?,
            phase:r.get::<_,Option<String>>(6)?.map(|phase|super::command_storage::read_phase(&phase)).transpose()?,
            command:r.get(7)?,source:r.get(8)?,
        }))?.collect::<pg::Result<Vec<_>>>()?)
}

fn process_statistic_event(tx:&Transaction<'_>,event:&StatisticEvent,changed:&mut BTreeSet<(String,String)>)->Result<()> {
    if event.kind.starts_with("command.") {
        if let (Some(CommandKind::RunAgent),Some(state))=(event.command_kind,event.state) {
                let command:CommandId=event.aggregate.parse().map_err(|_|StoreError::Internal)?;
                let mut activity=tx.query_row("SELECT sequence,kind,since_ms FROM statistics_activity WHERE command_id=$1",
                    [command.to_string()],|r|Ok(ActivityCursor {sequence:r.get(0)?,kind:r.get(1)?,since:r.get(2)?}))
                    .optional()?.unwrap_or_default();
                if event.sequence<=activity.sequence {return Ok(());}
                let scopes=scopes(tx,command)?;
                if scopes.is_empty() {return Ok(());}
                if let Some(interval)=activity.advance(event.sequence,event.at,observed_activity(CommandKind::RunAgent,state,event.phase)) {
                    let observation=Observation {intervals:vec![interval],..Default::default()};
                    for scope in &scopes {
                        if replace(tx,scope,&format!("activity/{}",event.sequence),0,0,&observation)? {changed.insert(scope.clone());}
                    }
                }
                tx.execute("INSERT INTO statistics_activity VALUES($1,$2,$3,$4)
                    ON CONFLICT(command_id) DO UPDATE SET sequence=excluded.sequence,kind=excluded.kind,since_ms=excluded.since_ms",
                    params![command.to_string(),activity.sequence,activity.kind,activity.since])?;
            }
        } else if event.kind=="validation.pending" {
            if let Some(command)=&event.source {
                let mut observation=Observation::default();
                observation.count("workflow","implementation_rounds","",1);
                let scope=("intent".to_owned(),event.aggregate.clone());
                if replace(tx,&scope,&format!("workflow/implementation/{command}"),0,event.sequence,&observation)? {changed.insert(scope);}
            }
        } else {
            let metric=match event.kind.as_str() {
                "validation.approved"=>"accepted",
                "validation.rework_queued"=>"rework_required",
                _=>"retry_required",
            };
            let mut observation=Observation::default();
            observation.count("reviews",metric,"",1);
            let scope=("intent".to_owned(),event.aggregate.clone());
            let reviewer=event.command.clone()
                .unwrap_or_else(||event.sequence.to_string());
            if replace(tx,&scope,&format!("review-result/{reviewer}"),0,event.sequence,&observation)? {changed.insert(scope);}
        }
    Ok(())
}

fn consume_events(tx:&Transaction<'_>,changed:&mut BTreeSet<(String,String)>)->Result<Vec<String>> {
    let mut commands=Vec::new();
    let cursor:u64=tx.query_row("SELECT sequence FROM statistics_event_cursor WHERE singleton FOR UPDATE",[],|r|r.get(0))?;
    for event in event_headers(tx,cursor,None)? {
        if event.kind.starts_with("command.") {commands.push(event.aggregate.clone());}
        process_statistic_event(tx,&event,changed)?;
        tx.execute("UPDATE statistics_event_cursor SET sequence=$1 WHERE singleton",[event.sequence])?;
    }
    Ok(commands)
}

fn update_open_activity(tx:&Transaction<'_>,changed:&mut BTreeSet<(String,String)>,commands:&[String])->Result<()> {
    if commands.is_empty() {return Ok(());}
    let rows=tx.prepare("SELECT a.command_id,a.kind,a.since_ms,c.kind,c.state,p.phase FROM statistics_activity a
        JOIN commands c ON c.id=a.command_id LEFT JOIN command_progress p ON p.command_id=c.id
        WHERE a.command_id=ANY($1::text[])
          AND (a.kind IS NOT NULL OR EXISTS(SELECT 1 FROM statistics_sources s WHERE s.source='activity/open/'||a.command_id))
          AND NOT EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=a.command_id
              AND e.kind IN ('command.created','command.updated') AND e.sequence>a.sequence)
        ORDER BY a.command_id")?
        .query_map([commands.to_vec()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,u64>(2)?,
            super::command_storage::read_kind(&r.get::<_,String>(3)?)?,
            super::command_storage::read_state(&r.get::<_,String>(4)?)?,
            r.get::<_,Option<String>>(5)?.map(|phase|super::command_storage::read_phase(&phase)).transpose()?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let now=super::super::unix_ms();
    for (id,kind,since,command_kind,state,phase) in rows {
        let mut observation=Observation::default();
        if kind.as_deref()==observed_activity(command_kind,state,phase) {
            if let Some(kind)=kind {observation.intervals.push(Interval {kind,start:since,end:now.max(since)});}
        }
        for scope in scopes(tx,id.parse().map_err(|_|StoreError::Internal)?)? {
            if observation.intervals.is_empty() {
                replace(tx,&scope,&format!("activity/open/{id}"),0,now,&observation)?;
                let deleted=tx.execute("DELETE FROM statistics_sources WHERE scope_kind=$1 AND scope_id=$2 AND source=$3",
                    params![scope.0,scope.1,format!("activity/open/{id}")])?;
                if deleted>0 {changed.insert(scope);}
                continue;
            }
            if replace(tx,&scope,&format!("activity/open/{id}"),0,now,&observation)? {changed.insert(scope);}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn stateless_open_activity_source_lookup_has_a_source_leading_index() {
        let schema=include_str!("../../postgres/168_statistics_activity_lookup.sql");
        assert!(schema.contains("ON statistics_sources(source)"));
        assert!(schema.contains("IF NOT EXISTS"));
        let source=include_str!("statistics.rs").split("fn update_open_activity(").nth(1).unwrap()
            .split("#[cfg(test)]").next().unwrap();
        assert!(source.contains("s.source='activity/open/'||a.command_id"));
        let migrations=include_str!("../store.rs");
        assert!(migrations.contains("include_str!(\"../postgres/168_statistics_activity_lookup.sql\")"));
    }

    #[test]
    fn stateless_statistics_binary_column_is_quoted_for_postgres() {
        let schema=include_str!("../../postgres/153_statistics.sql");
        assert!(schema.contains("\"binary\" boolean NOT NULL"));
        assert!(!schema.contains("\n    binary boolean"));
        let source=include_str!("statistics.rs").split("#[cfg(test)]").next().unwrap();
        assert!(source.contains(r#"f.\"binary\""#));
        assert!(!source.contains("f.binary,"));
    }

    #[test]
    fn stateless_statistics_reads_never_touch_sources_or_git() {
        let source = include_str!("statistics.rs");
        let read = source.split("pub fn statistics(").nth(1).unwrap().split("\nfn prepare_projection").next().unwrap();
        for forbidden in ["archive_messages", "command_storage", "refresh_statistics", "git", "spawn"] {
            assert!(!read.contains(forbidden), "{forbidden}");
        }
    }
    #[test]
    fn stateless_statistics_source_processing_does_not_hold_the_foreground_writer() {
        let source=include_str!("statistics.rs").split("#[cfg(test)]").next().unwrap();
        let worker=source.split("pub fn refresh_statistics_step(").nth(1).unwrap()
            .split("pub fn statistics(").next().unwrap();
        assert!(worker.contains("try_projection()"));
        assert!(worker.contains("projection_transaction()"));
        assert!(!worker.contains("self.0.get()"));
        assert!(!worker.contains("transaction_with_behavior"));
        let compute=worker.split("pub fn publish_statistics_updates").next().unwrap();
        assert!(compute.find("tx.commit()").unwrap()<compute.find("projection_ack_transaction()").unwrap());
        assert!(compute.contains("w.revision=observed.revision::bigint"));
        assert!(!compute.contains("\"statistics.updated\""));
        assert!(!compute.contains("try_write()"));
        let publisher=worker.split("pub fn publish_statistics_updates").nth(1).unwrap();
        assert!(publisher.contains("try_write()"));
        assert!(publisher.contains("SKIP LOCKED"));
        assert!(!publisher.contains("archive_messages"));
        assert!(!source.contains("SUM(v.amount)"));
    }

    #[test]
    fn stateless_empty_statistics_outbox_never_acquires_workflow_writer() {
        let body=include_str!("statistics.rs").split("pub fn publish_statistics_updates(").nth(1).unwrap()
            .split("/// Read only").next().unwrap();
        let (probe,write)=body.split_once("self.0.try_write()").unwrap();
        assert!(probe.contains("self.0.try_projection()"));
        assert!(probe.contains("SELECT EXISTS(SELECT 1 FROM statistics_notifications)"));
        assert!(probe.contains("if !pending {return Ok(0);}"));
        assert!(!probe.contains("event("));
        assert!(write.contains("FOR UPDATE SKIP LOCKED"));
        assert!(write.contains("event(&tx,\"statistics.updated\""));
    }
    #[test]
    fn stateless_statistics_outbox_generations_do_not_reuse_deleted_work_identifiers() {
        let schema=include_str!("../../postgres/153_statistics.sql");
        assert!(schema.contains("revision bigserial NOT NULL"));
        assert!(schema.contains("revision=excluded.revision"));
        assert!(!schema.contains("RESTART"));
        let source=include_str!("statistics.rs").split("#[cfg(test)]").next().unwrap();
        assert!(source.contains("w.revision=observed.revision::bigint"));
        assert!(source.contains("ORDER BY queued_ms,scope_kind,scope_id"));
        assert!(!source.contains("structured_storage::query_events"));
    }
}
