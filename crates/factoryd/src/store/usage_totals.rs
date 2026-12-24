//! Background projection of durable native measurements. No persisted duplicate
//! counters: restart rebuilds from the archive and the assignment journal.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
#[path = "usage_incremental.rs"]
mod incremental;

#[derive(Default)]
pub(super) struct Cache {
    cursor: Option<(u64,u64)>,
    totals: ObservedTokenTotals,
    projection: incremental::Shared,
    assignments: Option<Arc<Assignments>>,
}

#[derive(Clone,Default)]
struct Assignments {
    owners: BTreeMap<CommandId,BTreeSet<TicketId>>,
    prompts: BTreeMap<String,CommandId>,
    identities: BTreeMap<CommandId,(ProjectId,CommandId,u64)>,
}

// These change execution/interaction status, never immutable command identity
// or Intent assignment. Unknown/new event kinds conservatively invalidate.
const STATUS_ONLY_EVENTS: &[&str] = &[
    "command.updated","question.created","question.updated","statistics.updated","desktop.aggregates","direct.attention",
];

fn assignment_refresh_required(initialized: bool, changed: bool) -> bool {
    !initialized || changed
}

#[derive(Clone)]
struct Sample {
    project: ProjectId,
    root: CommandId,
    command: CommandId,
    command_order: u64,
    sequence: u64,
    native_session: Option<Vec<u8>>,
    message: String,
    user: bool,
    created: Option<i64>,
    tokens: Option<u64>,
}

fn inherit_owners(owners: &mut BTreeMap<CommandId,BTreeSet<TicketId>>,
    previous: &BTreeMap<CommandId,CommandId>) {
    loop {
        let inherited=previous.iter().filter(|(id,_)|!owners.contains_key(id))
            .filter_map(|(id,parent)|owners.get(parent).map(|tickets|(*id,tickets.clone())))
            .collect::<Vec<_>>();
        if inherited.is_empty() {break;}
        owners.extend(inherited);
    }
}

// Keep native identity scoped to its project; missing native IDs use the
// durable continuation root, never a made-up measurement.
fn aggregate(samples: Vec<Sample>, owners: &BTreeMap<CommandId,BTreeSet<TicketId>>,
    prompts: &BTreeMap<String,CommandId>) -> ObservedTokenTotals {
    let mut latest=BTreeMap::new();
    let mut roots=BTreeMap::<_,BTreeSet<_>>::new();
    let mut native_by_root=BTreeMap::<_,BTreeSet<_>>::new();
    let mut native_by_message=BTreeMap::<_,BTreeSet<_>>::new();
    for sample in &samples {
        if let Some(native)=sample.native_session.as_ref().filter(|id|!id.is_empty()) {
            native_by_root.entry((sample.project,sample.root)).or_default().insert(native.clone());
            native_by_message.entry((sample.project,sample.message.clone())).or_default().insert(native.clone());
        }
    }
    for sample in samples {
        let native=sample.native_session.clone().filter(|id|!id.is_empty()).or_else(||native_by_root.get(&(sample.project,sample.root))
            .filter(|ids|ids.len()==1).and_then(|ids|ids.first().cloned()))
            .or_else(||native_by_message.get(&(sample.project,sample.message.clone()))
                .filter(|ids|ids.len()==1).and_then(|ids|ids.first().cloned()));
        let session=(sample.project,native
            .map(|id|(true,id)).unwrap_or_else(||(false,sample.root.to_string().into_bytes())));
        roots.entry(session.clone()).or_default().insert(sample.root);
        let key=(session,sample.message.clone());
        let entry=latest.entry(key).or_insert_with(||sample.clone());
        // A later partial snapshot must not erase a measurement already
        // archived for this native message. Among measurements, newer commands
        // take precedence over a late backfill from an older execution.
        if (sample.tokens.is_some(),sample.command_order,sample.sequence)>
            (entry.tokens.is_some(),entry.command_order,entry.sequence) {*entry=sample;}
    }
    let mut sessions=BTreeMap::<_,Vec<_>>::new();
    for ((session,_),sample) in latest {sessions.entry(session).or_default().push(sample);}
    let mut totals=ObservedTokenTotals::default();
    for (session,mut messages) in sessions {
        messages.sort_by_key(|s|(s.created,!s.user,s.sequence));
        let mut execution=None;
        let mut session_total=None::<u64>;
        for sample in messages {
            if sample.user {
                // Manual messages continue the conversation's last assigned turn.
                if let Some(command)=prompts.get(&sample.message) {execution=Some(*command);}
                continue;
            }
            let Some(tokens)=sample.tokens else {continue};
            session_total=Some(session_total.unwrap_or(0).saturating_add(tokens));
            let command=execution.unwrap_or(sample.command);
            let total=totals.by_execution.entry(command).or_default();
            *total=total.saturating_add(tokens);
            if let Some(tickets)=owners.get(&command) {
                for ticket in tickets {
                    let total=totals.by_intent.entry(*ticket).or_default();
                    *total=total.saturating_add(tokens);
                }
            }
        }
        if let Some(tokens)=session_total {
            for root in &roots[&session] {
                let total=totals.by_session.entry(*root).or_default();
                *total=total.saturating_add(tokens);
            }
        }
    }
    totals
}

