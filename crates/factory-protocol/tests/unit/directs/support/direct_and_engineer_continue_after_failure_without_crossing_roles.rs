#[test]
fn direct_and_engineer_continue_after_failure_without_crossing_roles() {
    for role in [ROLE, crate::releases::AGENT_ROLE] {
        let mut previous: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
            "ownership_epoch":1, "kind":"run_agent", "state":"failed", "created_unix_ms":1,
            "agent_spec":{"role":role,"prompt":"failed script", "profile":ExecutionProfile::default()}
        })).unwrap();
        let failure = Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: previous.session_id(),
                message_id: agent_message_id(previous.id),
                phase: AgentPhase::Failed,
                summary: "exit code: 1".into(),
            },
        });
        let mut spec = previous.agent_spec.clone().unwrap();
        spec.prompt = "next prompt".into();
        assert!(allows_failed_predecessor(&spec, &previous, &failure));
        assert!(!allows_failed_predecessor(&spec, &previous, &None));
        let mut running = failure.clone();
        if let Some(CommandOutput::Agent { agent }) = &mut running {
            agent.phase = AgentPhase::Running;
        }
        assert!(!allows_failed_predecessor(&spec, &previous, &running));
        spec.read_only = true;
        assert!(!allows_failed_predecessor(&spec, &previous, &failure));
        spec.read_only = false;
        previous.agent_spec.as_mut().unwrap().read_only = true;
        assert!(!allows_failed_predecessor(&spec, &previous, &failure));
        previous.agent_spec.as_mut().unwrap().read_only = false;
        for different in ["reviewer", MERGER_ROLE, ""] {
            previous.agent_spec.as_mut().unwrap().role = different.into();
            assert!(!allows_failed_predecessor(&spec, &previous, &failure));
        }
    }
}
