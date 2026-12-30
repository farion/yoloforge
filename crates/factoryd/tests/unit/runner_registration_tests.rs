use super::*;

fn fixture() -> (Registry, RegisterRunner, RegistrationId) {
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let input = RegisterRunner {
        id: runner, instance_id: InstanceId::new(), name: "Laptop".into(),
        location: RunnerLocation::Local, version: "test".into(),
        opencode: OpenCodeStatus::NotConfigured, capabilities: vec![],
    };
    let mut registry = Registry::default();
    registry.entries.insert(runner, Entry {
        input: input.clone(), registration, presence: Default::default(),
        seen: Instant::now(), departed: false, unix_ms: 0, registered_unix_ms: 0,
        issues: vec![], resources: None, claude_usage: None, ip: None, ping_ms: None,
        sync_activity: Default::default(), checkout_verification: Default::default(),
        sync_storage: Default::default(),
    });
    (registry, input, registration)
}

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
        }).await
    });
    ready.await.unwrap();
    // Both paths use the real shared Registry. A read lock across preparation
    // would block heartbeats; a write lock would block authentication as well.
    let mut heartbeat = tokio::time::timeout(std::time::Duration::from_millis(100),
        registry.write()).await.expect("A stalled registration must not block heartbeats");
    heartbeat.entries.get_mut(&runner).unwrap().seen = Instant::now();
    drop(heartbeat);
    let mut headers = HeaderMap::new();
    headers.insert(RUNNER_HEADER, registration.to_string().parse().unwrap());
    let authenticated = tokio::time::timeout(std::time::Duration::from_millis(100),
        current_runner_registration(&registry, runner, &headers)).await.unwrap()
        .unwrap_or_else(|_| panic!("Current registration must remain authenticated"));
    drop(authenticated);
    release.send(()).unwrap();
    let (id, value) = pending.await.unwrap().unwrap_or_else(|_| panic!("Preparation failed"));
    assert_eq!(id, registration);
    assert_eq!(value, "prepared");
}

#[tokio::test]
async fn stateless_registration_conflicts_precede_database_work_and_departed_instances_can_be_replaced() {
    let (registry, mut input, registration) = fixture();
    input.instance_id = InstanceId::new();
    let registry = RwLock::new(registry);
    let rejected = prepare_registration::<()>(&registry, &input, None, async {
        panic!("Conflicting instances must not reach database work");
    }).await;
    assert_eq!(rejected.unwrap_err().status(), StatusCode::CONFLICT);
    registry.write().await.entries.get_mut(&input.id).unwrap().departed = true;
    let (new_id, ()) = prepare_registration(&registry, &input, None, async { Ok(()) })
        .await.unwrap_or_else(|_| panic!("Departed instance may be replaced"));
    assert_ne!(new_id, registration);
}

#[tokio::test]
async fn stateless_restart_only_replaces_the_matching_disconnected_registration() {
    let (mut registry,mut input,old)=fixture();
    input.instance_id=InstanceId::new();
    registry.entries.get_mut(&input.id).unwrap().presence.simulate_connection(true);
    let registry=RwLock::new(registry);
    let attempt=|prior|prepare_registration(&registry,&input,prior,async {Ok(())});
    assert_eq!(attempt(Some(old)).await.unwrap_err().status(),StatusCode::CONFLICT);
    registry.write().await.entries.get_mut(&input.id).unwrap().presence.simulate_connection(false);
    for prior in [None,Some(RegistrationId::new())] {
        assert_eq!(attempt(prior).await.unwrap_err().status(),StatusCode::CONFLICT);
    }
    assert_ne!(attempt(Some(old)).await.unwrap().0,old);
}

#[test]
fn stateless_identity_mutations_release_the_registry_before_any_async_persistence() {
    let registration = include_str!("../../src/runner_registration.rs");
    let desktop = include_str!("../../src/desktop.rs");
    for (source, function) in [
        (registration, "pub(super) async fn register("),
        (desktop, "pub(super) async fn rename_runner("),
        (desktop, "pub(super) async fn remove_runner("),
    ] {
        let body = source.split_once(function).unwrap().1.split("\n}").next().unwrap();
        assert!(body.contains("app.runner_mutations.lock().await"),
            "{function}: identity mutations must still serialize with removal and rename");
        let after_lock = body.split_once("let mut registry = app.registry.write().await;").unwrap().1;
        if let Some((before_await, _)) = after_lock.split_once(".await") {
            assert!(before_await.contains("drop(registry);"),
                "{function}: asynchronous persistence must not hold the shared Registry");
        }
    }
    let route = registration.split_once("pub(super) async fn register(").unwrap().1
        .split("\n}").next().unwrap();
    assert!(route.find("store.set_runner_presence").unwrap() < route.find("store.observe_runner_hardware").unwrap(),
        "Readiness must observe this registration's committed presence");
}
