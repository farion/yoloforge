//! A runner request may authenticate under the registry read lock, but must
//! release it before awaiting unrelated work. Otherwise slow DB requests block
//! every heartbeat writer and invalidate healthy runners' active transfers.

use super::*;

pub(super) fn fixture() -> (Registry, RegisterRunner, RegistrationId) {
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let input = RegisterRunner {
        id: runner,
        instance_id: InstanceId::new(),
        name: "Laptop".into(),
        location: RunnerLocation::Local,
        version: "test".into(),
        opencode: OpenCodeStatus::NotConfigured,
        capabilities: vec![],
    };
    let mut registry = Registry::default();
    registry.entries.insert(
        runner,
        Entry {
            input: input.clone(),
            registration,
            presence: Default::default(),
            seen: Instant::now(),
            departed: false,
            unix_ms: 0,
            registered_unix_ms: 0,
            issues: vec![],
            resources: None,
            claude_usage: None,
            ip: None,
            ping_ms: None,
            sync_activity: Default::default(),
            checkout_verification: Default::default(),
            sync_storage: Default::default(),
        },
    );
    (registry, input, registration)
}

#[tokio::test]
async fn stateless_heartbeat_writer_can_refresh_lease_during_delayed_catalog_work() {
    let (registry, input, registration) = fixture();
    let registry = Arc::new(RwLock::new(registry));
    let runner = input.id;
    let queue = crate::runner_background::Queue::default();
    let (started, waiting) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel();
    let (done, finished) = tokio::sync::oneshot::channel();
    queue.submit(runner, move || {
        started.send(()).unwrap();
        blocked.recv().unwrap();
        done.send(()).unwrap();
        Ok(())
    });
    waiting.await.unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
    let authenticated = current_runner_registration(&registry, runner, &headers)
        .await
        .unwrap();
    assert_eq!(authenticated.entries[&runner].registration, registration);
    drop(authenticated);
    registry
        .try_write()
        .unwrap()
        .entries
        .get_mut(&runner)
        .unwrap()
        .seen = Instant::now();
    release.send(()).unwrap();
    finished.await.unwrap();
}

#[tokio::test]
async fn stateless_registration_rejects_stale_missing_and_departed_runners_without_blocking_heartbeat(
) {
    let (registry, input, registration) = fixture();
    let registry = RwLock::new(registry);
    let mut headers = HeaderMap::new();
    for value in [
        None,
        Some("bad".to_owned()),
        Some(RegistrationId::new().to_string()),
    ] {
        if let Some(value) = value {
            headers.insert(RUNNER_HEADER, value.parse().unwrap());
        }
        let response = current_runner_registration(&registry, input.id, &headers)
            .await
            .err()
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let error: ApiError = serde_json::from_slice(&body).unwrap();
        assert!(matches!(error.code, ErrorCode::RegistrationExpired));
        assert!(registry.try_write().is_ok());
    }
    headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
    assert!(
        current_runner_registration(&registry, RunnerId::new(), &headers)
            .await
            .is_err()
    );
    registry
        .try_write()
        .unwrap()
        .entries
        .get_mut(&input.id)
        .unwrap()
        .departed = true;
    assert!(current_runner_registration(&registry, input.id, &headers)
        .await
        .is_err());
    assert!(registry.try_write().is_ok());
}

#[tokio::test]
async fn stateless_runner_db_call_rejects_stale_access_before_work_and_releases_writer_before_dispatch(
) {
    let (registry, input, registration) = fixture();
    let registry = Arc::new(RwLock::new(registry));
    let mut headers = HeaderMap::new();
    let request = RequestId::new();
    let stale = runner_db_call(
        &registry,
        input.id,
        &headers,
        request,
        || -> Result<(), StoreError> { panic!("unauthorized work") },
    )
    .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
    let heartbeat = registry.clone();
    let response = runner_db_call(&registry, input.id, &headers, request, move || {
        heartbeat
            .try_write()
            .expect("Registry must be free during blocking work")
            .entries
            .get_mut(&input.id)
            .unwrap()
            .seen = Instant::now();
        Err::<(), _>(StoreError::WorkConflict)
    })
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let error: ApiError = serde_json::from_slice(&body).unwrap();
    assert_eq!(error.code, ErrorCode::WorkConflict);
    assert_eq!(error.request_id, request);
}
