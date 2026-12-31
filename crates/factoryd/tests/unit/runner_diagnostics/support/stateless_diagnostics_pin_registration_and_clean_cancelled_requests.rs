#[test]
fn stateless_diagnostics_pin_registration_and_clean_cancelled_requests() {
    let broker = Arc::new(Broker::default());
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let id = RequestId::new();
    let (reply, mut receive) = oneshot::channel();
    broker.pending.lock().unwrap().insert(
        id,
        Pending {
            runner,
            registration,
            job: None,
            reply,
        },
    );
    assert!(!broker.complete(
        runner,
        RegistrationId::new(),
        id,
        Page::error("invalid_query")
    ));
    assert!(!broker.complete(
        RunnerId::new(),
        registration,
        id,
        Page::error("invalid_query")
    ));
    assert!(broker.complete(runner, registration, id, Page::error("invalid_query")));
    assert!(receive.try_recv().is_ok());
    let (reply, _) = oneshot::channel();
    broker.pending.lock().unwrap().insert(
        id,
        Pending {
            runner,
            registration,
            job: None,
            reply,
        },
    );
    drop(Cleanup(broker.clone(), id));
    assert!(broker.pending.lock().unwrap().is_empty());
}
