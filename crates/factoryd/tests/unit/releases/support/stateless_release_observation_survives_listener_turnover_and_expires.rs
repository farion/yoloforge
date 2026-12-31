#[test]
fn stateless_release_admission_requires_a_waiting_receiver_not_recent_metadata() {
    let (sender, receiver) = oneshot::channel();
    let mut slot = Listening {
        registration: RegistrationId::new(),
        observations: vec![],
        observed_at: std::time::Instant::now(),
        sender: Some(sender),
        pending: None,
        dispatched: false,
    };
    slot.observed_at -= Duration::from_secs(31);
    assert!(
        slot.fresh(),
        "an open receiver can accept dispatch immediately"
    );
    slot.observed_at = std::time::Instant::now();
    drop(receiver);
    assert!(
        !slot.fresh(),
        "recent metadata cannot receive work during Runner discovery"
    );
    let (sender, _receiver) = oneshot::channel();
    slot.sender = Some(sender);
    assert!(
        slot.fresh(),
        "the next waiting poll restores admission readiness"
    );
    slot.sender = None;
    assert!(!slot.fresh(), "metadata alone must never admit a release");
}
