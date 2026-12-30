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
    assert!(source.contains("receive_scheduled_with_events("),"Stored retry deadlines remain authoritative");
}

#[test]
fn stateless_interrupt_stream_keeps_the_runner_wakeup_and_revalidates_access() {
    let source=include_str!("../../../src/work_routes.rs");
    let receive=source.split("async fn receive_session_interrupts(").nth(1).unwrap()
        .split("pub(super) async fn poll_session_interrupt(").next().unwrap();
    assert!(receive.contains("app.store.session_interrupt_wakeup(runner)"));
    assert!(receive.contains("background(\"auth\")"));
    assert!(receive.contains("receive_with_events(&channel,streaming.then_some(access.as_ref())"));
    assert!(!receive.contains("events_changed()"));
    assert!(receive.contains("if streaming {3600} else {20}"));
    assert!(receive.contains("runner_access(&app,runner,&headers)"));
    assert!(receive.contains("!identity.active(&store)"));
    assert!(receive.contains("|ids,_|!ids.is_empty()"));
    let access=receive.find("!identity.active(&store)").unwrap();
    let cache=receive.find("cached.read(revision,||store.pending_session_interrupts(runner))").unwrap();
    assert!(access<cache,"Unrelated events revalidate access without re-reading the unchanged interrupt inbox");
    assert!(receive.contains("store.session_interrupt_revision(runner)"));
    assert!(!receive.contains("store.command_work_revision(runner)"));
}

#[test]
fn stateless_input_purges_wait_on_committed_events_and_only_retry_durable_eligible_jobs() {
    let route=include_str!("../../../src/input_purge_routes.rs");
    let pending=route.split("pub(super) async fn pending(").nth(1).unwrap()
        .split("pub(super) async fn report(").next().unwrap();
    assert!(pending.contains("runner_queue::receive("));
    assert!(pending.contains("store.input_purge_deadline(runner,before)"));
    let store=include_str!("../../../src/store/input_purges.rs");
    let deadline=store.split("fn input_purge_deadline(").nth(1).unwrap().split("pub").next().unwrap();
    assert!(deadline.contains("complete=0 AND retryable"));
    assert!(deadline.contains("15000 ELSE 300000"));
    let schema=include_str!("../../../postgres/182_input_purge_notifications.sql");
    assert!(schema.contains("ON input_purge_jobs"));
    assert!(schema.contains("factory_maintenance_notify()"));
}

#[test]
fn stateless_claude_catalogue_observations_do_not_extend_the_independent_runner_lease() {
    let models=include_str!("../../../src/store/models.rs");
    let catalogue=models.split("fn claude_catalog_ready(").nth(1).unwrap().split("fn project(").next().unwrap();
    assert!(catalogue.contains("verified_ms > 0"));
    assert!(!catalogue.contains("fresh_after()"));
    let inbox=include_str!("../../../src/store/work.rs");
    let pending=inbox.split("fn pending_with_direct_support(").nth(1).unwrap()
        .split("pub fn acknowledge(").next().unwrap();
    assert!(pending.contains("l.seen_ms >= $4"));
    assert!(pending.contains("k.verified_ms > 0"));
    let state=include_str!("../../../src/model_routes.rs");
    assert!(state.contains("store.claude_catalog_enabled()"));
    assert!(state.contains("changes.changed()"));
    assert!(state.contains("principal.active(&store)"));
}
