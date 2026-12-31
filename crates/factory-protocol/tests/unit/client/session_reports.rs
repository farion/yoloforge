use super::*;

#[tokio::test]
async fn legacy_session_posts_keep_registration_routes_and_typed_payloads() {
    use super::snapshot_upload::tests::{client, server};
    use serde_json::json;
    let mut replies = vec![("200 OK", "null", std::time::Duration::ZERO); 3];
    replies.push(("200 OK", "[]", std::time::Duration::ZERO));
    let (base, requests) = server(replies).await;
    let client = client(base);
    let runner = RunnerId::new();
    let reg = RegistrationId::new();
    let id = CommandId::new();
    let settled = RequestId::new();
    assert!(client
        .poll_session_prompt_queue(
            runner,
            reg,
            id,
            &SessionPromptQueuePoll {
                ownership_epoch: 7,
                after: 12,
                seal: true,
            }
        )
        .await
        .unwrap()
        .is_none());
    assert!(client
        .poll_session_interrupt(
            runner,
            reg,
            id,
            &SessionInterruptPoll {
                ownership_epoch: 7,
                settled: Some(settled),
                native_session_present: Some(false),
            }
        )
        .await
        .unwrap()
        .is_none());
    assert!(client
        .poll_session_selection(
            runner,
            reg,
            id,
            &crate::directs::SessionSelectionPoll {
                ownership_epoch: 7,
                settled: Some(settled),
            }
        )
        .await
        .unwrap()
        .is_none());
    assert!(client
        .sync_questions(
            runner,
            reg,
            id,
            &QuestionSnapshot {
                ownership_epoch: 7,
                family: true,
                questions: vec![],
            }
        )
        .await
        .unwrap()
        .is_empty());
    let expected = [
        (
            "prompt-queue",
            json!({"ownership_epoch":7,"after":12,"seal":true}),
        ),
        (
            "interrupt",
            json!({"ownership_epoch":7,"settled":settled,"native_session_present":false}),
        ),
        ("selection", json!({"ownership_epoch":7,"settled":settled})),
        (
            "questions",
            json!({"ownership_epoch":7,"family":true,"questions":[]}),
        ),
    ];
    for (request, (path, body)) in requests.await.unwrap().iter().zip(expected) {
        let (headers, raw) = request.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with(&format!(
            "POST /v1/runners/{runner}/commands/{id}/{path} HTTP/"
        )));
        assert!(headers
            .lines()
            .any(|line| line.eq_ignore_ascii_case(&format!("{RUNNER_HEADER}: {reg}"))));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(raw).unwrap(),
            body
        );
    }
}

