use super::*;
use factory_core::DeviceRole;

fn device() -> Device {
    Device {
        id: DeviceId::new(),
        name: "Runner".into(),
        role: DeviceRole::Runner,
        runner_id: Some(crate::RunnerId::new()),
        created_unix_ms: 1,
        revoked: false,
    }
}

#[test]
fn stateless_auth_cache_reuses_only_live_generations_and_rejects_late_refills() {
    let cache = Cache::default();
    assert_eq!(cache.generation(), None);
    cache.connected();
    let generation = cache.generation().unwrap();
    let device = device();
    cache.insert(generation, "hash".into(), device.clone());
    assert_eq!(cache.get(generation, "hash").unwrap().id, device.id);
    cache.invalidate();
    let next = cache.generation().unwrap();
    assert_ne!(generation, next);
    assert!(cache.get(next, "hash").is_none());
    cache.insert(generation, "hash".into(), device);
    assert!(
        cache.get(next, "hash").is_none(),
        "Late DB reads cannot repopulate the current generation"
    );
    cache.disconnected();
    assert_eq!(
        cache.generation(),
        None,
        "Loss of invalidation delivery forces authoritative authentication"
    );
    cache.connected();
    assert!(cache.get(cache.generation().unwrap(), "hash").is_none());
}

#[test]
fn stateless_revocation_serializes_against_authentication_and_invalidates_after_commit() {
    let cache = Cache::default();
    cache.connected();
    let current = cache.generation().unwrap();
    let mut entry = device();
    let id = entry.id;
    let authenticated = cache.gate.read().unwrap();
    cache.insert(current, "credential".into(), entry.clone());
    assert_eq!(cache.active(current, id), Some(true));
    assert!(cache.gate.try_write().is_err());
    drop(authenticated);
    let revoking = cache.gate.try_write().unwrap();
    assert!(cache.gate.try_read().is_err());
    cache.invalidate();
    drop(revoking);
    let next = cache.generation().unwrap();
    assert_eq!(cache.active(next, id), None);
    entry.revoked = true;
    cache.insert(next, "credential".into(), entry);
    assert_eq!(cache.active(next, id), Some(false));
}
