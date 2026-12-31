#[test]
fn stateless_review_requires_completion_not_a_saved_snapshot_or_positive_interim_report() {
    let mut source: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
        "agent_spec":{"role":"implementer","prompt":"Finish the feature","profile":ExecutionProfile::default()}
    })).unwrap();
    for (phase, summary, reviewable) in [
        (
            AgentPhase::Succeeded,
            "Implementation and regression tests complete".to_string(),
            true,
        ),
        (
            AgentPhase::Failed,
            format!("{SESSION_STOPPED_PREFIX}\nPositive partial report"),
            false,
        ),
        (
            AgentPhase::Succeeded,
            format!(
                "{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}\nPositive partial report"
            ),
            false,
        ),
        (
            AgentPhase::Succeeded,
            format!(
                "{PUBLICATION_PREPARED_PREFIX}\n{NO_GIT_CHANGES_MARKER}\n{SESSION_STOPPED_PREFIX}"
            ),
            false,
        ),
    ] {
        source.result = Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: source.session_id(),
                message_id: agent_message_id(source.id),
                phase,
                summary,
            },
        });
        assert_eq!(response(&source).is_some(), reviewable);
    }
    assert!(REVIEW_INSTRUCTIONS.contains("Akzeptanzkriterien erfüllt"));
    assert!(REVIEW_INSTRUCTIONS.contains("Zwischenbericht"));
}
