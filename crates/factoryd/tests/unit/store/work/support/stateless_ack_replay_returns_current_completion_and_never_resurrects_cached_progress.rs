#[test]
fn stateless_ack_replay_returns_current_completion_and_never_resurrects_cached_progress() {
    for state in [
        CommandState::Accepted,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        assert!(!acknowledgement_needs_admission(true, state).unwrap());
        assert!(!acknowledgement_needs_admission(false, state).unwrap());
    }
    assert!(acknowledgement_needs_admission(false, CommandState::Pending).unwrap());
    assert!(acknowledgement_needs_admission(true, CommandState::Pending).is_err());
    let body = AckCommand {
        request_id: RequestId::new(),
        ownership_epoch: 1,
    };
    let fingerprint = super::mutation::fingerprint("command.ack/runner/command", &body).unwrap();
    assert_ne!(
        fingerprint,
        super::mutation::fingerprint("command.ack/runner/other", &body).unwrap()
    );
    assert_ne!(
        fingerprint,
        super::mutation::fingerprint(
            "command.ack/runner/command",
            &AckCommand {
                ownership_epoch: 2,
                ..body
            }
        )
        .unwrap()
    );
}
