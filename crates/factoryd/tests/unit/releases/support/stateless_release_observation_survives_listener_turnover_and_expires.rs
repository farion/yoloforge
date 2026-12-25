#[test]
fn stateless_release_observation_survives_listener_turnover_and_expires() {
    let (sender, receiver) = oneshot::channel();
    let mut slot = Listening {
        registration: RegistrationId::new(), observations: vec![],
        observed_at: std::time::Instant::now(), sender: Some(sender),
        pending: None, dispatched: false,
    };
    drop(receiver);
    assert!(slot.fresh(), "closing a poll must not remove Runner availability");
    slot.observed_at -= Duration::from_secs(31);
    assert!(!slot.fresh(), "old observations must not advertise availability indefinitely");
}