#[tokio::test]
async fn overlapping_control_probes_keep_independent_receipts_and_reuse_connections() {
    use axum::{
        extract::ws::{Message, WebSocketUpgrade},
        routing::get,
        Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let opened = Arc::new(AtomicUsize::new(0));
    let count = opened.clone();
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let app = Router::new().route(
        "/v1/runners/{runner}/reports",
        get(move |ws: WebSocketUpgrade| {
            count.fetch_add(1, Ordering::SeqCst);
            let barrier = barrier.clone();
            async move {
                ws.on_upgrade(move |mut socket| async move {
                    while let Some(Ok(Message::Text(raw))) = socket.recv().await {
                        let frame: serde_json::Value = serde_json::from_str(&raw).unwrap();
                        barrier.wait().await;
                        let error = ApiError {
                            code: ErrorCode::WorkConflict,
                            message: "owner changed".into(),
                            request_id: RequestId::new(),
                            current_revision: Some(Revision(frame[2]["epoch"].as_u64().unwrap())),
                        };
                        socket
                            .send(Message::Text(
                                serde_json::to_string(&(409, error)).unwrap().into(),
                            ))
                            .await
                            .unwrap();
                    }
                })
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = FactoryClient::new(&base, &"x".repeat(32)).unwrap();
    client.reports.enable(true);
    let runner = RunnerId::new();
    let reg = RegistrationId::new();
    for epoch in [1, 3] {
        let (a, b) = tokio::join!(
            client.runner_control(runner, reg, CommandId::new(), epoch),
            client.runner_control(runner, reg, CommandId::new(), epoch + 1)
        );
        for (result, expected) in [(a, epoch), (b, epoch + 1)] {
            assert!(
                matches!(result,Err(ClientError::Http {current_revision:Some(Revision(r)),..}) if r==expected)
            );
        }
    }
    assert_eq!(opened.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test]
async fn cancelled_control_read_cannot_consume_or_replay_a_late_receipt() {
    use axum::{
        extract::ws::{Message, WebSocketUpgrade},
        routing::get,
        Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let runner = RunnerId::new();
    let command = CommandId::new();
    let registration = RegistrationId::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let connections = calls.clone();
    let seen = Arc::new(tokio::sync::Notify::new());
    let received = seen.clone();
    let app = Router::new().route(
        "/v1/runners/{runner}/reports",
        get(move |ws: WebSocketUpgrade| {
            let index = connections.fetch_add(1, Ordering::SeqCst);
            let received = received.clone();
            async move {
                ws.on_upgrade(move |mut socket| async move {
                    let Some(Ok(Message::Text(raw))) = socket.recv().await else {
                        panic!("missing control probe")
                    };
                    let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
                    assert_eq!(
                        value,
                        serde_json::json!([command,"control",{"epoch":index+1}])
                    );
                    if index == 0 {
                        received.notify_one();
                        let _ = socket.recv().await;
                        return;
                    }
                    let error = ApiError {
                        code: ErrorCode::WorkConflict,
                        message: "owner changed".into(),
                        request_id: RequestId::new(),
                        current_revision: Some(Revision(8)),
                    };
                    socket
                        .send(Message::Text(
                            serde_json::to_string(&(409, error)).unwrap().into(),
                        ))
                        .await
                        .unwrap();
                })
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = FactoryClient::new(&base, &"x".repeat(32)).unwrap();
    client.reports.enable(true);
    tokio::select! {
        _=seen.notified()=>{},
        result=client.runner_control(runner,registration,command,1)=>panic!("{result:?}"),
    }
    let result = client
        .runner_control(runner, registration, command, 2)
        .await;
    assert!(matches!(
        result,
        Err(ClientError::Http {
            status: StatusCode::CONFLICT,
            code: Some(ErrorCode::WorkConflict),
            current_revision: Some(Revision(8)),
            ..
        })
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test]
async fn negotiated_archive_reports_reuse_transport_and_fence_replacement_receipts() {
    use axum::{
        extract::ws::{Message, WebSocketUpgrade},
        routing::get,
        Router,
    };
    use std::{
        io::Read,
        sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        },
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let runner = RunnerId::new();
    let command = CommandId::new();
    let first = RegistrationId::new();
    let second = RegistrationId::new();
    let count = Arc::new(AtomicUsize::new(0));
    let connections = count.clone();
    let app = Router::new().route(
        "/v1/runners/{runner}/reports",
        get(move |headers: header::HeaderMap, ws: WebSocketUpgrade| {
            let index = connections.fetch_add(1, Ordering::SeqCst);
            async move {
                assert_eq!(
                    headers[RUNNER_HEADER],
                    if index == 0 { first } else { second }.to_string()
                );
                assert_eq!(
                    headers[header::AUTHORIZATION],
                    format!("Bearer {}", "x".repeat(32))
                );
                ws.on_upgrade(move |mut socket| async move {
                    while let Some(Ok(frame)) = socket.recv().await {
                        let mut raw = String::new();
                        match frame {
                            Message::Text(s) => raw.push_str(&s),
                            Message::Binary(b) => {
                                flate2::read::GzDecoder::new(b.as_ref())
                                    .read_to_string(&mut raw)
                                    .unwrap();
                            }
                            _ => break,
                        }
                        let (id, kind, report): (CommandId, String, ReportArchive) =
                            serde_json::from_str(&raw).unwrap();
                        assert_eq!(
                            (id, kind.as_str(), report.ownership_epoch),
                            (command, "archive", 42)
                        );
                        let ack = ArchiveStatus {
                            revision: report.batch.revision,
                            session_id: report.batch.session_id,
                            captured_unix_ms: report.batch.captured_unix_ms,
                            final_scan_complete: false,
                        };
                        socket
                            .send(Message::Text(
                                serde_json::to_string(&(200, ack)).unwrap().into(),
                            ))
                            .await
                            .unwrap();
                    }
                })
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = FactoryClient::new(&base, &"x".repeat(32)).unwrap();
    client.reports.enable(true);
    for (revision, registration) in [(1, first), (2, first), (3, second)] {
        let report = ReportArchive {
            ownership_epoch: 42,
            batch: ArchiveBatch {
                session_id: "session".into(),
                revision,
                captured_unix_ms: 100,
                final_scan_complete: false,
                messages: vec![
                    serde_json::json!({"text":"λ".repeat(if revision==2 {9012}else{4})}),
                ],
            },
        };
        let ack = client
            .report_archive(runner, registration, command, &report)
            .await
            .unwrap();
        assert_eq!(ack.revision, revision);
    }
    assert_eq!(count.load(Ordering::SeqCst), 2);
    server.abort();
}

#[test]
fn stateless_report_compression_preserves_json_and_legacy_servers() {
    let base = "http://127.0.0.1:7432";
    let client = FactoryClient::new(base, &"t".repeat(32)).unwrap();
    let build = |value: &str| {
        client
            .session_report(client.http.put(base), &value)
            .unwrap()
            .build()
            .unwrap()
    };
    let text = "λ\n\0Tool output and native messages".repeat(800);
    let legacy = build(&text);
    assert!(!legacy.headers().contains_key(header::CONTENT_ENCODING));
    client
        .gzip_reports
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(!build("short")
        .headers()
        .contains_key(header::CONTENT_ENCODING));
    let compressed = build(&text);
    assert_eq!(compressed.headers()[header::CONTENT_ENCODING], "gzip");
    let bytes = compressed.body().unwrap().as_bytes().unwrap();
    let mut decoded = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(bytes), &mut decoded).unwrap();
    assert_eq!(decoded, legacy.body().unwrap().as_bytes().unwrap());
    assert!(bytes.len() * 5 < decoded.len());
}