impl Store {
    pub(super) fn list_token_totals(&self, tickets: &[TicketId], commands: &[RunnerCommand]) -> Result<ObservedTokenTotals> {
        let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Tokens);
        let cache=self.5.read().map_err(|_|StoreError::Internal)?;
        let mut totals=ObservedTokenTotals::default();
        for ticket in tickets {
            if let Some(value)=cache.totals.by_intent.get(ticket) {totals.by_intent.insert(*ticket,*value);}
        }
        for command in commands {
            let root=command.session_root();
            if let Some(value)=cache.totals.by_session.get(&root) {totals.by_session.insert(root,*value);}
            if let Some(value)=cache.totals.by_execution.get(&command.id) {totals.by_execution.insert(command.id,*value);}
        }
        Ok(totals)
    }

    pub(super) fn cached_token_totals(&self) -> Result<ObservedTokenTotals> {
        let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Tokens);
        Ok(self.5.read().map_err(|_|StoreError::Internal)?.totals.clone())
    }

    pub fn refresh_token_totals(&self) -> Result<()> {
        let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Tokens);
        // Share reserved background capacity with the other projections, never
        // occupy a foreground read slot while decoding historical measurements.
        let Some(mut db)=self.0.try_projection() else {return Err(StoreError::WorkConflict);};
        let tx=db.read_transaction()?;
        let cursor=tx.query_row("SELECT COALESCE((SELECT MAX(sequence) FROM events),0),
            COALESCE((SELECT MAX(sequence) FROM archive_messages),0)",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
        let dirty=tx.prepare("SELECT command_id,revision FROM token_projection_work ORDER BY revision LIMIT 64")?
            .query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let (previous_cursor,previous_assignments,projection)={
            let cache=self.5.read().map_err(|_|StoreError::Internal)?;
            if cache.cursor==Some(cursor) && dirty.is_empty() {return Ok(());}
            (cache.cursor,cache.assignments.clone(),cache.projection.clone())
        };
        let assignment_events=if let Some((after,_))=previous_cursor {
            tx.query_row("SELECT EXISTS(SELECT 1 FROM events WHERE sequence>$1 AND sequence<=$2
                AND kind<>ALL($3::text[]))", params![after,cursor.0,
                    STATUS_ONLY_EVENTS.iter().map(|kind|(*kind).to_owned()).collect::<Vec<_>>()],
                |row|row.get::<_,bool>(0))?
        } else {true};
        let reload=assignment_refresh_required(previous_assignments.is_some(),assignment_events);
        if !reload && dirty.is_empty() {
            // Progress-only events neither clone the complete sample cache nor
            // re-read every historical ownership relationship.
            self.5.write().map_err(|_|StoreError::Internal)?.cursor=Some(cursor);
            return Ok(());
        }
        let assignments=if reload {
        let mut owners=BTreeMap::<CommandId,BTreeSet<TicketId>>::new();
        let mut stmt=tx.prepare(ASSIGNMENTS)?;
        for row in stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))? {
            let (ticket,command)=row?;
            owners.entry(command.parse().map_err(|_|StoreError::Internal)?).or_default()
                .insert(ticket.parse().map_err(|_|StoreError::Internal)?);
        }
        let mut prompts=BTreeMap::new();
        let mut previous=BTreeMap::new();
        let mut identities=BTreeMap::new();
        let mut stmt=tx.prepare("SELECT c.id,a.continuation_previous,s.project_id,
                COALESCE(a.continuation_root,c.id),c.rowid FROM commands c
            JOIN streams s ON s.id=c.stream_id
            LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.kind='run_agent'")?;
        for row in stmt.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,
            r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,u64>(4)?)))? {
            let (id,parent,project,root,order)=row?;
            let id:CommandId=id.parse().map_err(|_|StoreError::Internal)?;
            prompts.insert(agent_message_id(id),id);
            if let Some(parent)=parent {previous.insert(id,parent.parse().map_err(|_|StoreError::Internal)?);}
            identities.insert(id,(project.parse().map_err(|_|StoreError::Internal)?,
                root.parse().map_err(|_|StoreError::Internal)?,order));
        }
        inherit_owners(&mut owners,&previous);
        Arc::new(Assignments {owners,prompts,identities})
        } else {previous_assignments.as_ref().unwrap().clone()};
        let changed=dirty.iter().map(|(id,_)|id.clone()).collect::<Vec<_>>();
        let changed_ids=changed.iter().map(|id|id.parse::<CommandId>().map_err(|_|StoreError::Internal))
            .collect::<Result<Vec<_>>>()?;
        let mut fresh=vec![];
        let filter=if previous_cursor.is_none() {""} else {" AND m.command_id=ANY($1::text[])"};
        // Only startup reads the full archive. Later passes reload dirty command
        // headers, including in-place corrections and deletions at old sequences.
        if previous_cursor.is_none() || !changed.is_empty() {
        let sql=super::structured_storage::archive_header_query(
            &format!("SELECT DISTINCT ON (m.command_id,m.message_id)
                s.project_id,COALESCE(a.continuation_root,c.id),c.id,c.rowid,
                m.sequence,m.native_session,m.message_id,m.message_type,m.created_ms,
                CASE WHEN m.tokens_present AND m.tokens_input+m.tokens_output<=18446744073709551615::numeric
                    THEN (m.tokens_input+m.tokens_output)::text END
             FROM archive_messages m JOIN commands c ON c.id=m.command_id
             JOIN streams s ON s.id=c.stream_id LEFT JOIN command_agents a ON a.command_id=c.id
              WHERE m.message_type IN ('user','assistant'){filter}
             ORDER BY m.command_id,m.message_id,
                (m.tokens_present AND m.tokens_input+m.tokens_output<=18446744073709551615::numeric) DESC,
                 m.sequence DESC"));
        let mut stmt=tx.prepare(&sql)?;
        let values=if previous_cursor.is_none() {vec![]} else {params![changed]};
        for sample in stmt.query_map(values,|r|Ok(Sample {
            project:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
            root:r.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
            command:r.get::<_,String>(2)?.parse().map_err(|_|pg::Error::Conversion)?,
            command_order:r.get(3)?,sequence:r.get(4)?,native_session:r.get(5)?,
            message:r.get(6)?,user:r.get::<_,String>(7)?=="user",created:r.get(8)?,
            tokens:r.get::<_,Option<String>>(9)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        }))? {
            let sample=sample?;
            fresh.push(sample);
        }
        }
        tx.commit()?;
        // CPU-heavy indexing/aggregation does not hold a DB snapshot or the
        // published totals lock used by frontend readers.
        let changes=projection.lock().map_err(|_|StoreError::Internal)?
            .replace(changed_ids,fresh,previous_assignments.as_deref(),&assignments);
        // Publish before acknowledging. A failed acknowledgement is harmless:
        // the next pass replaces the same command samples instead of adding.
        {
            let mut cache=self.5.write().map_err(|_|StoreError::Internal)?;
            changes.publish(&mut cache.totals);
            cache.cursor=Some(cursor);
            cache.assignments=Some(assignments);
        }
        if !dirty.is_empty() {
            let ack=db.projection_ack_transaction()?;
            for (id,revision) in dirty {
                ack.execute("DELETE FROM token_projection_work WHERE command_id=$1 AND revision=$2",
                    params![id,revision])?;
            }
            ack.commit()?;
        }
        Ok(())
    }
}

