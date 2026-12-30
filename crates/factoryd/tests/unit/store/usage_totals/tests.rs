use super::*;
fn replace_samples(samples:&mut BTreeMap<CommandId,Vec<Sample>>,
    changed:impl IntoIterator<Item=CommandId>,fresh:Vec<Sample>) {
    for id in changed {samples.remove(&id);}
    for sample in fresh {samples.entry(sample.command).or_default().push(sample);}
}

#[test]
fn stateless_token_assignment_history_has_a_covering_event_index() {
    let schema=include_str!("../../../../postgres/169_token_assignment_event_lookup.sql");
    assert!(schema.contains("ON events(kind,aggregate_id)"));
    assert!(schema.contains("INCLUDE(command_id,previous_command_id,previous_root_id)"));
    for branch in ASSIGNMENTS.split("FROM events WHERE aggregate_id IN (SELECT id FROM scoped) AND kind IN").skip(1) {
        let kinds=branch.split('(').nth(1).unwrap().split(')').next().unwrap();
        for kind in kinds.split(',').map(str::trim) {
            assert!(schema.contains(kind), "Missing assignment kind {kind}");
        }
    }
    let migrations=include_str!("../../../../src/store/bootstrap/bridge.rs");
    assert!(migrations.contains("../../../postgres/169_token_assignment_event_lookup.sql"));
    assert!(include_str!("../../../../postgres/current/indexes.sql").contains("events_token_assignments"));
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
    let source=include_str!("../../../../src/store/usage_totals.rs").split("#[cfg(test)]").next().unwrap();
    assert!(source.contains("self.0.background(\"tokens\")?"));
    assert!(!source.contains("self.0.read()"));
    assert!(source.contains("m.command_id=ANY($2::text[])"));
    assert!(source.contains("initial || !changed.is_empty()"));
    assert!(source.contains("command_id=$1 AND revision=$2"));
    assert!(source.find("changes.publish(&mut cache.totals)").unwrap()
        <source.find("let ack=db.projection_ack_transaction()").unwrap());
    let schema=include_str!("../../../../postgres/current/token_projection.sql");
    assert!(include_str!("../../../../postgres/196_targeted_work.sql").contains("DROP TRIGGER IF EXISTS token_projection_dirty"));
    assert!(schema.contains("revision bigserial"));
    assert!(schema.contains("revision=excluded.revision"));
}

#[test]
fn stateless_token_assignment_refresh_does_not_follow_status_only_events() {
    assert!(assignment_refresh_required(false,false));
    assert!(assignment_refresh_required(false,true));
    assert!(!assignment_refresh_required(true,false));
    assert!(assignment_refresh_required(true,true));
    let source=include_str!("../../../../src/store/usage_totals.rs");
    assert!(source.contains("w.assignment_dirty"));
    assert!(source.contains("WHERE s.project_id=$1 ORDER BY w.revision"));
    assert!(ASSIGNMENTS.contains("SELECT id FROM tickets WHERE project_id=$1"));
    assert!(!source.contains("MAX(sequence) FROM events"));
}

#[test]
fn stateless_runner_presence_query_selects_latest_per_session_without_quadratic_rescans() {
    let source=include_str!("../../../../src/store.rs");
    let query=source.split("pub fn runner_presence_candidates(").nth(1).unwrap()
        .split("fn snapshot_with_usage").next().unwrap();
    assert!(query.contains("MAX(c.rowid) OVER(PARTITION BY c.kind,CASE WHEN c.kind='run_agent'"));
    assert!(query.contains("THEN COALESCE(a.continuation_root,c.id) ELSE c.stream_id END"));
    assert!(query.contains("c.kind='prepare_workspace' AND c.state='succeeded'"));
    assert!(!query.contains("FROM commands newer"));
    assert!(query.contains("command_storage::presence("));
    let presence=include_str!("../../../../src/store/command_storage/list.rs")
        .split("fn presence(").nth(1).unwrap().split("fn for_ids").next().unwrap();
    assert!(presence.contains("rowid=latest OR rowid IS NULL"));
    assert!(presence.contains("session_closures sc WHERE sc.root_command_id=x.root"));
    assert!(!presence.contains("FROM commands WHERE id IN"));
    assert!(presence.contains("read_metadata("));
    assert!(presence.contains("read_agents("));
    assert!(!presence.contains("read_previews("));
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
    let reads=include_str!("../../../../src/store/desktop_reads.rs");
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
