fn historical_reviewer() -> RunnerCommand {
    serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
        "agent_spec":{"role":"reviewer","prompt":DEFECT_POLICY,"profile":ExecutionProfile::default()}
    })).unwrap()
}

#[test]
fn stateless_queued_rework_survives_review_policy_changes_until_dispatch() {
    let reviewer = historical_reviewer();
    assert!(!current_review(&reviewer));
    let followup = "Nur die fehlende Berechtigungsprüfung ergänzen.";
    let request = rework_request(Revision(71), "Nutzerziel", followup);
    assert_eq!(request.expected_revision, Revision(71));
    assert_eq!(request.kind, CommandKind::RunAgent);
    let prompt = request.prompt.unwrap();
    assert!(prompt.contains("Nutzerziel"));
    assert_eq!(prompt.matches(followup).count(), 1);
}

#[test]
fn stateless_review_recovery_keeps_source_identity_and_reports_the_error() {
    let source = CommandId::new();
    let mut reviewer = historical_reviewer();
    let (_, fallback, _) = review_retry(Some(source), &reviewer, "Old policy");
    assert!(fallback.starts_with("Old policy"));
    reviewer.result = Some(CommandOutput::ReviewError {
        review_error: "Agent offline".into(),
    });
    let (state, note, event) = review_retry(Some(source), &reviewer, "Old policy");
    assert_eq!(state, TicketState::ValidationReviewFailed);
    assert_eq!(state.lifecycle(), TicketState::Validating);
    assert!(note.starts_with("Agent offline"));
    assert_eq!(
        event,
        serde_json::json!({"source_command_id":source,"command_id":reviewer.id})
    );
}
