use super::*;

use crate::runner_registry_tests::fixture;

#[tokio::test]
async fn stateless_slow_registration_does_not_block_heartbeat_writers_or_authenticated_reads() {
    let (registry, input, registration) = fixture();
    let registry = Arc::new(RwLock::new(registry));
    let pending_registry = registry.clone();
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, blocked) = tokio::sync::oneshot::channel();
    let runner = input.id;
    let pending = tokio::spawn(async move {
        prepare_registration(&pending_registry, &input, None, async {
            started.send(()).unwrap();
            blocked.await.unwrap();
            Ok("prepared")
        })
        .await
    });
    ready.await.unwrap();
    // Both paths use the real shared Registry. A read lock across preparation
    // would block heartbeats; a write lock would block authentication as well.
    let mut heartbeat =
        tokio::time::timeout(std::time::Duration::from_millis(100), registry.write())
            .await
            .expect("A stalled registration must not block heartbeats");
    heartbeat.entries.get_mut(&runner).unwrap().seen = Instant::now();
    drop(heartbeat);
    let mut headers = HeaderMap::new();
    headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
    let authenticated = tokio::time::timeout(
        std::time::Duration::from_millis(100),
        current_runner_registration(&registry, runner, &headers),
    )
    .await
    .unwrap()
    .unwrap_or_else(|_| panic!("Current registration must remain authenticated"));
    drop(authenticated);
    release.send(()).unwrap();
    let (id, value) = pending
        .await
        .unwrap()
        .unwrap_or_else(|_| panic!("Preparation failed"));
    assert_eq!(id, registration);
    assert_eq!(value, "prepared");
}

#[tokio::test]
async fn stateless_registration_conflicts_precede_database_work_and_departed_instances_can_be_replaced(
) {
    let (registry, mut input, registration) = fixture();
    input.instance_id = InstanceId::new();
    let registry = RwLock::new(registry);
    let rejected = prepare_registration::<()>(&registry, &input, None, async {
        panic!("Conflicting instances must not reach database work");
    })
    .await;
    assert_eq!(rejected.unwrap_err().status(), StatusCode::CONFLICT);
    registry
        .write()
        .await
        .entries
        .get_mut(&input.id)
        .unwrap()
        .departed = true;
    let (new_id, ()) = prepare_registration(&registry, &input, None, async { Ok(()) })
        .await
        .unwrap_or_else(|_| panic!("Departed instance may be replaced"));
    assert_ne!(new_id, registration);
}

#[tokio::test]
async fn stateless_restart_only_replaces_the_matching_disconnected_registration() {
    let (mut registry, mut input, old) = fixture();
    input.instance_id = InstanceId::new();
    registry
        .entries
        .get_mut(&input.id)
        .unwrap()
        .presence
        .simulate_connection(true);
    let registry = RwLock::new(registry);
    let attempt = |prior| prepare_registration(&registry, &input, prior, async { Ok(()) });
    assert_eq!(
        attempt(Some(old)).await.unwrap_err().status(),
        StatusCode::CONFLICT
    );
    registry
        .write()
        .await
        .entries
        .get_mut(&input.id)
        .unwrap()
        .presence
        .simulate_connection(false);
    for prior in [None, Some(RegistrationId::new())] {
        assert_eq!(
            attempt(prior).await.unwrap_err().status(),
            StatusCode::CONFLICT
        );
    }
    assert_ne!(attempt(Some(old)).await.unwrap().0, old);
}

#[tokio::test]
async fn stateless_failed_preparation_keeps_current_registration_and_releases_writer() {
    let (registry, input, registration) = fixture();
    let registry = RwLock::new(registry);
    let result = prepare_registration::<()>(&registry, &input, None, async {
        assert!(registry.try_write().is_ok());
        Err(db_error(StoreError::Internal, RequestId::new()))
    })
    .await;
    assert_eq!(
        result.unwrap_err().status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        registry.try_read().unwrap().entries[&input.id].registration,
        registration
    );
}

#[test]
fn stateless_background_catalog_work_cannot_refresh_a_lease_or_outlive_registration() {
    let (mut registry, input, registration) = fixture();
    registry.entries.get_mut(&input.id).unwrap().seen = Instant::now() - UNREACHABLE_AFTER;
    assert!(catalog_registration_current(
        &registry,
        input.id,
        registration
    ));
    assert_eq!(
        registry.entries[&input.id].connection(),
        ConnectionState::Unreachable
    );
    assert!(!catalog_registration_current(
        &registry,
        input.id,
        RegistrationId::new()
    ));
    registry.entries.get_mut(&input.id).unwrap().departed = true;
    assert!(!catalog_registration_current(
        &registry,
        input.id,
        registration
    ));
}