// All generations, including retired validations and replaced scheduler runs.
// Journal references survive retries/restarts that replace mutable pointers.
const ASSIGNMENTS: &str = "WITH assigned(ticket,id) AS (
    SELECT ticket_id,agent_id FROM scheduler_runs
    UNION SELECT id,execution_command FROM tickets
    UNION SELECT ticket_id,source_id FROM validations
    UNION SELECT ticket_id,reviewer_id FROM validations
    UNION SELECT ticket_id,command_id FROM task_routing
    UNION SELECT ticket_id,command_id FROM task_title_runs
    UNION SELECT ticket_id,command_id FROM workspace_recoveries
    UNION SELECT ticket_id,controller_id FROM workspace_recoveries
    UNION SELECT ticket_id,root_id FROM manual_sessions
    UNION SELECT aggregate_id,command_id FROM events WHERE kind IN
        ('ticket.updated','task.routing_run','task.title_run','intent.draft_reset_requested')
    UNION SELECT aggregate_id,previous_command_id FROM events WHERE kind IN
        ('task.retried','task.session_recovered','task.merger_recovered','task.workspace_requeued',
         'intent.action','implementation.restart','discussion.restart','discussion.implement')
    UNION SELECT aggregate_id,previous_root_id FROM events WHERE kind IN ('discussion.restart','discussion.implement')
), all_phases(ticket,id) AS (
    SELECT ticket,id FROM assigned
    UNION SELECT a.ticket,i.merger_command FROM assigned a JOIN project_integrations i ON i.command_id=a.id
    UNION SELECT a.ticket,m.command_id FROM assigned a JOIN project_integrations i ON i.command_id=a.id
        JOIN integration_merger_commands m ON m.integration=i.sequence
) SELECT DISTINCT a.ticket,a.id FROM all_phases a JOIN tickets t ON t.id=a.ticket
    JOIN commands c ON c.id=a.id WHERE c.kind='run_agent'";

