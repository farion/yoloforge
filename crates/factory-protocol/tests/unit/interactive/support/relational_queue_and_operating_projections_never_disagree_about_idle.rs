#[test]
fn relational_queue_and_operating_projections_never_disagree_about_idle() {
    use directs::DirectQueueWait as Q;
    use serde_json::json;
    let command = CommandId::new();
    let mut snapshot:Snapshot=serde_json::from_value(json!({
        "protocol_version":PROTOCOL_VERSION,"server_version":"test","boot_id":BootId::new(),"revision":1,"runners":[],
        "commands":[{"id":command,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1}],
        "directs":[{"id":CommandId::new(),"project_id":ProjectId::new(),"state":"open",
            "release_agent":true,"created_unix_ms":1,"current_command_id":command,"preparation_failed":false}]
    })).unwrap();
    for (wait, expected) in [
        (Q::Publication, InteractiveState::Finalizing),
        (Q::Admission, InteractiveState::Delivering),
        (Q::CurrentTurn, InteractiveState::WaitingTurn),
        (Q::Paused, InteractiveState::Paused),
        (
            Q::Retry("Git capture failed".into()),
            InteractiveState::Retry("Git capture failed".into()),
        ),
    ] {
        snapshot.directs[0].queue_wait = Some(wait);
        assert_eq!(project(&snapshot)[&command], expected);
    }
    snapshot.directs[0].queue_wait = None;
    assert_eq!(project(&snapshot)[&command], InteractiveState::Idle);
    snapshot.commands[0].state = CommandState::Accepted;
    snapshot.commands[0].agent_progress = Some(AgentProgress {
        session_id: snapshot.commands[0].session_id(),
        message_id: agent_message_id(command),
        phase: AgentPhase::WaitingInput,
        summary: String::new(),
    });
    snapshot.directs[0].queue_wait = Some(Q::CurrentTurn);
    assert_eq!(project(&snapshot)[&command], InteractiveState::NeedsInput);
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Unknown;
    snapshot.commands[0]
        .agent_progress
        .as_mut()
        .unwrap()
        .summary = "OpenCode HTTP 503; retrying".into();
    assert_eq!(
        project(&snapshot)[&command],
        InteractiveState::Retry("OpenCode HTTP 503; retrying".into()),
        "A queued follow-up cannot hide the current turn's technical retry"
    );
    let encoded = serde_json::to_value(&snapshot).unwrap();
    assert!(
        encoded.get("session_states").is_none(),
        "Projection is not a persisted source of truth"
    );
}
