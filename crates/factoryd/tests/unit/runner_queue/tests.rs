use super::*;
use std::{sync::Arc, time::Duration};

#[tokio::test]
async fn stateless_queue_sse_waits_without_an_empty_response_and_delivers_work() {
    let changed = Arc::new(tokio::sync::Notify::new());
    let waiting = changed.clone();
    let response = stream(async move {
        waiting.notified().await;
        Ok::<_, Response>(vec![7u8])
    });
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    assert_eq!(response.headers()["x-accel-buffering"], "no");
    let body = axum::body::to_bytes(response.into_body(), 1024);
    tokio::pin!(body);
    assert!(tokio::time::timeout(Duration::from_millis(20), &mut body)
        .await
        .is_err());
    changed.notify_one();
    let body = body.await.unwrap();
    let text = std::str::from_utf8(&body).unwrap();
    assert!(text.contains("event: queue"));
    assert!(text.contains("data: [7]"));
}

#[tokio::test]
async fn stateless_queue_sse_preserves_registration_and_authorization_failures() {
    let response = stream(async {
        Err::<Vec<u8>, _>(error(
            StatusCode::UNAUTHORIZED,
            ErrorCode::Unauthorized,
            "Runner credential revoked",
        ))
    });
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let text = std::str::from_utf8(&body).unwrap();
    assert!(text.contains("event: error"));
    assert!(text.contains("\"status\":401"));
    assert!(text.contains("Runner credential revoked"));
}

#[test]
fn stateless_sse_requires_a_wait_and_an_explicit_event_stream() {
    let mut headers = HeaderMap::new();
    assert!(!streaming(&headers, 20));
    headers.insert(
        "accept",
        "application/json, text/event-stream".parse().unwrap(),
    );
    assert!(streaming(&headers, 20));
    assert!(!streaming(&headers, 0));
    headers.insert("accept", "application/json".parse().unwrap());
    assert!(!streaming(&headers, 20));
}

#[test]
fn stateless_revocation_precedes_cache_and_work_refreshes_queue() {
    use crate::work_wakeup::ReadCause::*;
    let cache = std::sync::Mutex::new(None);
    let initial = (vec![7u8], Some(500));
    assert_eq!(
        read_queue(&cache, Initial, true, || Ok(initial.clone())).unwrap(),
        initial
    );
    assert!(matches!(
        read_queue(&cache, Access, false, || panic!("revoked")),
        Err(StoreError::Forbidden(_))
    ));
    assert_eq!(
        read_queue(&cache, Access, true, || panic!("cached")).unwrap(),
        initial
    );
    assert!(matches!(
        read_queue(&cache, Work, true, || Err(StoreError::Internal)),
        Err(StoreError::Internal)
    ));
    let updated = (vec![8], None);
    assert_eq!(
        read_queue(&cache, Work, true, || Ok(updated.clone())).unwrap(),
        updated
    );
    assert_eq!(
        read_queue(&cache, Access, true, || panic!("cached")).unwrap(),
        updated
    );
}

#[tokio::test]
async fn stateless_input_purge_retry_deadline_survives_cached_access_check() {
    use crate::work_wakeup::*;
    let wakes = Wakeups::default();
    let channel = wakes.background("queue:input-purge");
    let auth = wakes.background("auth");
    let cache = std::sync::Mutex::new(None);
    let now = tokio::time::Instant::now();
    let receive = receive_scheduled_with_events(
        &channel,
        Some(&auth),
        now + Duration::from_secs(60),
        |cause| {
            let result = read_queue(&cache, cause, true, || match cause {
                ReadCause::Initial => {
                    auth.notify_waiters();
                    Ok((vec![], Some(now + Duration::from_millis(5))))
                }
                ReadCause::Deadline => Ok((vec![7], None)),
                _ => panic!("access must not read the queue"),
            });
            std::future::ready(result)
        },
        |ids, _| !ids.is_empty(),
    );
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), receive)
            .await
            .unwrap()
            .unwrap(),
        vec![7]
    );
}
