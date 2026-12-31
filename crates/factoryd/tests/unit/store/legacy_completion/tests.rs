use super::*;
#[test]
fn stateless_legacy_proof_rejects_bad_oids_and_ambiguous_replacements() {
    let mut proof = valid_proof();
    assert!(validate(&proof).is_ok());
    proof.snapshot = "not an oid".into();
    assert!(validate(&proof).is_err());
    proof.snapshot = "a".repeat(40);
    proof.target_revision = 0;
    assert!(validate(&proof).is_err());
    proof.target_revision = 1;
    proof.replacement_reason = Some(" ".into());
    assert!(validate(&proof).is_err());
    proof.replacement_reason = Some("Reviewed correction integrated on main".into());
    assert!(validate(&proof).is_ok());
}

#[test]
fn stateless_legacy_adoption_never_fabricates_completion_or_runner_receipts() {
    let mut proof = valid_proof();
    let mut note = String::from("Original");
    proof.replacement_reason = Some("Reviewed fix".into());
    let (state, receipt) = adoption(&proof, &mut note);
    assert_eq!(state, TicketState::TargetMainConfirmed);
    assert_eq!(receipt.request_id, proof.request_id);
    assert_eq!(receipt.command_id, proof.command);
    assert_eq!(receipt.expected_revision, proof.expected_revision);
    assert_eq!(receipt.integrated_snapshot, proof.snapshot);
    assert_eq!(receipt.target_commit, proof.observed_main);
    assert_ne!(receipt.target_commit, proof.integrated);
    assert!(note.starts_with("Original\n"));
    assert!(note.contains("Reviewed fix"));
}

fn valid_proof() -> LegacyCompletionProof {
    LegacyCompletionProof {
        request_id: RequestId::new(),
        ticket: TicketId::new(),
        expected_revision: Revision(1),
        command: CommandId::new(),
        source: CommandId::new(),
        project: ProjectId::new(),
        target_runner: RunnerId::new(),
        target_path: "/repo".into(),
        target_revision: 1,
        branch: "main".into(),
        snapshot: "a".repeat(40),
        integrated: "b".repeat(40),
        observed_main: "c".repeat(40),
        replacement_reason: None,
    }
}
