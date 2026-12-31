use super::*;
use futures_util::StreamExt;
#[tokio::test]
async fn stateless_bundle_budget_rejects_before_reading_and_releases_after_drop() {
    let budget = Arc::new(tokio::sync::Semaphore::new(1));
    let (bytes, permit) = collect_bundle(axum::body::Body::from("first"), budget.clone(), 64, None)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"first");
    let unread = futures_util::stream::poll_fn(
        |_| -> std::task::Poll<Option<Result<axum::body::Bytes, std::io::Error>>> {
            panic!("Busy uploads must not read or allocate their body")
        },
    );
    let response = collect_bundle(
        axum::body::Body::from_stream(unread),
        budget.clone(),
        64,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[axum::http::header::RETRY_AFTER], "2");
    drop(permit);
    let (_, permit) = collect_bundle(axum::body::Body::from("retry"), budget.clone(), 64, None)
        .await
        .unwrap();
    drop(permit);
    let response = collect_bundle(axum::body::Body::from("too large"), budget.clone(), 4, None)
        .await
        .unwrap_err();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(budget.available_permits(), 1);
}

#[tokio::test]
async fn stateless_cancelled_bundle_client_cannot_admit_another_running_database_upload() {
    let budget = Arc::new(tokio::sync::Semaphore::new(1));
    let (_, permit) = collect_bundle(axum::body::Body::empty(), budget.clone(), 64, None)
        .await
        .unwrap();
    let (release, wait) = std::sync::mpsc::channel();
    let worker = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        wait.recv().unwrap();
    });
    // Dropping a JoinHandle detaches the worker, just like an HTTP disconnect.
    drop(worker);
    assert_eq!(budget.available_permits(), 0);
    release.send(()).unwrap();
    let _permit = budget.acquire().await.unwrap();
}

#[tokio::test]
async fn stateless_bundle_chunks_preserve_bytes_and_stalled_uploads_release_admission() {
    let budget = Arc::new(tokio::sync::Semaphore::new(1));
    let chunks = [
        Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"\0first")),
        Ok(axum::body::Bytes::from_static(b"second\xff")),
    ];
    let body = axum::body::Body::from_stream(futures_util::stream::iter(chunks));
    let (bytes, permit) = collect_bundle(body, budget.clone(), 13, None)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"\0firstsecond\xff");
    drop(permit);
    let stalled = futures_util::stream::pending::<Result<axum::body::Bytes, std::io::Error>>();
    let response = collect_bundle_with_idle(
        axum::body::Body::from_stream(stalled),
        budget.clone(),
        64,
        std::time::Duration::ZERO,
    )
    .await
    .unwrap_err();
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(budget.available_permits(), 1);
}

#[tokio::test]
async fn stateless_bundle_trickling_and_aborted_uploads_automatically_readmit_retry() {
    let budget = Arc::new(tokio::sync::Semaphore::new(1));
    let trickle = futures_util::stream::unfold((), |()| async {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        Some((
            Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"x")),
            (),
        ))
    });
    let response = collect_bundle_with_limits(
        axum::body::Body::from_stream(trickle),
        budget.clone(),
        64,
        std::time::Duration::from_secs(1),
        std::time::Duration::from_millis(25),
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(budget.available_permits(), 1);
    let (entered, wait) = tokio::sync::oneshot::channel();
    let mut entered = Some(entered);
    let stalled = futures_util::stream::poll_fn(move |_| {
        if let Some(entered) = entered.take() {
            let _ = entered.send(());
        }
        std::task::Poll::Pending::<Option<Result<axum::body::Bytes, std::io::Error>>>
    });
    let worker = tokio::spawn(collect_bundle(
        axum::body::Body::from_stream(stalled),
        budget.clone(),
        64,
        None,
    ));
    wait.await.unwrap();
    assert_eq!(budget.available_permits(), 0);
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    let (_, permit) = collect_bundle(
        axum::body::Body::from("original journal bytes"),
        budget.clone(),
        64,
        None,
    )
    .await
    .unwrap();
    drop(permit);
    let failed = futures_util::stream::iter([Err::<axum::body::Bytes, _>(std::io::Error::new(
        std::io::ErrorKind::ConnectionReset,
        "peer reset fixture",
    ))]);
    let response = collect_bundle(
        axum::body::Body::from_stream(failed),
        budget.clone(),
        64,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(budget.available_permits(), 1);
}

#[tokio::test]
async fn stateless_bundle_collection_releases_oversized_http_frame_owners_per_chunk() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Frame {
        data: Vec<u8>,
        live: Arc<AtomicUsize>,
    }
    impl AsRef<[u8]> for Frame {
        fn as_ref(&self) -> &[u8] {
            &self.data
        }
    }
    impl Drop for Frame {
        fn drop(&mut self) {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let live = Arc::new(AtomicUsize::new(0));
    let observed = live.clone();
    let chunks = futures_util::stream::iter(0..32u8).map(move |value| {
        assert_eq!(
            observed.load(Ordering::SeqCst),
            0,
            "Previous receive allocation is still pinned"
        );
        observed.fetch_add(1, Ordering::SeqCst);
        let bytes = bytes::Bytes::from_owner(Frame {
            data: vec![value; 64 * 1024],
            live: observed.clone(),
        });
        Ok::<_, std::io::Error>(bytes.slice(..1024))
    });
    let (bytes, _permit) = collect_bundle(
        axum::body::Body::from_stream(chunks),
        Arc::new(tokio::sync::Semaphore::new(1)),
        32 * 1024,
        None,
    )
    .await
    .unwrap();
    assert_eq!(live.load(Ordering::SeqCst), 0);
    for (index, chunk) in bytes.chunks_exact(1024).enumerate() {
        assert!(chunk.iter().all(|value| usize::from(*value) == index));
    }
}

#[tokio::test]
async fn stateless_checkpoint_access_checks_registration_before_capability_and_releases_writer() {
    let (registry, input, registration) = crate::runner_registry_tests::fixture();
    let registry = RwLock::new(registry);
    let mut headers = HeaderMap::new();
    for (registered, expected) in [
        (false, ErrorCode::RegistrationExpired),
        (true, ErrorCode::WorkConflict),
    ] {
        if registered {
            headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
        }
        let response = checkpoint_access(&registry, input.id, &headers)
            .await
            .unwrap_err();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let error: ApiError = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error.code, expected);
        assert!(registry.try_write().is_ok());
    }
    registry
        .try_write()
        .unwrap()
        .entries
        .get_mut(&input.id)
        .unwrap()
        .input
        .capabilities
        .push(CHECKPOINT_CAPABILITY.to_owned());
    checkpoint_access(&registry, input.id, &headers)
        .await
        .unwrap();
    assert!(registry.try_write().is_ok());
}
