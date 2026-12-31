use super::*;

#[tokio::test]
async fn stateless_release_stream_refreshes_after_sync_signal_precedes_runner_application() {
    let (wake, mut changed) = tokio::sync::watch::channel(0);
    wake.send_replace(1);
    // The listener has already consumed Factory's notification, but its Runner
    // observation still predates applying that head to the local Git cache.
    changed.changed().await.unwrap();
    let (_send, receive) = oneshot::channel::<u8>();
    let window = Duration::from_secs(release_wait_seconds(20));
    let closed = std::cell::Cell::new(false);
    let result = tokio::time::timeout(
        Duration::from_secs(12),
        receive_release(
            receive,
            async {
                closed.set(true);
            },
            window,
            async {
                changed.changed().await.unwrap();
            },
        ),
    )
    .await;
    assert_eq!(
        result.unwrap(),
        None,
        "Streaming release discovery must refresh without another Factory sync event"
    );
    assert!(
        closed.get(),
        "Close under the dispatch lock before refreshing"
    );
}

#[tokio::test]
async fn stateless_release_tag_receipt_accepts_empty_body_for_changed_commit_without_reuploading_objects(
) {
    for _ in 0..2 {
        assert!(project_sync_routes::empty_git_body(Body::empty())
            .await
            .is_ok());
    }
    assert!(
        project_sync_routes::empty_git_body(Body::from("unexpected"))
            .await
            .is_err()
    );
}