#[cfg(test)]
mod tests {
    use super::*;
    fn replace_samples(samples:&mut BTreeMap<CommandId,Vec<Sample>>,
        changed:impl IntoIterator<Item=CommandId>,fresh:Vec<Sample>) {
        for id in changed {samples.remove(&id);}
        for sample in fresh {samples.entry(sample.command).or_default().push(sample);}
    }

    #[test]
    fn stateless_token_assignment_history_has_a_covering_event_index() {
        let schema=include_str!("../../postgres/169_token_assignment_event_lookup.sql");
        assert!(schema.contains("ON events(kind,aggregate_id)"));
        assert!(schema.contains("INCLUDE(command_id,previous_command_id,previous_root_id)"));
        for branch in ASSIGNMENTS.split("FROM events WHERE kind IN").skip(1) {
            let kinds=branch.split('(').nth(1).unwrap().split(')').next().unwrap();
            for kind in kinds.split(',').map(str::trim) {
                assert!(schema.contains(kind), "Missing assignment kind {kind}");
            }
        }
        let migrations=include_str!("../store.rs");
        assert!(migrations.contains("include_str!(\"../postgres/169_token_assignment_event_lookup.sql\")"));
    }

    #[test]
    fn stateless_totals_incremental_replacement_handles_corrections_deletion_and_replay() {
        let a=CommandId::new();
        let b=CommandId::new();
        let mut cache=BTreeMap::new();
        replace_samples(&mut cache,[],vec![sample(a,a,"a",1,Some(20)),sample(b,b,"b",2,Some(30))]);
        let corrected=sample(a,a,"a",1,Some(5));
        for _ in 0..2 {
            replace_samples(&mut cache,[a],vec![corrected.clone()]);
            let totals=aggregate(cache.values().flatten().cloned().collect(),&BTreeMap::new(),&BTreeMap::new());
            assert_eq!(totals.by_execution.get(&a),Some(&5),"Corrections replace rather than accumulate");
            assert_eq!(totals.by_execution.get(&b),Some(&30),"Unchanged commands are retained");
            assert_eq!(cache[&a].len(),1,"Failed acknowledgement/replay must be idempotent");
        }
        replace_samples(&mut cache,[a],vec![]);
        assert!(!cache.contains_key(&a),"Deletion at an old sequence must invalidate its measurements");
        assert!(cache.contains_key(&b));
    }

