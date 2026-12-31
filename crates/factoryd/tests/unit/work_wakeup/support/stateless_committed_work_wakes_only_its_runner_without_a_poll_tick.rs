#[tokio::test]
async fn stateless_committed_work_wakes_only_its_runner_without_a_poll_tick() {
    use factory_core::CommandKind;
    use std::time::Duration;
    let wakes = Wakeups::default();
    let runner = RunnerId::new();
    let channel = wakes.channel(runner);
    let other = wakes.channel(RunnerId::new());
    let not_for_other = other.notified();
    for kind in [CommandKind::PrepareWorkspace, CommandKind::RunAgent] {
        let durable = std::cell::Cell::new(None);
        let (scanned, initial_scan) = tokio::sync::oneshot::channel();
        let scanned = std::cell::Cell::new(Some(scanned));
        let inbox = receive_with_events(
            &channel,
            None,
            Instant::now() + Duration::from_secs(10),
            || async {
                let result = durable.get();
                if let Some(first) = scanned.take() {
                    let _ = first.send(());
                }
                Ok::<_, ()>(result)
            },
            |found, _| found.is_some(),
        );
        let commit = async {
            initial_scan.await.unwrap();
            let at = Instant::now();
            durable.set(Some((kind, at)));
            wakes.wake(runner);
        };
        let ((actual, at), ()) = tokio::time::timeout(Duration::from_millis(50), async {
            let (work, ()) = tokio::join!(inbox, commit);
            (work.unwrap().unwrap(), ())
        })
        .await
        .unwrap();
        assert_eq!(actual, kind);
        assert!(at.elapsed() < Duration::from_millis(50));
        // A dropped request does not consume any work. A new request reconciles
        // immediately, even though no notification is sent on reconnect.
        assert_eq!(
            receive_with_events(
                &channel,
                None,
                Instant::now() + Duration::from_secs(10),
                || async { Ok::<_, ()>(durable.get()) },
                |found, _| found.is_some()
            )
            .await
            .unwrap()
            .unwrap()
            .0,
            kind
        );
    }
    assert!(
        tokio::time::timeout(Duration::from_millis(2), not_for_other)
            .await
            .is_err()
    );
}
