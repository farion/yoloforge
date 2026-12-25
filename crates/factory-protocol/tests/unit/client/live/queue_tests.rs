use super::*;
use crate::client::snapshot_upload::tests::{server,client};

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
