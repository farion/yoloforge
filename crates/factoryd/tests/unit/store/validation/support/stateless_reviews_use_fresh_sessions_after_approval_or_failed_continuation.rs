#[test]
fn stateless_reviews_use_fresh_sessions_after_approval_or_failed_continuation() {
    let ticket = TicketId::new();
    let mut previous: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
        "ownership_epoch": 1, "kind": "run_agent", "state": "succeeded", "created_unix_ms": 1,
        "agent_spec": {"prompt": "Review", "profile": ExecutionProfile::default(),
            "role": "reviewer", "read_only": true, "review_of": ticket, "review_source": CommandId::new()}
    })).unwrap();
    previous.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: previous.session_id(),
            message_id: agent_message_id(previous.id),
            phase: AgentPhase::Succeeded,
            summary: r#"{"action":"approve"}"#.into(),
        },
    });
    for failed in [false, true] {
        if failed {
            previous.state = CommandState::Failed;
            let Some(CommandOutput::Agent { agent }) = &mut previous.result else {
                unreachable!()
            };
            agent.phase = AgentPhase::Failed;
            agent.summary = factory_protocol::releases::CONTINUATION_NOT_SENT.into();
        }
        let mut next = previous.clone();
        next.id = CommandId::new();
        next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: previous.session_root(),
            previous_command_id: previous.id,
        });
        let source = CommandId::new();
        configure_review(&mut next, ticket, source).unwrap();
        assert_eq!(next.session_root(), next.id);
        assert_ne!(next.session_id(), previous.session_id());
        let spec = next.agent_spec.as_ref().unwrap();
        assert_eq!(spec.review_of, Some(ticket));
        assert_eq!(spec.review_source, Some(source));
        assert_eq!(spec.prompt, previous.agent_spec.as_ref().unwrap().prompt);
        assert_eq!(spec.profile, previous.agent_spec.as_ref().unwrap().profile);
        assert!(spec.read_only);
    }
}
