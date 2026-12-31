#[test]
fn manual_continue_after_provider_failure_preserves_role_and_completion_guards() {
    let mut previous: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"failed", "created_unix_ms":1,
        "agent_spec":{"prompt":"Original request", "profile":ExecutionProfile::default()}
    }))
    .unwrap();
    let result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: previous.session_id(),
            message_id: agent_message_id(previous.id),
            phase: AgentPhase::Failed,
            summary: "OpenCode execution failed; inspect session history".into(),
        },
    });
    let mut spec = previous.agent_spec.clone().unwrap();
    spec.prompt = "continue".into();
    spec.manual_turn = true;
    assert!(allows_failed_predecessor(&spec, &previous, &result));
    assert!(!allows_failed_predecessor(&spec, &previous, &None));
    spec.manual_turn = false;
    assert!(!allows_failed_predecessor(&spec, &previous, &result));
    spec.prompt = INTENT_RECOVERY_PROMPT.into();
    assert!(allows_failed_predecessor(&spec, &previous, &result));
    previous.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    assert!(!allows_failed_predecessor(&spec, &previous, &result));
    previous.agent_spec.as_mut().unwrap().role.clear();
    previous.agent_spec.as_mut().unwrap().read_only = true;
    assert!(!allows_failed_predecessor(&spec, &previous, &result));
}