    #[test]
    fn stateless_totals_refresh_uses_dirty_commands_and_reserved_background_capacity() {
        let source=include_str!("usage_totals.rs").split("#[cfg(test)]").next().unwrap();
        assert!(source.contains("self.0.try_projection()"));
        assert!(!source.contains("self.0.read()"));
        assert!(source.contains("m.command_id=ANY($1::text[])"));
        assert!(source.contains("previous_cursor.is_none() || !changed.is_empty()"));
        assert!(source.contains("command_id=$1 AND revision=$2"));
        assert!(source.find("changes.publish(&mut cache.totals)").unwrap()
            <source.find("let ack=db.projection_ack_transaction()").unwrap());
        let schema=include_str!("../../postgres/154_token_projection_work.sql");
        assert!(schema.contains("AFTER INSERT OR UPDATE OR DELETE ON archive_messages"));
        assert!(schema.contains("revision bigserial"));
        assert!(schema.contains("revision=excluded.revision"));
    }

    #[test]
    fn stateless_token_assignment_refresh_does_not_follow_status_only_events() {
        assert!(assignment_refresh_required(false,false));
        assert!(assignment_refresh_required(false,true));
        assert!(!assignment_refresh_required(true,false));
        assert!(assignment_refresh_required(true,true));
        assert!(STATUS_ONLY_EVENTS.contains(&"command.updated"));
        assert!(STATUS_ONLY_EVENTS.contains(&"statistics.updated"),
            "Publishing statistics must not trigger a global token ownership rebuild");
        for relevant in ["command.created","ticket.updated","discussion.implement",
            "task.retried","integration.started","a.future.assignment.event"] {
            assert!(!STATUS_ONLY_EVENTS.contains(&relevant),"Do not lose assignment changes: {relevant}");
        }
        let source=include_str!("usage_totals.rs").split("#[cfg(test)]").next().unwrap();
        let skip=source.split("if !reload && dirty.is_empty() {").nth(1).unwrap()
            .split("let assignments=if reload").next().unwrap();
        assert!(!skip.contains("samples.clone()"));
        assert!(skip.contains("return Ok(())"));
        assert!(source.find("let assignments=if reload").unwrap()<source.find("tx.prepare(ASSIGNMENTS)").unwrap());
    }

    #[test]
    fn stateless_runner_presence_query_selects_latest_per_session_without_quadratic_rescans() {
        let source=include_str!("../store.rs");
        let query=source.split("pub fn runner_presence_candidates(").nth(1).unwrap()
            .split("fn snapshot_with_usage").next().unwrap();
        assert!(query.contains("MAX(c.rowid) OVER(PARTITION BY COALESCE(a.continuation_root,c.id))"));
        assert!(query.contains("MAX(c.rowid) OVER(PARTITION BY c.stream_id)"));
        assert!(query.contains("rowid=latest OR rowid IS NULL"));
        assert!(query.contains("session_closures sc WHERE sc.root_command_id=a.root"));
        assert!(!query.contains("FROM commands newer"));
    }

    fn sample(command: CommandId, root: CommandId, message: &str, time: i64, tokens: Option<u64>) -> Sample {
        Sample {project:"00000000-0000-0000-0000-000000000001".parse().unwrap(),root,command,command_order:1,sequence:time as u64,
            native_session:Some(b"native".to_vec()),message:message.into(),user:false,created:Some(time),tokens}
    }

