use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(in crate::client) async fn server(
    replies: Vec<(&'static str, &'static str, Duration)>,
) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for (headers, body, delay) in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            loop {
                let mut chunk = [0; 4096];
                let size = socket.read(&mut chunk).await.unwrap();
                assert!(size > 0);
                request.extend_from_slice(&chunk[..size]);
                if let Some(end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                    let header = String::from_utf8_lossy(&request[..end]);
                    let length = header
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|value| value.parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            requests.push(String::from_utf8(request).unwrap());
            tokio::time::sleep(delay).await;
            if headers != "disconnect" {
                socket.write_all(format!("HTTP/1.1 {headers}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()).as_bytes()).await.unwrap();
            }
        }
        requests
    });
    (base, task)
}

pub(in crate::client) fn client(base: String) -> FactoryClient {
    FactoryClient {
        gzip_reports: Default::default(),
        reports: std::sync::Arc::new(crate::client::report_stream::Streams::new(
            reqwest::Client::new(),
        )),
        queue_wait_seconds: 0,
        queue_observer: None,
        command_changes: Default::default(),
        intent_documents: moka::sync::Cache::new(1),
        http: Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(100))
            .build()
            .unwrap(),
        streams: Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .read_timeout(Duration::from_secs(75))
            .build()
            .unwrap(),
        bundles: Client::builder().no_proxy().build().unwrap(),
        base,
        ping_ms: Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
        snapshot_uploads: Default::default(),
        git_headers: Default::default(),
    }
}

#[tokio::test]
async fn snapshot_delivery_lost_response_recovers_by_receipt_without_reupload() {
    let receipt = r#"{"sha256":"saved","bytes":7}"#;
    let (base, worker) = server(vec![
        ("200 OK", "null", Duration::ZERO),
        ("disconnect", "", Duration::ZERO),
        ("200 OK", receipt, Duration::ZERO),
    ])
    .await;
    let client = client(base);
    let (runner, registration, id) = (RunnerId::new(), RegistrationId::new(), CommandId::new());
    assert!(client
        .upload_snapshot_bundle(runner, registration, id, 1, None, b"journal".to_vec())
        .await
        .is_err());
    assert!(client.snapshot_delivery_ready(runner, id).is_err());
    client
        .snapshot_uploads
        .0
        .lock()
        .unwrap()
        .get_mut(&(runner, id))
        .unwrap()
        .after = Instant::now();
    let saved = client
        .clone()
        .upload_snapshot_bundle(runner, registration, id, 1, None, b"journal".to_vec())
        .await
        .unwrap();
    assert_eq!(saved.sha256, "saved");
    let requests = worker.await.unwrap();
    assert!(requests[0].starts_with("GET ") && requests[0].contains("/receipt?epoch=1"));
    assert!(requests[1].starts_with("POST ") && requests[1].ends_with("journal"));
    assert!(requests[2].starts_with("GET "));
    assert!(requests
        .iter()
        .all(|request| request.contains(&registration.to_string())));
}

#[tokio::test]
async fn snapshot_delivery_uses_bulk_deadline_not_control_deadline() {
    let (base, worker) = server(vec![
        ("200 OK", "null", Duration::ZERO),
        (
            "200 OK",
            r#"{"sha256":"saved","bytes":7}"#,
            Duration::from_millis(180),
        ),
    ])
    .await;
    let client = client(base);
    client
        .upload_snapshot_bundle(
            RunnerId::new(),
            RegistrationId::new(),
            CommandId::new(),
            1,
            Some("commit"),
            b"journal".to_vec(),
        )
        .await
        .unwrap();
    let requests = worker.await.unwrap();
    assert!(requests
        .iter()
        .all(|request| request.contains("snapshot=commit")));
}

#[tokio::test]
async fn snapshot_delivery_preserves_server_failure_and_retry_after_across_lanes() {
    let (base, worker) = server(vec![("503 Service Unavailable\r\nRetry-After: 90",
        r#"{"code":"internal","message":"Snapshot upload capacity busy; retry this upload","request_id":"00000000-0000-0000-0000-000000000001","current_revision":null}"#,
        Duration::ZERO)]).await;
    let client = client(base);
    let (runner, registration, id) = (RunnerId::new(), RegistrationId::new(), CommandId::new());
    let error = client
        .upload_snapshot_bundle(runner, registration, id, 1, None, vec![1])
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("Snapshot upload capacity busy"));
    assert!(format!("{error:#}").contains("503"));
    assert!(matches!(
        error.downcast_ref::<ClientError>(),
        Some(ClientError::Http {
            code: Some(ErrorCode::Internal),
            ..
        })
    ));
    let clone = client.clone();
    assert!(clone
        .snapshot_uploads
        .ready(runner, id, Instant::now() + Duration::from_secs(60))
        .is_err());
    let retry = clone
        .upload_snapshot_bundle(runner, registration, id, 1, None, vec![1])
        .await
        .unwrap_err();
    assert!(retry.to_string().contains("Snapshot upload capacity busy"));
    assert_eq!(worker.await.unwrap().len(), 1);
}

#[tokio::test]
async fn snapshot_delivery_preserves_non_json_gateway_failure() {
    let (base, worker) = server(vec![(
        "502 Bad Gateway",
        "upstream reset before response headers",
        Duration::ZERO,
    )])
    .await;
    let client = client(base);
    let error = client
        .upload_snapshot_bundle(
            RunnerId::new(),
            RegistrationId::new(),
            CommandId::new(),
            1,
            None,
            vec![1],
        )
        .await
        .unwrap_err();
    let diagnostic = format!("{error:#}");
    assert!(diagnostic.contains("502"));
    assert!(diagnostic.contains("upstream reset before response headers"));
    worker.await.unwrap();
}

#[test]
fn snapshot_delivery_single_flight_backoff_cancellation_and_recovery() {
    let uploads = Uploads::default();
    let clone = uploads.clone();
    let runner = RunnerId::new();
    let id = CommandId::new();
    let now = Instant::now();
    let attempt = uploads.begin(runner, id, now).unwrap();
    assert!(clone.begin(runner, id, now).is_err());
    let failure = Err(anyhow::anyhow!("HTTP 503: writer busy"));
    attempt.finish(&failure, Some(Duration::from_secs(90)));
    assert!(clone
        .begin(runner, id, now + Duration::from_secs(60))
        .err()
        .unwrap()
        .to_string()
        .contains("writer busy"));
    let attempt = clone
        .begin(runner, id, Instant::now() + Duration::from_secs(91))
        .unwrap();
    drop(attempt);
    assert!(uploads.begin(runner, id, Instant::now()).is_err());
    let attempt = uploads
        .begin(runner, id, Instant::now() + Duration::from_secs(120))
        .unwrap();
    attempt.finish(
        &Ok(BundleReceipt {
            sha256: "unchanged".into(),
            bytes: 42,
        }),
        None,
    );
    assert!(uploads.0.lock().unwrap().is_empty());
    assert!(uploads.begin(runner, id, Instant::now()).is_ok());
}
