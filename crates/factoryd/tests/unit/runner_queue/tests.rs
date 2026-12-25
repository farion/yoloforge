use super::*;
use std::{sync::Arc,time::Duration};

#[tokio::test]
async fn stateless_queue_sse_waits_without_an_empty_response_and_delivers_work() {
    let changed=Arc::new(tokio::sync::Notify::new());
    let waiting=changed.clone();
    let response=stream(async move {
        waiting.notified().await;
        Ok::<_,Response>(vec![7u8])
    });
    assert_eq!(response.headers()["content-type"],"text/event-stream");
    assert_eq!(response.headers()["x-accel-buffering"],"no");
    let body=axum::body::to_bytes(response.into_body(),1024);
    tokio::pin!(body);
    assert!(tokio::time::timeout(Duration::from_millis(20),&mut body).await.is_err());
    changed.notify_one();
    let body=body.await.unwrap();
    let text=std::str::from_utf8(&body).unwrap();
    assert!(text.contains("event: queue"));
    assert!(text.contains("data: [7]"));
}

#[tokio::test]
async fn stateless_queue_sse_preserves_registration_and_authorization_failures() {
    let response=stream(async {
        Err::<Vec<u8>,_>(error(StatusCode::UNAUTHORIZED,ErrorCode::Unauthorized,"Runner credential revoked"))
    });
    let body=axum::body::to_bytes(response.into_body(),4096).await.unwrap();
    let text=std::str::from_utf8(&body).unwrap();
    assert!(text.contains("event: error"));
    assert!(text.contains("\"status\":401"));
    assert!(text.contains("Runner credential revoked"));
    let source=include_str!("../../../src/runner_queue.rs");
    assert!(source.contains("!identity.active(&store)"));
    assert!(source.contains("work_routes::runner_access(app,runner,headers)"));
    assert!(source.contains("receive_scheduled("),"Stored retry deadlines remain authoritative");
}

#[test]
fn stateless_interrupt_stream_keeps_the_runner_wakeup_and_revalidates_access() {
    let source=include_str!("../../../src/work_routes.rs");
    let receive=source.split("async fn receive_session_interrupts(").nth(1).unwrap()
        .split("pub(super) async fn poll_session_interrupt(").next().unwrap();
    assert!(receive.contains("app.store.session_interrupt_wakeup(runner)"));
    assert!(receive.contains("receive_with_events(&channel,streaming.then(||app.store.events_changed())"));
    assert!(receive.contains("if streaming {3600} else {20}"));
    assert!(receive.contains("runner_access(&app,runner,&headers)"));
    assert!(receive.contains("!identity.active(&store)"));
    assert!(receive.contains("|ids,_|!ids.is_empty()"));
}
