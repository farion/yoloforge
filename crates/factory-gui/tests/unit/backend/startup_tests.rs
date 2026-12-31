use super::*;

#[test]
fn healthy_live_snapshots_have_no_periodic_refresh_but_transport_failures_retry() {
    assert_eq!(snapshot_retry_delay(true, true), None);
    assert_eq!(
        snapshot_retry_delay(true, false),
        Some(Duration::from_secs(10))
    );
    assert_eq!(
        snapshot_retry_delay(false, true),
        Some(Duration::from_secs(3))
    );
    assert_eq!(
        snapshot_retry_delay(false, false),
        Some(Duration::from_secs(3))
    );
}

#[tokio::test]
async fn closed_event_subscription_does_not_turn_into_an_idle_refresh_loop() {
    let (sender, mut receiver) = tokio::sync::watch::channel(0_u64);
    drop(sender);
    assert!(tokio::time::timeout(
        Duration::from_millis(20),
        wait_for_snapshot(&mut receiver, None, Duration::from_millis(1))
    )
    .await
    .is_err());
}

#[tokio::test]
async fn snapshots_wait_for_events_and_coalesce_bursts() {
    let (sender, mut receiver) = tokio::sync::watch::channel(0_u64);
    assert!(tokio::time::timeout(
        Duration::from_millis(20),
        wait_for_snapshot(&mut receiver, None, Duration::from_millis(5))
    )
    .await
    .is_err());
    sender.send(1).unwrap();
    let updates = async {
        tokio::time::sleep(Duration::from_millis(5)).await;
        sender.send(2).unwrap();
    };
    tokio::join!(
        wait_for_snapshot(&mut receiver, None, Duration::from_millis(20)),
        updates
    );
    assert_eq!(*receiver.borrow(), 2);
    assert!(!receiver.has_changed().unwrap());
    // An event arriving during a request remains pending for the next one.
    sender.send(3).unwrap();
    tokio::time::timeout(
        Duration::from_millis(100),
        wait_for_snapshot(&mut receiver, None, Duration::from_millis(1)),
    )
    .await
    .unwrap();
    assert!(!receiver.has_changed().unwrap());
    // Only an offline or legacy transport gets a timed recovery read.
    tokio::time::timeout(
        Duration::from_millis(100),
        wait_for_snapshot(
            &mut receiver,
            Some(Duration::from_millis(5)),
            Duration::from_millis(1),
        ),
    )
    .await
    .unwrap();
}

#[test]
fn snapshot_failures_retry_once_only_after_success() {
    let mut status = SnapshotStatus::default();
    assert!(status.report_failure(&ClientError::Transport("connection reset".into())));
    status.succeeded();
    assert!(!status.report_failure(&ClientError::DesktopSnapshotTimeout));
    status.succeeded();
    assert!(!status.report_failure(&ClientError::Transport("connection reset".into())));
    assert!(status.report_failure(&ClientError::Transport("connection reset".into())));
    status.succeeded();
    assert!(status.report_failure(&ClientError::InvalidResponse));
}
#[tokio::test]
async fn desktop_reconnects_and_client_clones_send_the_same_presence_identity() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            loop {
                let mut chunk = [0; 4096];
                let read = stream.read(&mut chunk).unwrap();
                request.extend_from_slice(&chunk[..read]);
                if read == 0 || request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    break;
                }
            }
            requests.push(String::from_utf8(request).unwrap().to_ascii_lowercase());
            stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
        }
        requests
    });
    let id = RequestId::new();
    let endpoint = format!("http://{address}");
    let client = FactoryClient::new_desktop(
        &endpoint,
        "desktop-presence-test-token-at-least-32-bytes",
        id,
    )
    .unwrap();
    let _ = client.desktop_snapshot().await;
    let _ = client.clone().desktop_snapshot().await;
    let reconnected = FactoryClient::new_desktop(
        &endpoint,
        "desktop-presence-rotated-token-at-least-32-bytes",
        id,
    )
    .unwrap();
    let _ = reconnected.desktop_snapshot().await;
    for request in server.join().unwrap() {
        assert!(request.contains(&format!("x-factory-client-id: {id}\r\n")));
        assert!(request.contains("x-factory-client-kind: desktop\r\n"));
    }
}

#[tokio::test]
async fn lost_oauth_completion_response_uses_only_the_exact_status_read() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let path = "/v1/model-settings/accesses/factory-test/openai/oauth/complete";
    let server = std::thread::spawn(move || {
        for (method, target, response) in [
            ("POST", path.to_string(), None),
            (
                "GET",
                format!("{path}/test-1"),
                Some(
                    r#"{"access_id":"factory-test","attempt_id":"test-1","outcome":{"state":"completing"}}"#,
                ),
            ),
            (
                "GET",
                format!("{path}/test-1"),
                Some(
                    r#"{"access_id":"factory-test","attempt_id":"test-1","outcome":{"connected":true}}"#,
                ),
            ),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let header = String::from_utf8(request).unwrap();
            assert!(header.starts_with(&format!("{method} {target} HTTP/1.1\r\n")));
            if let Some(response) = response {
                assert!(!header.contains("test-code"));
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}", response.len()).unwrap();
            } else {
                // Consume the submitted body, then drop the connection without a response.
                let length = header
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|v| v.parse::<usize>().ok())
                    })
                    .unwrap();
                let mut body = vec![0; length];
                stream.read_exact(&mut body).unwrap();
                assert!(String::from_utf8(body).unwrap().contains("test-code"));
            }
        }
    });
    let client = FactoryClient::new(&endpoint, "desktop-test-token-at-least-32-bytes").unwrap();
    let first = perform_request(
        &client,
        "POST",
        path,
        &serde_json::json!({"attempt_id":"test-1","code":"test-code"}),
    )
    .await;
    assert!(first.unwrap_err().uncertain);
    let result =
        oauth_completion_status(&client, path, &serde_json::json!({"attempt_id":"test-1"}))
            .await
            .unwrap();
    assert_eq!(result["connected"], true);
    server.join().unwrap();
}

#[tokio::test]
async fn unstructured_view_404_does_not_assume_an_old_server() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = stream.read(&mut request).unwrap();
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
    });
    let client = FactoryClient::new(
        &format!("http://{address}"),
        "desktop-startup-test-token-at-least-32-bytes",
    )
    .unwrap();
    let error = client
        .desktop_view(&Default::default())
        .await
        .err()
        .unwrap();
    let message = snapshot_error(&error);
    assert!(message.contains("/v1/desktop/view"));
    assert!(message.contains("Proxy-Routing"));
    let mut state = SnapshotStatus::default();
    state.succeeded();
    assert!(!state.report_failure(&error));
    assert!(state.report_failure(&error));
    assert!(!message.contains("aktuelle Revision"));
    server.join().unwrap();
}
