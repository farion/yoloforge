#[tokio::test]
async fn sync_event_keepalives_do_not_return_work_and_transport_errors_do_not_retry() {
    let before = RequestId::new();
    let changed = RequestId::new();
    let mut replies = std::collections::VecDeque::from([Ok(before), Ok(before), Ok(changed)]);
    assert_eq!(
        changed_sync_cursor(before, || std::future::ready(replies.pop_front().unwrap()))
            .await
            .unwrap(),
        changed
    );
    assert!(replies.is_empty());
    let mut calls = 0;
    assert!(matches!(
        changed_sync_cursor(before, || {
            calls += 1;
            std::future::ready(Err(ClientError::Transport("connection reset".into())))
        })
        .await,
        Err(ClientError::Transport(_))
    ));
    assert_eq!(calls, 1);
}
