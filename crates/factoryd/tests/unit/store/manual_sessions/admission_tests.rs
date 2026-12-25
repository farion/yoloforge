use super::*;

#[test]
fn stateless_manual_messages_wait_for_both_the_predecessor_and_capacity() {
    assert!(defer_turn(true,true));
    assert!(defer_turn(true,false));
    assert!(defer_turn(false,false));
    assert!(!defer_turn(false,true));
    // A stored turn keeps its identity and continuation across repeated
    // scheduler ticks. Only the tick with both gates open can take it.
    let root=CommandId::new();
    let previous=CommandId::new();
    let turn=CommandId::new();
    let mut queued=Some((root,previous,turn));
    let mut delivered=Vec::new();
    for (busy,available) in [(true,true),(false,false),(false,false),(false,true),(false,true)] {
        if !defer_turn(busy,available) {
            if let Some(message)=queued.take() {delivered.push(message);}
        }
    }
    assert_eq!(delivered,vec![(root,previous,turn)]);
}

#[test]
fn stateless_deferred_dispatch_keeps_assignment_and_consumes_only_after_queueing() {
    let source=include_str!("../../../../src/store/manual_sessions.rs");
    let dispatch=source.rsplit("pub(super) fn advance_deferred").next().unwrap()
        .split("impl Store").next().unwrap();
    assert!(dispatch.contains("ORDER BY rowid NULLS FIRST,root_id"));
    let capacity=dispatch.find("scheduler::capacity_available").unwrap();
    let queue=dispatch.find("Store::queue_command").unwrap();
    let assign=dispatch.find("assign_turn(tx").unwrap();
    let consume=dispatch.rfind("remove(tx)?").unwrap();
    assert!(capacity<queue && queue<assign && assign<consume);
    assert!(!dispatch.contains("StreamId::new()"));
    assert!(!dispatch.contains("CommandId::new()"));
}

#[test]
fn stateless_followups_resume_automatically_independently_of_prompt_text() {
    let source = include_str!("../../../../src/store/manual_sessions.rs");
    let automatic = source.rsplit("pub(super) fn advance_recovered_implementations(").next().unwrap()
        .split("pub(super) fn hold_for_followup(").next().unwrap();
    assert!(automatic.contains("NOT a.discussion AND ar.final_scan_complete"));
    assert!(automatic.contains("has_deferred(tx,root)?"));
    assert!(automatic.contains("stopped_recovery_blocked(tx,&command)?"));
    assert!(!automatic.contains("a.manual_turn"));
    assert!(!automatic.contains("prompt_utf8"),
        "Neither recovery keywords nor arbitrary prompt text decide automatic ownership");
    assert!(automatic.contains("review_handoff_ready(&command)"));
    for prompt in ["continue", "Bitte zusätzlich Barrierefreiheit berücksichtigen.", "Interview fortsetzen?"] {
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
            "agent_spec":{"role":"implementer","manual_turn":true,"prompt":prompt,"profile":ExecutionProfile::default()}
        })).unwrap();
        for (phase, summary, ready) in [
            (AgentPhase::Succeeded, format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"), true),
            (AgentPhase::Running, format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"), false),
            (AgentPhase::Failed, format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"), false),
            (AgentPhase::Succeeded, "Implementation finished without snapshot".into(), false),
            (AgentPhase::Succeeded, format!("{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}"), false),
        ] {
            command.result = Some(CommandOutput::Agent { agent: AgentProgress {
                session_id:command.session_id(),message_id:agent_message_id(command.id),phase,summary,
            }});
            assert_eq!(review_handoff_ready(&command), ready, "{prompt}");
        }
    }
}
