use super::*;
use crate::client::snapshot_upload::tests::{server,client};

#[tokio::test]
async fn worktree_batches_use_one_request_and_keep_old_factories_compatible() {
    let candidates=vec![
        crate::worktree_cleanup::Candidate {project:ProjectId::new(),stream:StreamId::new(),epoch:1},
        crate::worktree_cleanup::Candidate {project:ProjectId::new(),stream:StreamId::new(),epoch:2},
    ];
    for legacy in [false,true] {
        let responses=if legacy {vec![
            ("422 Unprocessable Entity\r\nContent-Type: application/json","{}",Duration::ZERO),
            ("200 OK\r\nContent-Type: application/json","true",Duration::ZERO),
            ("200 OK\r\nContent-Type: application/json","false",Duration::ZERO),
        ]} else {vec![("200 OK\r\nContent-Type: application/json","[true,false]",Duration::ZERO)]};
        let (base,worker)=server(responses).await;
        let factory=client(base);
        assert_eq!(factory.worktree_cleanups_allowed(RunnerId::new(),RegistrationId::new(),&candidates)
            .await.unwrap(),vec![true,false]);
        let requests=worker.await.unwrap();
        assert_eq!(requests.len(),if legacy {3} else {1});
        assert!(requests[0].contains("\"epoch\":1") && requests[0].contains("\"epoch\":2"));
    }
}

#[tokio::test]
async fn catalogue_state_negotiates_sse_and_defaults_legacy_servers_to_no_native_probing() {
    let (base,worker)=server(vec![
        ("200 OK\r\nContent-Type: text/event-stream",
         "event: queue\ndata: {\"revision\":\"00000000-0000-0000-0000-000000000001\",\"claude_enabled\":true}\n\n",Duration::ZERO),
        ("200 OK\r\nContent-Type: application/json",
         "\"00000000-0000-0000-0000-000000000002\"",Duration::ZERO),
    ]).await;
    let factory=client(base);
    let (runner,registration)=(RunnerId::new(),RegistrationId::new());
    let first=factory.model_catalog_state(runner,registration,None).await.unwrap();
    assert!(first.claude_enabled);
    let second=factory.model_catalog_state(runner,registration,Some(first.revision)).await.unwrap();
    assert!(!second.claude_enabled);
    let requests=worker.await.unwrap();
    assert!(requests.iter().all(|request|request.to_ascii_lowercase().contains("accept: text/event-stream")));
    assert!(requests.iter().all(|request|request.contains("state=true")));
    assert!(requests[1].contains(&format!("after={}",first.revision)));
}

#[tokio::test]
async fn interrupts_negotiate_sse_and_preserve_legacy_json_and_typed_failures() {
    let id="00000000-0000-0000-0000-000000000001".parse::<CommandId>().unwrap();
    let body="event: queue\ndata: [\"00000000-0000-0000-0000-000000000001\"]\n\n";
    let error="event: error\ndata: {\"status\":409,\"error\":{\"code\":\"registration_expired\",\"message\":\"Register again\",\"request_id\":\"00000000-0000-0000-0000-000000000002\",\"current_revision\":null}}\n\n";
    let (base,worker)=server(vec![
        ("200 OK\r\nContent-Type: text/event-stream",body,Duration::ZERO),
        ("200 OK\r\nContent-Type: application/json","[]",Duration::ZERO),
        ("200 OK\r\nContent-Type: text/event-stream",error,Duration::ZERO),
        ("404 Not Found\r\nContent-Type: application/json","{}",Duration::ZERO),
    ]).await;
    let factory=client(base);
    let (runner,registration)=(RunnerId::new(),RegistrationId::new());
    assert_eq!(factory.pending_session_interrupts(runner,registration).await.unwrap(),vec![id]);
    assert!(factory.pending_session_interrupts(runner,registration).await.unwrap().is_empty());
    assert!(matches!(factory.pending_session_interrupts(runner,registration).await,
        Err(ClientError::Http {code:Some(ErrorCode::RegistrationExpired),..})));
    assert!(factory.pending_session_interrupts(runner,registration).await.unwrap().is_empty());
    let requests=worker.await.unwrap();
    assert!(requests.iter().all(|request|request.to_ascii_lowercase().contains("accept: text/event-stream")));
    assert!(requests.iter().all(|request|request.contains(&format!("/v1/runners/{runner}/session-interrupts"))));
}

