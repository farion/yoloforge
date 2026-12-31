use super::*;
use axum::{extract::Query, routing::get, Json, Router};
use serde_json::json;
use std::collections::BTreeMap;
#[tokio::test]
async fn statistics_source_adapter_checks_identity_clock_and_exclusive_cursor_without_a_database() {
    let router = Router::new().route(
        "/factory-statistics",
        get(|Query(query): Query<BTreeMap<String, String>>| async move {
            let after = query["after"].parse::<u64>().unwrap();
            if after == 299 {
                return Json(json!({"after":after,"more":true,"events":[]}));
            }
            let session = if after == 199 {
                "ses_foreign"
            } else {
                "ses_test"
            };
            let created = if after == 99 { -1 } else { 10 };
            Json(json!({"after":after+1,"more":false,"events":[{
                "type":"session.execution.started","created":created,"durable":{"seq":after+1},
                "data":{"sessionID":session}
            }]}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = OpenCodeClient::from_credentials(endpoint, "statistics-test".into()).unwrap();
    let page = client.statistics_page("ses_test", 0).await.unwrap();
    assert_eq!(page.events.len(), 1);
    assert_eq!(page.after, 1);
    assert!(!page.more);
    assert_eq!(page.active_unix_ms, 0);
    assert!(client.statistics_page("ses_test", 99).await.is_err());
    assert!(client.statistics_page("ses_test", 199).await.is_err());
    assert!(client.statistics_page("ses_test", 299).await.is_err());
    assert!(client.statistics_page("ses_../../bad", 0).await.is_err());
    server.abort();
}
#[tokio::test]
async fn statistics_missing_extension_is_an_upgrade_error_without_an_old_protocol_read() {
    let old_reads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let reads = old_reads.clone();
    let router = Router::new().route(
        "/api/experimental/session/{session}/log",
        get(move || {
            reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { json!({"events":[]}).to_string() }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = OpenCodeClient::from_credentials(endpoint, "statistics-test".into()).unwrap();
    let error = client
        .statistics_page("ses_test", 0)
        .await
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains("aktualisieren") && error.contains(crate::distribution::VERSION),
        "{error}"
    );
    assert_eq!(old_reads.load(std::sync::atomic::Ordering::SeqCst), 0);
    server.abort();
}
#[test]
fn statistics_open_activity_requires_current_process_ownership_not_just_a_readable_old_log() {
    let idle = NativeStatisticsPage::new(vec![], 5, false, 1000, false);
    assert_eq!((idle.observed_unix_ms, idle.active_unix_ms), (1000, 0));
    let running = NativeStatisticsPage::new(vec![], 5, false, 1000, true);
    assert_eq!(
        (running.observed_unix_ms, running.active_unix_ms),
        (1000, 1000)
    );
    let backlog = NativeStatisticsPage::new(vec![], 5, true, 1000, true);
    assert_eq!((backlog.observed_unix_ms, backlog.active_unix_ms), (0, 0));
}
