use super::*;
use crate::client::snapshot_upload::tests::{client, server};

#[test]
fn every_sse_http_client_error_keeps_its_status_instead_of_becoming_a_transport_failure() {
    for status in 400..500 {
        let failure = serde_json::json!({"status":status,"error":ApiError {
            code: ErrorCode::InvalidRequest, message: "Request rejected".into(),
            request_id: RequestId::new(), current_revision: None,
        }});
        let frame = format!("event: error\ndata: {failure}");
        let error = queue_frame::<Vec<u8>>(frame.as_bytes(), "/queue").unwrap_err();
        assert!(
            matches!(error, ClientError::Http { status: actual, .. } if actual.as_u16() == status)
        );
        assert!(!error.to_string().contains("nicht erreichbar"));
    }
}

#[tokio::test]
async fn worktree_batches_never_retry_as_individual_requests() {
    let candidates = vec![
        crate::worktree_cleanup::Candidate {
            project: ProjectId::new(),
            stream: StreamId::new(),
            epoch: 1,
        },
        crate::worktree_cleanup::Candidate {
            project: ProjectId::new(),
            stream: StreamId::new(),
            epoch: 2,
        },
    ];
    for rejected in [false, true] {
        let responses = if rejected {
            vec![(
                "422 Unprocessable Entity\r\nContent-Type: application/json",
                "{}",
                Duration::ZERO,
            )]
        } else {
            vec![(
                "200 OK\r\nContent-Type: application/json",
                "[true,false]",
                Duration::ZERO,
            )]
        };
        let (base, worker) = server(responses).await;
        let factory = client(base);
        let result = factory
            .worktree_cleanups_allowed(RunnerId::new(), RegistrationId::new(), &candidates)
            .await;
        if rejected {
            assert!(matches!(
                result,
                Err(ClientError::Http {
                    status: StatusCode::UNPROCESSABLE_ENTITY,
                    ..
                })
            ));
        } else {
            assert_eq!(result.unwrap(), vec![true, false]);
        }
        let requests = worker.await.unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains("\"epoch\":1") && requests[0].contains("\"epoch\":2"));
    }
}

#[tokio::test]
async fn catalogue_state_negotiates_sse_and_rejects_retired_revision_only_responses() {
    let (base,worker)=server(vec![
        ("200 OK\r\nContent-Type: text/event-stream",
         "event: queue\ndata: {\"revision\":\"00000000-0000-0000-0000-000000000001\",\"claude_enabled\":true}\n\n",Duration::ZERO),
        ("200 OK\r\nContent-Type: application/json",
         "\"00000000-0000-0000-0000-000000000002\"",Duration::ZERO),
    ]).await;
    let factory = FactoryClient::new(&base, &"t".repeat(32)).unwrap();
    let (runner, registration) = (RunnerId::new(), RegistrationId::new());
    let first = factory
        .model_catalog_state(runner, registration, None)
        .await
        .unwrap();
    assert!(first.claude_enabled);
    assert!(matches!(
        factory
            .model_catalog_state(runner, registration, Some(first.revision))
            .await,
        Err(ClientError::InvalidResponse)
    ));
    let requests = worker.await.unwrap();
    assert!(requests.iter().all(|request| request
        .to_ascii_lowercase()
        .contains("accept: text/event-stream")));
    assert!(requests.iter().all(|request| !request.contains("state=")));
    assert!(requests.iter().all(|request| request
        .to_ascii_lowercase()
        .contains(&format!("{VERSION_HEADER}: {PROTOCOL_VERSION}"))));
    assert!(requests[1].contains(&format!("after={}", first.revision)));
}

#[tokio::test]
async fn interrupts_negotiate_sse_and_preserve_json_and_http_failures() {
    let id = "00000000-0000-0000-0000-000000000001"
        .parse::<CommandId>()
        .unwrap();
    let body = "event: queue\ndata: [\"00000000-0000-0000-0000-000000000001\"]\n\n";
    let error="event: error\ndata: {\"status\":409,\"error\":{\"code\":\"registration_expired\",\"message\":\"Register again\",\"request_id\":\"00000000-0000-0000-0000-000000000002\",\"current_revision\":null}}\n\n";
    let (base, worker) = server(vec![
        (
            "200 OK\r\nContent-Type: text/event-stream",
            body,
            Duration::ZERO,
        ),
        (
            "200 OK\r\nContent-Type: application/json",
            "[]",
            Duration::ZERO,
        ),
        (
            "200 OK\r\nContent-Type: text/event-stream",
            error,
            Duration::ZERO,
        ),
        (
            "404 Not Found\r\nContent-Type: application/json",
            "{}",
            Duration::ZERO,
        ),
    ])
    .await;
    let factory = client(base);
    let (runner, registration) = (RunnerId::new(), RegistrationId::new());
    assert_eq!(
        factory
            .pending_session_interrupts(runner, registration)
            .await
            .unwrap(),
        vec![id]
    );
    assert!(matches!(
        factory
            .pending_session_interrupts(runner, registration)
            .await,
        Err(ClientError::InvalidResponse)
    ));
    assert!(matches!(
        factory
            .pending_session_interrupts(runner, registration)
            .await,
        Err(ClientError::Http {
            code: Some(ErrorCode::RegistrationExpired),
            ..
        })
    ));
    assert!(matches!(
        factory
            .pending_session_interrupts(runner, registration)
            .await,
        Err(ClientError::Http {
            status: StatusCode::NOT_FOUND,
            ..
        })
    ));
    let requests = worker.await.unwrap();
    assert!(requests.iter().all(|request| request
        .to_ascii_lowercase()
        .contains("accept: text/event-stream")));
    assert!(requests
        .iter()
        .all(|request| request.contains(&format!("/v1/runners/{runner}/session-interrupts"))));
}

