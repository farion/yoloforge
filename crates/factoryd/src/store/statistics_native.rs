use super::*;
use factory_core::{statistics::*,statistics_native::*};
use super::archive::valid_child_session_id;

impl Store {
    pub fn report_native_statistics(&self,runner:RunnerId,id:CommandId,
        body:factory_protocol::statistics::ReportNativeStatistics)->Result<bool> {
        if !valid_child_session_id(&body.session_id)
            || body.parent_session_id.as_ref().is_some_and(|s|!valid_child_session_id(s)||*s==body.session_id)
            || body.events.len()>64 || body.events.iter().map(|event|event.files.len()).sum::<usize>()>256
            || serde_json::to_vec(&body)?.len()>8*1024*1024 {
            return Err(StoreError::Invalid("Invalid native statistics page"));
        }
        let mut db=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=db.transaction()?;
        let command=super::work::command(&tx,id,runner,body.ownership_epoch)?;
        if command.kind!=CommandKind::RunAgent {return Err(StoreError::WorkConflict);}
        let root=command.session_id();
        if body.session_id==root {
            if body.parent_session_id.is_some() {return Err(StoreError::WorkConflict);}
        } else {
            let parent=body.parent_session_id.as_deref().ok_or(StoreError::WorkConflict)?;
            if parent!=root && !tx.query_row("SELECT EXISTS(SELECT 1 FROM statistics_native_sessions
                WHERE command_id=$1 AND session_id=$2 UNION ALL SELECT 1 FROM archive_subagents
                WHERE command_id=$1 AND session_id=$2)",params![id.to_string(),parent],|r|r.get::<_,bool>(0))? {
                return Err(StoreError::WorkConflict);
            }
        }
        if body.observed_unix_ms>i64::MAX as u64 || body.active_unix_ms>body.observed_unix_ms {
            return Err(StoreError::Invalid("Invalid statistics observation clock"));
        }
        tx.execute("INSERT INTO statistics_native_sessions(command_id,session_id,parent_session_id) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            params![id.to_string(),body.session_id,body.parent_session_id])?;
        let parent:Option<String>=tx.query_row("SELECT parent_session_id FROM statistics_native_sessions
            WHERE command_id=$1 AND session_id=$2",params![id.to_string(),body.session_id],|r|r.get(0))?;
        if parent!=body.parent_session_id {return Err(StoreError::WorkConflict);}
        tx.execute("UPDATE statistics_native_sessions SET observed_ms=GREATEST(observed_ms,$2),active_ms=GREATEST(active_ms,$4)
            WHERE session_id=$1 AND command_id=$3",
            params![body.session_id,body.observed_unix_ms,id.to_string(),body.active_unix_ms])?;
        let mut messages=std::collections::BTreeSet::new();
        for event in &body.events {
            if event.sequence==0 || event.sequence>i64::MAX as u64 || event.at_ms>i64::MAX as u64 || event.file_order>i64::MAX as u64
                || if event.kind=="intent.final" {
                    event.origin!=id.to_string() || body.session_id!=root || !factory_protocol::statistics::intent_snapshot_allowed(&command)
                } else {!event.origin.is_empty()}
                || !matches!(event.kind.as_str(),"session.execution.started"|"session.execution.succeeded"|
                    "session.execution.failed"|"session.execution.interrupted"|"session.tool.success"|
                    "session.tool.failed"|"session.file.boundary"|"session.revert.staged"|"session.revert.cleared"|"session.revert.failed"|
                    "session.wait.started"|"session.wait.ended"|"intent.final")
                || event.message_id.as_ref().is_some_and(|id|id.len()>1024||id.contains('\0'))
                || event.files.iter().any(|f| f.path.is_empty()||f.path.len()>4096||f.path.contains('\0')
                    || !f.before_exists&&!f.before.is_empty() || !f.after_exists&&!f.after.is_empty()
                    || f.path.starts_with('/') || f.path.split(['/', '\\']).any(|s|s==".."||s==".git")) {
                return Err(StoreError::Invalid("Invalid native statistics fact"));
            }
            let fingerprint=format!("{:x}",Sha256::digest(serde_json::to_vec(event)?));
            let inserted=tx.execute("INSERT INTO statistics_native_events(session_id,sequence,at_ms,kind,missing_files,tool_id,origin,wait_id,file_order,fingerprint,message_id,command_id)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(session_id,sequence,kind,origin) DO NOTHING",
                params![body.session_id,event.sequence,event.at_ms,event.kind,event.missing_files,event.tool_id,event.origin,event.wait_id,
                    event.file_order,fingerprint,event.message_id,id.to_string()])?;
            if inserted==0 {
                let previous:String=tx.query_row("SELECT fingerprint FROM statistics_native_events
                    WHERE session_id=$1 AND sequence=$2 AND kind=$3 AND origin=$4",
                    params![body.session_id,event.sequence,event.kind,event.origin],|r|r.get(0))?;
                if previous!=fingerprint {return Err(StoreError::Invalid("Native statistics fact changed after publication"));}
                continue;
            }
            let key:u64=tx.query_row("SELECT id FROM statistics_native_events WHERE session_id=$1 AND sequence=$2 AND kind=$3 AND origin=$4",
                params![body.session_id,event.sequence,event.kind,event.origin],|r|r.get(0))?;
            for (position,file) in event.files.iter().enumerate() {
                tx.execute("INSERT INTO statistics_native_files VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
                    params![key,position,file.path,file.before.as_slice(),file.after.as_slice(),file.before_exists,file.after_exists,file.complete])?;
            }
            if event.tool_id.is_some() {if let Some(message)=&event.message_id {messages.insert(message);}}
        }
        for message in messages {
            // Only the latest archive owner of this exact native message can
            // currently contribute. Never enqueue a conversation's history.
            tx.execute("INSERT INTO statistics_work(kind,source)
                SELECT 'archive',source FROM (SELECT m.sequence::text AS source FROM archive_messages m
                    JOIN command_agents a ON a.command_id=m.command_id JOIN commands c ON c.id=m.command_id
                    WHERE COALESCE(a.continuation_root,a.command_id)=$1 AND m.child_session_id IS NOT DISTINCT FROM $2
                      AND m.message_id=$3 ORDER BY c.rowid DESC,m.sequence DESC LIMIT 1) owner
                ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision",
                params![command.session_root().to_string(),body.parent_session_id.as_ref().map(|_|body.session_id.clone()),message])?;
        }
        tx.commit()?;
        Ok(true)
    }
    pub fn native_statistics_paths(&self,runner:RunnerId,id:CommandId,epoch:u64,after:&str)
        ->Result<factory_protocol::statistics::NativeStatisticsPaths> {
        use factory_protocol::statistics::NativeStatisticsPaths;
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let command=super::command_storage::list_for_ids(&db,&[id])?.pop().ok_or(StoreError::WorkConflict)?;
        if command.runner_id!=runner || command.ownership_epoch!=epoch {return Err(StoreError::WorkConflict);}
        if !factory_protocol::statistics::intent_snapshot_allowed(&command) {
            return Err(StoreError::WorkConflict);
        }
        let through:u64=db.query_row("SELECT COALESCE(MAX(e.id),0) FROM statistics_native_events e
            JOIN statistics_native_sessions s ON s.session_id=e.session_id WHERE s.command_id=$1",
            [id.to_string()],|r|r.get(0))?;
        let projected:u64=db.query_row("SELECT native_after FROM statistics_projection WHERE singleton",[],|r|r.get(0))?;
        if projected<through {return Ok(NativeStatisticsPaths {ready:false,paths:vec![]});}
        let intents=super::statistics::scopes(&db,id)?.into_iter().filter(|(kind,_)|kind=="intent")
            .map(|(_,id)|id).collect::<Vec<_>>();
        let paths=db.prepare("SELECT DISTINCT f.path FROM statistics_files f
            JOIN statistics_sources s ON s.id=f.source_id
            LEFT JOIN statistics_native_events e ON e.id=f.native_event_id
            WHERE s.scope_kind='intent' AND s.scope_id=ANY($1::text[]) AND f.path>$2
              AND COALESCE(e.kind,'')<>'intent.final' ORDER BY f.path LIMIT 64")?
            .query_map(params![intents,after],|r|r.get::<_,String>(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(NativeStatisticsPaths {ready:true,paths})
    }
}

pub(super) fn file(tx:&Transaction<'_>,event:u64,position:usize)->Result<FileObservation> {
    let (path,before,after,at,before_exists,after_exists,complete):(String,Vec<u8>,Vec<u8>,u64,bool,bool,bool)=tx.query_row(
        "SELECT f.path,f.before_content,f.after_content,CASE WHEN e.file_order>0 THEN e.file_order/1000 ELSE e.at_ms END,
            f.before_exists,f.after_exists,f.complete FROM statistics_native_files f
         JOIN statistics_native_events e ON e.id=f.event_id WHERE f.event_id=$1 AND f.position=$2",
        params![event,position],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))?;
    Ok(FileObservation {source_position:position,tool_id:format!("native/{event}"),path,before,after,at_ms:at,before_exists,after_exists,
        complete,reported_delta:None,reported_binary:false})
}

pub(super) fn consume(tx:&Transaction<'_>,changed:&mut std::collections::BTreeSet<(String,String)>)->Result<()> {
    let after:u64=tx.query_row("SELECT native_after FROM statistics_projection WHERE singleton",[],|r|r.get(0))?;
    let events=tx.prepare("SELECT id,session_id,sequence,at_ms,kind,missing_files,tool_id,origin,wait_id,file_order,message_id,command_id FROM statistics_native_events
        WHERE id>$1 ORDER BY id LIMIT 64")?
        .query_map([after],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,NativeStatisticEvent {
            sequence:r.get(2)?,at_ms:r.get(3)?,kind:r.get(4)?,missing_files:r.get(5)?,tool_id:r.get(6)?,origin:r.get(7)?,wait_id:r.get(8)?,
            file_order:r.get(9)?,message_id:r.get(10)?,files:vec![],
        },r.get::<_,String>(11)?)))?.collect::<pg::Result<Vec<_>>>()?;
    for (id,session,event,owner) in events {
        let commands=tx.prepare("SELECT command_id,parent_session_id FROM statistics_native_sessions
            WHERE session_id=$1 AND command_id=$2")?
            .query_map(params![session,owner],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut state=tx.query_row("SELECT sequence,kind,since_ms,executing,observed_through FROM statistics_native_activity WHERE session_id=$1",
            [&session],|r|Ok(NativeActivity {cursor:ActivityCursor {sequence:r.get(0)?,kind:r.get(1)?,since:r.get(2)?},
                executing:r.get(3)?,waits:Default::default(),observed_through:r.get(4)?}))
            .optional()?.unwrap_or_default();
        state.waits=tx.prepare("SELECT wait_id FROM statistics_native_waits WHERE session_id=$1")?
            .query_map([&session],|r|r.get::<_,String>(0))?.collect::<pg::Result<_>>()?;
        let mut observation=if commands.iter().any(|(_,parent)|parent.is_some()) {event.observe(&mut state)}
            else {Observation::default()};
        if event.missing_files && event.kind!="intent.final" && commands.iter().all(|(_,parent)|parent.is_none()) {
            observation.count("coverage","tools_without_file_measurements","",1);
        }
        let positions=tx.prepare("SELECT position FROM statistics_native_files WHERE event_id=$1 ORDER BY position")?
            .query_map([id],|r|r.get::<_,u64>(0))?.collect::<pg::Result<Vec<_>>>()?;
        let files=positions.into_iter().map(|position|file(tx,id,position as usize)).collect::<Result<Vec<_>>>()?;
        if matches!(event.kind.as_str(),"session.file.boundary"|"session.tool.success"|"session.tool.failed"|
            "session.revert.staged"|"session.revert.cleared"|"session.revert.failed") && !event.missing_files {
            for metric in ["volume_added","volume_removed","volume_files"] {observation.count("files",metric,"",0);}
            if files.is_empty() {
                for metric in ["net_files","net_added","net_removed"] {observation.count("files",metric,"",0);}
            }
        }
        for file in files.iter().filter(|file|event.kind!="intent.final" && file.complete) {
            let (added,removed)=file.delta();
            let ty=file_type(&file.path,file.binary());
            for dimension in ["",ty.as_str()] {
                observation.count("files","volume_added",dimension,added);
                observation.count("files","volume_removed",dimension,removed);
            }
        }
        let mut scopes=std::collections::BTreeSet::new();
        for (command,_) in &commands {
            scopes.extend(super::statistics::scopes(tx,command.parse().map_err(|_|StoreError::Internal)?)?);
        }
        for scope in scopes {
            let source=format!("native/{session}/{}/{}/{}",event.kind,event.sequence,event.origin);
            if super::statistics::replace(tx,&scope,&source,event.file_order.max(id),0,&observation)? {
                super::statistics::replace_files(tx,&scope,&source,None,Some(id),&files)?;
                changed.insert(scope);
            }
        }
        tx.execute("INSERT INTO statistics_native_activity(session_id,sequence,kind,since_ms,executing,command_id,observed_through)
            VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(session_id)
            DO UPDATE SET sequence=excluded.sequence,kind=excluded.kind,since_ms=excluded.since_ms,
                executing=excluded.executing,command_id=excluded.command_id,observed_through=excluded.observed_through",
            params![session,state.cursor.sequence,state.cursor.kind,state.cursor.since,state.executing,owner,state.observed_through])?;
        tx.execute("DELETE FROM statistics_native_waits WHERE session_id=$1",[&session])?;
        for wait in state.waits {
            tx.execute("INSERT INTO statistics_native_waits VALUES($1,$2)",params![session,wait])?;
        }
        tx.execute("UPDATE statistics_projection SET native_after=$1 WHERE singleton",[id])?;
    }
    let active=tx.prepare("SELECT a.session_id,a.kind,a.since_ms,a.command_id,a.observed_through FROM statistics_native_activity a
        WHERE (a.kind IS NOT NULL OR EXISTS(SELECT 1 FROM statistics_sources s WHERE s.source='native/open/'||a.session_id))
          AND NOT EXISTS(SELECT 1 FROM statistics_native_events e WHERE e.session_id=a.session_id
              AND e.sequence>a.sequence)
        ORDER BY a.sampled_ms,a.session_id LIMIT 32")?
        .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,u64>(2)?,
            r.get::<_,String>(3)?,r.get::<_,u64>(4)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let now=super::super::unix_ms();
    for (session,kind,since,owner,known) in active {
        let (observed,running):(u64,u64)=tx.query_row("SELECT COALESCE(MAX(observed_ms),0),COALESCE(MAX(active_ms),0)
            FROM statistics_native_sessions WHERE session_id=$1",[&session],|r|Ok((r.get(0)?,r.get(1)?)))?;
        let mut observation=Observation::default();
        let interval=observed_open_interval(kind.as_deref(),since,known,observed,running);
        let through=interval.as_ref().map_or(known,|interval|interval.end);
        if let Some(interval)=interval {observation.intervals.push(interval);}
        let scopes=super::statistics::scopes(tx,owner.parse().map_err(|_|StoreError::Internal)?)?;
        for scope in scopes {
            if super::statistics::replace(tx,&scope,&format!("native/open/{session}"),0,0,&observation)? {
                changed.insert(scope);
            }
        }
        tx.execute("UPDATE statistics_native_activity SET sampled_ms=$2,observed_through=GREATEST(observed_through,$3)
            WHERE session_id=$1",params![session,now,through])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn stateless_statistics_native_sources_have_relational_ownership_and_bounded_archive_invalidation() {
        let schema=include_str!("../../postgres/152_statistics.sql");
        assert_eq!(schema.matches("FOREIGN KEY(command_id,session_id) REFERENCES statistics_native_sessions").count(),2);
        assert!(schema.contains("UNIQUE(session_id,sequence,kind,origin)"));
        assert!(schema.contains("CHECK(before_exists OR octet_length(before_content)=0)"));
        let source=include_str!("statistics_native.rs").split("#[cfg(test)]").next().unwrap();
        assert!(source.contains("event.files.len()).sum::<usize>()>256"));
        assert!(source.contains("m.message_id=$3"));
        assert!(source.contains("LIMIT 1) owner"));
        assert!(source.contains("WHERE session_id=$1 AND command_id=$2"));
        assert!(source.contains("observed_open_interval("));
        assert!(!source.contains("end:now"));
    }
}
