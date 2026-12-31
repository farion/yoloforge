#[test]
fn factory_request_timeout_does_not_claim_the_factory_is_unreachable() {
    let failure = Failure::from(ClientError::RequestTimeout);
    assert_eq!(
        failure.message,
        crate::tr!("Zeitüberschreitung beim Laden der Factory-Antwort.")
    );
    assert_ne!(
        failure.message,
        Failure::from(ClientError::Transport("connection reset".into())).message
    );
    assert!(
        failure.uncertain,
        "a timed-out write may already have reached the server"
    );
}