#[tokio::test]
async fn command_stream_preserves_scoped_inputs_on_the_existing_receive() {
    let (base, worker) = server(vec![(
        "200 OK\r\nContent-Type: text/event-stream\r\nx-factory-command-scope: 1",
        "event: queue\ndata: [[],19,[\"9e7bc9d9-4c64-4ea6-9df5-c68d80c50b1d\"]]\n\n",
        Duration::ZERO,
    )])
    .await;
    let (_, revision, ids) = client(base)
        .pending_scoped(RunnerId::new(), RegistrationId::new(), 20, &[], Some(18))
        .await
        .unwrap();
    assert_eq!(revision, Some(19));
    assert_eq!(
        ids.unwrap()[0].to_string(),
        "9e7bc9d9-4c64-4ea6-9df5-c68d80c50b1d"
    );
    let requests = worker.await.unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0]
        .to_ascii_lowercase()
        .contains("x-factory-command-scope: 1"));
}

#[tokio::test]
async fn command_stream_preserves_revision_fencing_without_legacy_reconciliation() {
    let (base,worker)=server(vec![
        ("200 OK\r\nContent-Type: text/event-stream\r\nx-factory-command-wakeup: 1\r\nx-factory-command-revision: 16",
            "event: queue\ndata: [[],17]\n\n",Duration::ZERO),
        ("200 OK\r\nContent-Type: application/json\r\nx-factory-command-wakeup: 1\r\nx-factory-command-revision: 18",
            "[]",Duration::ZERO),
    ]).await;
    let client = client(base);
    let (runner, registration) = (RunnerId::new(), RegistrationId::new());
    let revision = client.command_changes(runner, registration);
    let (commands, after) = client
        .pending_channel_after(runner, registration, 20, &[], Some(16))
        .await
        .unwrap();
    assert!(commands.is_empty());
    assert_eq!(after, Some(17));
    assert_eq!(*revision.borrow(), Some(17));
    let (commands, after) = client
        .pending_channel_after(runner, registration, 0, &[], after)
        .await
        .unwrap();
    assert!(commands.is_empty());
    assert_eq!(after, Some(18));
    assert_eq!(
        *revision.borrow(),
        Some(17),
        "Immediate JSON reads do not invalidate stream revisions"
    );
    let requests = worker.await.unwrap();
    assert!(requests[0].contains("after_revision=16"));
    assert!(requests[1].contains("after_revision=17"));
    assert!(requests[0]
        .to_ascii_lowercase()
        .contains("accept: text/event-stream"));
    assert!(!requests[1]
        .to_ascii_lowercase()
        .contains("accept: text/event-stream"));
}

#[tokio::test]
async fn queues_require_sse_for_waiting_and_keep_immediate_json_reads() {
    let (base, worker) = server(vec![
        (
            "200 OK\r\nContent-Type: text/event-stream\r\nx-factory-queue-wakeup: 1",
            ": keep-alive\n\nevent: queue\ndata: [7]\n\n",
            Duration::from_millis(180),
        ),
        (
            "200 OK\r\nContent-Type: application/json",
            "[8]",
            Duration::ZERO,
        ),
    ])
    .await;
    let client = client(base).waiting_for_work(20);
    let registration = RegistrationId::new();
    let streamed: Vec<u8> = client.queue("/queue".into(), registration).await.unwrap();
    assert_eq!(streamed, vec![7]);
    let immediate: Vec<u8> = client
        .waiting_for_work(0)
        .queue("/queue".into(), registration)
        .await
        .unwrap();
    assert_eq!(immediate, vec![8]);
    let requests = worker.await.unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0]
        .to_ascii_lowercase()
        .contains("accept: text/event-stream"));
    assert!(requests[0].contains("wait_seconds=20"));
    assert!(requests[1].contains("wait_seconds=0"));
    assert!(requests
        .iter()
        .all(|request| request.contains(&registration.to_string())));
}

#[tokio::test]
async fn retired_json_queue_transport_is_rejected_without_retry() {
    let (base, worker) = server(vec![(
        "200 OK\r\nContent-Type: application/json",
        "[]",
        Duration::ZERO,
    )])
    .await;
    let factory = client(base).waiting_for_work(20);
    let result: Result<Vec<u8>, _> = factory.queue("/queue".into(), RegistrationId::new()).await;
    assert!(matches!(result, Err(ClientError::InvalidResponse)));
    assert_eq!(worker.await.unwrap().len(), 1);
}

