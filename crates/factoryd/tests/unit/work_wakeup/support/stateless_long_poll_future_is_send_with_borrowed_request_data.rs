#[tokio::test]
async fn stateless_long_poll_future_is_send_with_borrowed_request_data() {
    fn require_send<T: Send>(future: T) -> T {
        future
    }
    let channel = Notify::new();
    let headers = axum::http::HeaderMap::new();
    let work = receive_with_events(
        &channel,
        None,
        Instant::now(),
        || async {
            tokio::task::yield_now().await;
            Ok::<_, ()>(headers.len())
        },
        |_, _| false,
    );
    assert_eq!(require_send(work).await, Ok(0));
}
