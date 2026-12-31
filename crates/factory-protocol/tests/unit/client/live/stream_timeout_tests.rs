use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn silent_peer(
    headers: bool,
) -> (
    String,
    tokio::sync::oneshot::Receiver<()>,
    tokio::task::JoinHandle<()>,
) {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    let (seen, received) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut stream, _) = socket.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(stream.read_u8().await.unwrap());
        }
        if headers {
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").await.unwrap();
        }
        seen.send(()).unwrap();
        std::future::pending::<()>().await;
        drop(stream);
    });
    (base, received, server)
}

async fn advance_past_read_timeout(task: &tokio::task::JoinHandle<impl Send>) {
    // Let socket readiness and the response reader install their timers before
    // freezing time; no wall-clock wait or external service is needed.
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert!(!task.is_finished());
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(76)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn queue_stream_without_keepalives_times_out_before_its_hour_deadline() {
    let (base, received, server) = silent_peer(true).await;
    let client = FactoryClient::new(&base, &"t".repeat(32))
        .unwrap()
        .waiting_for_work(20);
    let task = tokio::spawn(async move {
        client
            .queue::<Vec<u8>>("/queue".into(), RegistrationId::new())
            .await
    });
    received.await.unwrap();
    advance_past_read_timeout(&task).await;
    assert!(
        task.is_finished(),
        "A silent queue must not retain its connection for an hour"
    );
    assert!(matches!(
        task.await.unwrap(),
        Err(ClientError::RequestTimeout)
    ));
    server.abort();
}

#[tokio::test]
async fn release_listener_uses_the_stream_idle_deadline_not_the_plain_http_client() {
    let (base, received, server) = silent_peer(true).await;
    let client = FactoryClient::new(&base, &"t".repeat(32)).unwrap();
    let task = tokio::spawn(async move {
        client
            .listen_for_release(RunnerId::new(), RegistrationId::new(), &[])
            .await
    });
    received.await.unwrap();
    advance_past_read_timeout(&task).await;
    assert!(
        task.is_finished(),
        "A silent release stream must not hang for an hour"
    );
    assert!(matches!(
        task.await.unwrap(),
        Err(ClientError::RequestTimeout)
    ));
    server.abort();
}

#[tokio::test]
async fn presence_without_response_headers_times_out_before_its_day_deadline() {
    let (base, received, server) = silent_peer(false).await;
    let client = FactoryClient::new(&base, &"t".repeat(32)).unwrap();
    let task = tokio::spawn(async move {
        client
            .runner_presence(RunnerId::new(), RegistrationId::new())
            .await
    });
    received.await.unwrap();
    advance_past_read_timeout(&task).await;
    assert!(
        task.is_finished(),
        "Presence establishment must not hang for a day"
    );
    assert!(matches!(
        task.await.unwrap(),
        Err(ClientError::RequestTimeout)
    ));
    server.abort();
}

#[tokio::test]
async fn nonstreaming_management_keeps_its_own_long_response_deadline() {
    let (base, received, server) = silent_peer(false).await;
    let client = FactoryClient::new(&base, &"t".repeat(32)).unwrap();
    let task = tokio::spawn(async move {
        client
            .http
            .post(format!("{base}/management"))
            .timeout(Duration::from_secs(310))
            .send()
            .await
    });
    received.await.unwrap();
    advance_past_read_timeout(&task).await;
    assert!(
        !task.is_finished(),
        "The stream idle deadline must not truncate management requests"
    );
    task.abort();
    server.abort();
}

#[tokio::test]
async fn silent_presence_reports_an_idle_timeout_with_the_native_read_deadline() {
    let (base, received, server) = silent_peer(true).await;
    let client = FactoryClient::new(&base, &"t".repeat(32)).unwrap();
    let mut presence = client
        .runner_presence(RunnerId::new(), RegistrationId::new())
        .await
        .unwrap();
    received.await.unwrap();
    let task = tokio::spawn(async move { presence.wait().await });
    advance_past_read_timeout(&task).await;
    assert!(task.is_finished());
    assert!(matches!(
        task.await.unwrap(),
        Err(crate::client::PresenceError::IdleTimeout)
    ));
    server.abort();
}

#[tokio::test]
async fn presence_with_a_stalled_tls_handshake_uses_the_connect_deadline() {
    let (base, received, server) = silent_tls_peer().await;
    let client = FactoryClient::new(&base, &"t".repeat(32)).unwrap();
    let task = tokio::spawn(async move {
        client
            .runner_presence(RunnerId::new(), RegistrationId::new())
            .await
    });
    received.await.unwrap();
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert!(!task.is_finished());
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(6)).await;
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert!(
        task.is_finished(),
        "A stream's total deadline must not extend TLS establishment"
    );
    assert!(matches!(
        task.await.unwrap(),
        Err(ClientError::RequestTimeout)
    ));
    server.abort();
}

async fn silent_tls_peer() -> (
    String,
    tokio::sync::oneshot::Receiver<()>,
    tokio::task::JoinHandle<()>,
) {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("https://{}", socket.local_addr().unwrap());
    let (seen, received) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut stream, _) = socket.accept().await.unwrap();
        stream.read_u8().await.unwrap();
        seen.send(()).unwrap();
        std::future::pending::<()>().await;
        drop(stream);
    });
    (base, received, server)
}

#[tokio::test]
async fn keepalives_reset_the_read_deadline_without_shortening_the_stream_lifetime() {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    let (send, mut chunks) = tokio::sync::mpsc::channel::<()>(1);
    let server = tokio::spawn(async move {
        let (mut stream, _) = socket.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(stream.read_u8().await.unwrap());
        }
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").await.unwrap();
        while chunks.recv().await.is_some() {
            stream.write_all(b"3\r\n:\n\n\r\n").await.unwrap();
        }
        stream.write_all(b"0\r\n\r\n").await.unwrap();
    });
    let client = FactoryClient::new(&base, &"t".repeat(32)).unwrap();
    let mut response = client
        .streams
        .get(format!("{base}/queue"))
        .timeout(Duration::from_secs(3605))
        .send()
        .await
        .unwrap();
    tokio::time::pause();
    for _ in 0..4 {
        tokio::time::advance(Duration::from_secs(30)).await;
        send.send(()).await.unwrap();
        assert_eq!(response.chunk().await.unwrap().unwrap().as_ref(), b":\n\n");
    }
    drop(send);
    assert!(response.chunk().await.unwrap().is_none());
    server.await.unwrap();
}