#[tokio::test]
async fn retired_runner_error_text_does_not_replace_the_typed_error_code() {
    let error = serde_json::json!({"code":"not_found","message":"Runner must register",
        "request_id":RequestId::new(),"current_revision":null})
    .to_string();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut header = Vec::new();
        while !header.ends_with(b"\r\n\r\n") {
            header.push(stream.read_u8().await.unwrap());
        }
        let reply=format!("HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{error}",error.len());
        stream.write_all(reply.as_bytes()).await.unwrap();
    });
    let result = client(base)
        .pending_session_interrupts(RunnerId::new(), RegistrationId::new())
        .await;
    assert!(matches!(
        result,
        Err(ClientError::Http {
            code: Some(ErrorCode::NotFound),
            ..
        })
    ));
    task.await.unwrap();
}

#[tokio::test]
async fn retired_missing_prompt_routes_are_errors_not_empty_queues() {
    let (base, worker) = server(vec![
        (
            "404 Not Found\r\nContent-Type: application/json",
            "{}",
            Duration::ZERO,
        ),
        (
            "404 Not Found\r\nContent-Type: application/json",
            "{}",
            Duration::ZERO,
        ),
    ])
    .await;
    let factory = client(base);
    let (runner, registration, id) = (RunnerId::new(), RegistrationId::new(), CommandId::new());
    let poll = SessionPromptQueuePoll {
        ownership_epoch: 1,
        after: 0,
        seal: false,
    };
    assert!(matches!(
        factory
            .poll_session_prompt_queue(runner, registration, id, &poll)
            .await,
        Err(ClientError::Http {
            status: StatusCode::NOT_FOUND,
            ..
        })
    ));
    assert!(matches!(
        factory
            .settle_waiting_turn(runner, registration, id, &poll)
            .await,
        Err(ClientError::Http {
            status: StatusCode::NOT_FOUND,
            ..
        })
    ));
    assert_eq!(worker.await.unwrap().len(), 2);
}

#[tokio::test]
async fn retired_missing_tag_routes_are_errors_before_any_git_operation() {
    let (base, worker) = server(vec![
        (
            "404 Not Found\r\nContent-Type: application/json",
            "{}",
            Duration::ZERO,
        ),
        (
            "404 Not Found\r\nContent-Type: application/json",
            "{}",
            Duration::ZERO,
        ),
    ])
    .await;
    let factory = client(base);
    let project = ProjectId::new();
    let git: factory_platform::git_tags::Git =
        |_, _| panic!("An HTTP rejection must precede Git access");
    let path = std::path::Path::new("not-used");
    assert!(factory
        .sync_git_tags(project, None, path, git)
        .await
        .is_err());
    let tags = [("refs/tags/example".into(), "a".repeat(40))].into();
    assert!(factory
        .return_git_tags(
            project,
            RunnerId::new(),
            RegistrationId::new(),
            path,
            tags,
            git
        )
        .await
        .is_err());
    assert_eq!(worker.await.unwrap().len(), 2);
}

#[test]
fn queue_events_share_the_existing_sse_framing_and_ignore_keepalives() {
    let mut buffer = b": keep-alive\r\n\r\nevent: queue\r\ndata: [1,2]\r\n\r\n".to_vec();
    let first = frame(&mut buffer).unwrap();
    assert_eq!(queue_frame::<Vec<u8>>(&first, "/queue").unwrap(), None);
    let second = frame(&mut buffer).unwrap();
    assert_eq!(
        queue_frame::<Vec<u8>>(&second, "/queue").unwrap(),
        Some(vec![1, 2])
    );
    assert!(buffer.is_empty());
}

#[test]
fn queue_stream_errors_keep_their_http_code_and_revision() {
    let failure = serde_json::json!({"status":409,"error":ApiError {
        code:ErrorCode::RegistrationExpired,message:"Runner must register".into(),
        request_id:RequestId::new(),current_revision:Some(Revision(17)),
    }});
    let frame = format!("event: error\ndata: {failure}");
    match queue_frame::<Vec<u8>>(frame.as_bytes(), "/queue").unwrap_err() {
        ClientError::Http {
            status,
            code,
            current_revision,
            detail,
        } => {
            assert_eq!(status.as_u16(), 409);
            assert_eq!(code, Some(ErrorCode::RegistrationExpired));
            assert_eq!(current_revision, Some(Revision(17)));
            assert!(detail.unwrap().starts_with("/queue: "));
        }
        other => panic!("Lost stream error: {other:?}"),
    }
}

#[test]
fn queue_streams_accept_large_existing_command_responses() {
    let value = "x".repeat(2 * 1024 * 1024 + 1);
    let data = serde_json::to_string(&vec![value.clone()]).unwrap();
    let event = format!("event: queue\ndata: {data}");
    assert_eq!(
        queue_frame::<Vec<String>>(event.as_bytes(), "/queue").unwrap(),
        Some(vec![value])
    );
}