    #[test]
    fn stateless_totals_deduplicate_overlapping_roots_replays_and_missing_native_ids() {
        let root=CommandId::new();
        let tail=CommandId::new();
        let ticket=TicketId::new();
        let owners=[(root,[ticket].into()),(tail,[ticket].into())].into();
        let mut old=sample(root,root,"answer",2,Some(10));
        old.native_session=None;
        let mut current=sample(tail,tail,"answer",2,Some(17));
        current.command_order=2;
        let data=vec![old,current.clone(),current,sample(tail,tail,"missing",3,None)];
        let totals=aggregate(data.clone(),&owners,&BTreeMap::new());
        assert_eq!(totals.by_intent.get(&ticket),Some(&17));
        assert_eq!(totals.by_session.get(&root),Some(&17));
        // Historical samples without sessionID resolve through native message
        // identity; later native headers preserve the same total.
        let mut data=data;
        data.push(sample(root,root,"missing",3,None));
        let totals=aggregate(data.clone(),&owners,&BTreeMap::new());
        assert_eq!(totals.by_intent.get(&ticket),Some(&17));
        assert_eq!(totals.by_session,[(root,17),(tail,17)].into());
        let rebuilt=aggregate(data.clone(),&owners,&BTreeMap::new());
        let replayed=aggregate((0..3).flat_map(|_|data.clone()).collect(),&owners,&BTreeMap::new());
        assert_eq!(serde_json::to_value(&totals).unwrap(),serde_json::to_value(&rebuilt).unwrap());
        assert_eq!(serde_json::to_value(&rebuilt).unwrap(),serde_json::to_value(&replayed).unwrap());
    }

    #[test]
    fn stateless_totals_sum_all_phases_retries_and_chat_turns_without_cross_intent_leakage() {
        let work=CommandId::new();
        let retry=CommandId::new();
        let review=CommandId::new();
        let other=CommandId::new();
        let ticket=TicketId::new();
        let second=TicketId::new();
        let owners=[(work,[ticket].into()),(retry,[ticket].into()),
            (review,[ticket].into()),(other,[second].into())].into();
        let mut prompts=BTreeMap::new();
        let mut data=vec![];
        for (i,(command,tokens)) in [(work,10),(retry,20),(review,30),(other,40)].into_iter().enumerate() {
            let mut user=sample(command,work,&agent_message_id(command),(i*4+1) as i64,None);
            user.user=true;
            prompts.insert(user.message.clone(),command);
            data.push(user);
            data.push(sample(command,work,&format!("answer-{i}"),(i*4+2) as i64,Some(tokens)));
        }
        let mut manual=sample(other,work,"manual",17,None);
        manual.user=true;
        data.extend([manual,sample(other,work,"manual-answer",18,Some(5))]);
        let totals=aggregate(data.clone(),&owners,&prompts);
        assert_eq!(totals.by_intent,[(ticket,60),(second,45)].into());
        assert_eq!(totals.by_session.get(&work),Some(&105));
        // Independently restarted review session adds to the same intent.
        let mut phase=sample(review,review,"new-phase",19,Some(7));
        phase.native_session=Some(b"review-restart".to_vec());
        data.push(phase);
        let totals=aggregate(data,&owners,&prompts);
        assert_eq!(totals.by_intent.get(&ticket),Some(&67));
        assert_eq!(totals.by_session.get(&work),Some(&105));
        assert_eq!(totals.by_session.get(&review),Some(&7));
    }

    #[test]
    fn stateless_totals_keep_absent_measurements_distinct_from_zero_and_saturate() {
        let command=CommandId::new();
        let owners=BTreeMap::new();
        let prompts=BTreeMap::new();
        assert!(aggregate(vec![sample(command,command,"missing",1,None)],&owners,&prompts).by_session.is_empty());
        assert_eq!(aggregate(vec![sample(command,command,"zero",1,Some(0))],&owners,&prompts)
            .by_session.get(&command),Some(&0));
        assert_eq!(aggregate(vec![sample(command,command,"a",1,Some(u64::MAX)),
            sample(command,command,"b",2,Some(1))],&owners,&prompts).by_session.get(&command),Some(&u64::MAX));
    }

