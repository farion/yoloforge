#[test]
fn stateless_file_preview_only_accepts_the_dispatched_runner_registration() {
    let broker = Arc::new(Broker::default());
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let id = RequestId::new();
    let command = CommandId::new();
    let (response, mut received) = oneshot::channel();
    broker.pending.lock().unwrap().insert(
        id,
        Pending {
            runner,
            registration,
            job: Some(Job {
                id,
                command,
                request: factory_protocol::file_preview::Request {
                    target: "docs/report.md".into(),
                    offset: None,
                    version: None,
                },
            }),
            response,
        },
    );
    let cleanup = Cleanup(broker.clone(), id);
    assert!(!broker.complete(runner, registration, id, Preview::FileUnavailable));
    assert!(broker.take_job(RunnerId::new(), registration).is_none());
    assert!(broker.take_job(runner, RegistrationId::new()).is_none());
    assert_eq!(
        broker.take_job(runner, registration).unwrap().command,
        command
    );
    assert!(broker.take_job(runner, registration).is_none());
    assert!(!broker.complete(runner, RegistrationId::new(), id, Preview::FileUnavailable));
    assert!(broker.complete(
        runner,
        registration,
        id,
        Preview::Text {
            content: "worktree text".into()
        }
    ));
    assert!(
        matches!(received.try_recv(), Ok(Preview::Text { content }) if content == "worktree text")
    );
    drop(cleanup);
    assert!(broker.pending.lock().unwrap().is_empty());
}
