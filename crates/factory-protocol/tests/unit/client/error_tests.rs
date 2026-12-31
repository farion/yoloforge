use super::snapshot_upload::tests::{client, server};
use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn http_rejections_remain_http_errors_never_unreachable_or_timeouts() {
    let (base, worker) = server(vec![
        ("400 Bad Request", "{}", Duration::ZERO),
        ("401 Unauthorized", "{}", Duration::ZERO),
        ("403 Forbidden", "{}", Duration::ZERO),
        ("404 Not Found", "{}", Duration::ZERO),
        ("409 Conflict", "{}", Duration::ZERO),
        ("422 Unprocessable Entity", "{}", Duration::ZERO),
        ("500 Internal Server Error", "{}", Duration::ZERO),
        ("503 Service Unavailable", "{}", Duration::ZERO),
    ])
    .await;
    let factory = client(base);
    for expected in [400, 401, 403, 404, 409, 422, 500, 503] {
        let result = FactoryClient::decode::<serde_json::Value>(
            factory
                .http
                .get(format!("{}/diagnostic", factory.base))
                .send()
                .await,
        )
        .await;
        match result.unwrap_err() {
            ClientError::Http { status, detail, .. } => {
                assert_eq!(status.as_u16(), expected);
                assert!(detail.unwrap().contains("/diagnostic"));
            }
            other => panic!("HTTP {expected} misclassified as {other:?}"),
        }
    }
    assert_eq!(
        worker.await.unwrap().len(),
        8,
        "HTTP rejection must not trigger hidden retries"
    );
}

#[tokio::test]
async fn response_header_and_body_deadlines_are_timeouts_not_unreachable() {
    for send_headers in [false, true] {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", socket.local_addr().unwrap());
        let peer = tokio::spawn(async move {
            let (mut stream, _) = socket.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            if send_headers {
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n")
                    .await
                    .unwrap();
            }
            std::future::pending::<()>().await;
            drop(stream);
        });
        let factory = client(base);
        let response = factory
            .http
            .get(format!("{}/slow", factory.base))
            .send()
            .await;
        if send_headers {
            assert!(response.is_ok(), "Exercise the response-body deadline");
        }
        let error = FactoryClient::decode::<serde_json::Value>(response)
            .await
            .unwrap_err();
        assert!(matches!(error, ClientError::RequestTimeout), "{error:?}");
        assert!(!error.to_string().contains("nicht erreichbar"));
        peer.abort();
    }
}

#[tokio::test]
async fn interrupted_response_without_a_deadline_remains_a_transport_failure() {
    let (base, worker) = server(vec![("disconnect", "", Duration::ZERO)]).await;
    let factory = client(base);
    let result = FactoryClient::decode::<serde_json::Value>(
        factory
            .http
            .get(format!("{}/disconnected", factory.base))
            .send()
            .await,
    )
    .await;
    assert!(matches!(result, Err(ClientError::Transport(_))));
    assert_eq!(worker.await.unwrap().len(), 1);
}

#[tokio::test]
async fn transport_failure_keeps_the_cause_chain_but_never_the_request_url() {
    let (base, worker) = server(vec![("disconnect", "", Duration::ZERO)]).await;
    let factory = client(base);
    let original = factory
        .http
        .get(format!("{}/private?token=must-not-appear", factory.base))
        .send()
        .await
        .unwrap_err();
    let original = original.without_url();
    let cause = std::error::Error::source(&original)
        .expect("Underlying HTTP/TCP error")
        .to_string();
    let error = ClientError::request(original);
    let ClientError::Transport(detail) = &error else {
        panic!("Unexpected classification: {error:?}")
    };
    assert!(detail.contains(&cause), "{detail}");
    assert!(detail.contains(": "), "{detail}");
    for secret in ["must-not-appear", "/private", "token=", "http://"] {
        assert!(!format!("{error:?} {error}").contains(secret));
    }
    assert!(!error.to_string().contains("nicht erreichbar"));
    assert_eq!(
        worker.await.unwrap().len(),
        1,
        "No implicit replay of a failed request"
    );
}

#[tokio::test]
async fn tls_protocol_failure_is_not_a_timeout_and_retains_its_underlying_cause() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let peer = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut hello = [0; 4096];
        assert!(stream.read(&mut hello).await.unwrap() > 0);
        // A deliberately non-TLS peer exercises rustls's original error chain.
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
        stream.shutdown().await.unwrap();
    });
    let factory = FactoryClient::new(
        &format!("https://{address}"),
        "test-only-factory-token-0123456789abcdef",
    )
    .unwrap();
    let original = factory
        .http
        .get(format!("{}/private?token=must-not-appear", factory.base))
        .send()
        .await
        .unwrap_err()
        .without_url();
    let mut cause = std::error::Error::source(&original).unwrap();
    while let Some(next) = cause.source() {
        cause = next;
    }
    let underlying = cause.to_string();
    let error = ClientError::request(original);
    assert!(matches!(&error, ClientError::Transport(_)), "{error:?}");
    assert!(error.to_string().contains(&underlying), "{error}");
    assert!(!format!("{error:?} {error}").contains("must-not-appear"));
    peer.await.unwrap();
}

#[tokio::test]
async fn broken_connection_does_not_poison_later_calls_using_the_same_client() {
    let (base, worker) = server(vec![
        ("disconnect", "", Duration::ZERO),
        ("200 OK", "{\"recovered\":true}", Duration::ZERO),
    ])
    .await;
    let factory = client(base);
    let failed = FactoryClient::decode::<serde_json::Value>(
        factory
            .http
            .get(format!("{}/first", factory.base))
            .send()
            .await,
    )
    .await;
    assert!(matches!(failed, Err(ClientError::Transport(_))));
    let recovered = FactoryClient::decode::<serde_json::Value>(
        factory
            .http
            .get(format!("{}/second", factory.base))
            .send()
            .await,
    )
    .await
    .unwrap();
    assert_eq!(recovered["recovered"], true);
    assert_eq!(worker.await.unwrap().len(), 2);
}
