use super::{Duration, FactoryClient, PresenceError, RegistrationId, RunnerId};
use axum::{
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
    routing::get,
    Router,
};
use futures_util::StreamExt;

#[tokio::test]
async fn continuous_presence_keeps_the_http_body_open_and_reports_disconnect() {
    let (close, closed) = tokio::sync::oneshot::channel::<()>();
    let closed = std::sync::Arc::new(tokio::sync::Mutex::new(Some(closed)));
    let app = Router::new().route(
        "/v1/runners/{runner}/presence",
        get(move || {
            let closed = closed.clone();
            async move {
                let closed = closed.lock().await.take().unwrap();
                let events = futures_util::stream::once(async {
                    Ok::<_, std::convert::Infallible>(Event::default().event("connected").data("1"))
                })
                .chain(futures_util::stream::once(async move {
                    let _ = closed.await;
                    Ok(Event::default().event("disconnected").data("1"))
                }));
                Sse::new(events)
                    .keep_alive(KeepAlive::new().interval(Duration::from_millis(5)))
                    .into_response()
            }
        }),
    );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let client = FactoryClient::new(
        &format!("http://{address}"),
        "test-runner-presence-token-0123456789",
    )
    .unwrap();
    let mut presence = client
        .runner_presence(RunnerId::new(), RegistrationId::new())
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(40), presence.wait())
            .await
            .is_err(),
        "Transport keepalives must not finish the presence connection"
    );
    close.send(()).unwrap();
    let error = tokio::time::timeout(Duration::from_secs(2), presence.wait())
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(error, PresenceError::Closed));
    assert!(error.to_string().contains("closed by peer"));
    server.abort();
}

#[tokio::test]
async fn presence_read_failure_is_distinct_from_a_clean_close_and_an_idle_timeout() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    let (close, closed) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        let (mut stream, _) = socket.accept().await.unwrap();
        let mut request = [0; 4096];
        stream.read(&mut request).await.unwrap();
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\n").await.unwrap();
        let _ = closed.await;
        // Truncate the HTTP body instead of sending the terminating chunk.
    });
    let client = FactoryClient::new(
        &format!("http://{address}"),
        "test-runner-presence-token-0123456789",
    )
    .unwrap();
    let mut presence = client
        .runner_presence(RunnerId::new(), RegistrationId::new())
        .await
        .unwrap();
    close.send(()).unwrap();
    let error = tokio::time::timeout(Duration::from_secs(2), presence.wait())
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(error, PresenceError::Read(_)));
    let message = error.to_string();
    assert!(message.contains("read failed"));
    assert!(
        !message.contains(&address.to_string()),
        "Request URLs must not enter connection diagnostics"
    );
    assert_ne!(message, PresenceError::Closed.to_string());
    assert_ne!(message, PresenceError::IdleTimeout.to_string());
    server.await.unwrap();
}
