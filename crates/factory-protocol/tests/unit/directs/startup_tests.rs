use super::*;

#[test]
fn late_startup_updates_do_not_replace_command_outcomes_or_regular_waits() {
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
        "ownership_epoch": 1, "kind": "run_agent", "state": "accepted", "created_unix_ms": 1,
        "agent_spec": {"role": ROLE, "prompt": "", "profile": ExecutionProfile::default()}
    }))
    .unwrap();
    command.state = CommandState::Pending;
    assert!(accepts_startup_step(&command, "runner_wait"));
    assert!(!accepts_startup_step(&command, "session"));
    command.state = CommandState::Accepted;
    assert!(!accepts_startup_step(&command, "runner_wait"));
    assert!(accepts_startup_step(&command, "opencode"));
    assert!(!accepts_startup_step(&command, "clone"));
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    assert!(accepts_startup_step(&command, "mcp_wait"));
    command.agent_spec.as_mut().unwrap().discussion = true;
    assert!(!accepts_startup_step(&command, "opencode"));
    command.agent_spec.as_mut().unwrap().discussion = false;
    let mut progress = startup_progress(&command, "session", "");
    progress.summary = AGENT_START_GRANT.into();
    command.agent_progress = Some(progress.clone());
    assert!(accepts_startup_step(&command, "session"));
    for summary in [
        PROMPT_DELIVERY_WAIT,
        PROMPT_QUEUED_WAIT,
        PROMPT_HISTORY_WAIT,
        "Wartet auf MCP: GitHub",
    ] {
        progress.summary = summary.into();
        command.agent_progress = Some(progress.clone());
        assert!(!accepts_startup_step(&command, "send"));
    }
    progress.phase = AgentPhase::Running;
    command.agent_progress = Some(progress);
    assert!(!accepts_startup_step(&command, "opencode_retry"));
    command.agent_progress = None;
    command.state = CommandState::Failed;
    assert!(!accepts_startup_step(&command, "send"));
}