#[tokio::test]
async fn command_stream_preserves_revision_fencing_and_json_compatibility() {
    let (base,worker)=server(vec![
        ("200 OK\r\nContent-Type: text/event-stream\r\nx-factory-command-wakeup: 1\r\nx-factory-command-revision: 16",
            "event: queue\ndata: [[],17]\n\n",Duration::ZERO),
        ("200 OK\r\nContent-Type: application/json\r\nx-factory-command-wakeup: 1\r\nx-factory-command-revision: 18",
            "[]",Duration::ZERO),
    ]).await;
    let client=client(base);
    let (runner,registration)=(RunnerId::new(),RegistrationId::new());
    let revision=client.command_changes(runner,registration);
    let (commands,after)=client.pending_channel_after(runner,registration,20,&[],Some(16)).await.unwrap();
    assert!(commands.is_empty());
    assert_eq!(after,Some(17));
    assert_eq!(*revision.borrow(),Some(17));
    let (commands,after)=client.pending_channel_after(runner,registration,20,&[],after).await.unwrap();
    assert!(commands.is_empty());
    assert_eq!(after,Some(18));
    assert_eq!(*revision.borrow(),None,"JSON-only factories retain their older presence reconciliation");
    let requests=worker.await.unwrap();
    assert!(requests[0].contains("after_revision=16"));
    assert!(requests[1].contains("after_revision=17"));
    assert!(requests.iter().all(|request|request.to_ascii_lowercase().contains("accept: text/event-stream")));
}

#[tokio::test]
async fn queues_negotiate_sse_without_breaking_json_factories_or_control_deadlines() {
    let (base,worker)=server(vec![
        ("200 OK\r\nContent-Type: text/event-stream\r\nx-factory-queue-wakeup: 1",
            ": keep-alive\n\nevent: queue\ndata: [7]\n\n",Duration::from_millis(180)),
        ("200 OK\r\nContent-Type: application/json","[8]",Duration::ZERO),
    ]).await;
    let client=client(base).waiting_for_work(20);
    let registration=RegistrationId::new();
    let streamed:Vec<u8>=client.queue("/queue".into(),registration,|v:&Vec<u8>|!v.is_empty()).await.unwrap();
    assert_eq!(streamed,vec![7]);
    let legacy:Vec<u8>=client.queue("/queue".into(),registration,|v:&Vec<u8>|!v.is_empty()).await.unwrap();
    assert_eq!(legacy,vec![8]);
    let requests=worker.await.unwrap();
    assert_eq!(requests.len(),2);
    assert!(requests.iter().all(|request|request.to_ascii_lowercase().contains("accept: text/event-stream")));
    assert!(requests.iter().all(|request|request.contains("wait_seconds=20")));
    assert!(requests.iter().all(|request|request.contains(&registration.to_string())));
}

#[test]
fn queue_events_share_the_existing_sse_framing_and_ignore_keepalives() {
    let mut buffer=b": keep-alive\r\n\r\nevent: queue\r\ndata: [1,2]\r\n\r\n".to_vec();
    let first=frame(&mut buffer).unwrap();
    assert_eq!(queue_frame::<Vec<u8>>(&first,"/queue").unwrap(),None);
    let second=frame(&mut buffer).unwrap();
    assert_eq!(queue_frame::<Vec<u8>>(&second,"/queue").unwrap(),Some(vec![1,2]));
    assert!(buffer.is_empty());
}

#[test]
fn queue_stream_errors_keep_their_http_code_and_revision() {
    let failure=serde_json::json!({"status":409,"error":ApiError {
        code:ErrorCode::RegistrationExpired,message:"Runner must register".into(),
        request_id:RequestId::new(),current_revision:Some(Revision(17)),
    }});
    let frame=format!("event: error\ndata: {failure}");
    match queue_frame::<Vec<u8>>(frame.as_bytes(),"/queue").unwrap_err() {
        ClientError::Http {status,code,current_revision,detail}=>{
            assert_eq!(status.as_u16(),409);
            assert_eq!(code,Some(ErrorCode::RegistrationExpired));
            assert_eq!(current_revision,Some(Revision(17)));
            assert!(detail.unwrap().starts_with("/queue: "));
        },
        other=>panic!("Lost stream error: {other:?}"),
    }
}

#[test]
fn queue_streams_accept_large_existing_command_responses() {
    let value="x".repeat(2*1024*1024+1);
    let data=serde_json::to_string(&vec![value.clone()]).unwrap();
    let event=format!("event: queue\ndata: {data}");
    assert_eq!(queue_frame::<Vec<String>>(event.as_bytes(),"/queue").unwrap(),Some(vec![value]));
}