    #[test]
    fn stateless_totals_late_backfill_cannot_replace_newer_command_measurements() {
        let root=CommandId::new();
        let tail=CommandId::new();
        let ticket=TicketId::new();
        let owners=[(root,[ticket].into()),(tail,[ticket].into())].into();
        let mut latest=sample(tail,root,"answer",2,Some(20));
        latest.command_order=2;
        let mut backfill=sample(root,root,"answer",2,Some(999));
        backfill.sequence=100;
        let totals=aggregate(vec![latest,backfill],&owners,&BTreeMap::new());
        assert_eq!(totals.by_intent.get(&ticket),Some(&20));
        assert_eq!(totals.by_session.get(&root),Some(&20));
    }

    #[test]
    fn stateless_totals_partial_sync_does_not_erase_archived_measurements() {
        let root=CommandId::new();
        let tail=CommandId::new();
        let ticket=TicketId::new();
        let owners=[(root,[ticket].into()),(tail,[ticket].into())].into();
        let measured=sample(root,root,"answer",2,Some(20));
        let mut partial=sample(tail,root,"answer",2,None);
        partial.command_order=2;
        partial.sequence=100;
        let totals=aggregate(vec![measured,partial],&owners,&BTreeMap::new());
        assert_eq!(totals.by_intent.get(&ticket),Some(&20));
        assert_eq!(totals.by_session.get(&root),Some(&20));
    }

    #[test]
    fn stateless_totals_identical_message_ids_in_distinct_native_sessions_are_not_merged() {
        let first=CommandId::new();
        let second=CommandId::new();
        let ticket=TicketId::new();
        let owners=[(first,[ticket].into()),(second,[ticket].into())].into();
        let a=sample(first,first,"answer",2,Some(10));
        let mut b=sample(second,second,"answer",2,Some(20));
        b.native_session=Some(b"another-native-session".to_vec());
        let totals=aggregate(vec![a,b],&owners,&BTreeMap::new());
        assert_eq!(totals.by_intent.get(&ticket),Some(&30));
        assert_eq!(totals.by_session,[(first,10),(second,20)].into());
        let mut a=sample(first,first,"answer",2,Some(10));
        let mut b=sample(second,second,"answer",2,Some(20));
        a.native_session=None;
        b.native_session=Some(vec![]);
        let totals=aggregate(vec![a,b],&owners,&BTreeMap::new());
        assert_eq!(totals.by_intent.get(&ticket),Some(&30));
        assert_eq!(totals.by_session,[(first,10),(second,20)].into());
    }

    #[test]
    fn stateless_totals_assignment_sources_include_history_and_all_factory_phases() {
        for source in ["scheduler_runs","validations","task_routing","task_title_runs","workspace_recoveries",
            "manual_sessions","project_integrations","integration_merger_commands","previous_command_id","previous_root_id"] {
            assert!(ASSIGNMENTS.contains(source),"{source}");
        }
        assert!(!ASSIGNMENTS.contains("retired=0"));
        let reads=include_str!("desktop_reads.rs");
        assert!(!reads.contains("usage::observed_token_totals("));
        assert!(!reads.contains("usage::execution_totals("));
    }

    #[test]
    fn stateless_totals_continuations_inherit_the_previous_assignment_not_a_reused_root() {
        let root=CommandId::new();
        let other=CommandId::new();
        let tail=CommandId::new();
        let next=CommandId::new();
        let ticket=TicketId::new();
        let second=TicketId::new();
        let mut owners=[(root,[ticket].into()),(other,[second].into())].into();
        let previous=[(other,root),(tail,other),(next,tail)].into();
        inherit_owners(&mut owners,&previous);
        assert_eq!(owners[&root],[ticket].into());
        assert_eq!(owners[&other],[second].into());
        assert_eq!(owners[&tail],[second].into());
        assert_eq!(owners[&next],[second].into());
        let first=owners.clone();
        inherit_owners(&mut owners,&previous);
        assert_eq!(owners,first);
    }
}
