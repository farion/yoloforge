use super::*;
use factory_core::DeviceRole;

fn device()->Device {
    Device {id:DeviceId::new(),name:"Runner".into(),role:DeviceRole::Runner,
        runner_id:Some(crate::RunnerId::new()),created_unix_ms:1,revoked:false}
}

#[test]
fn stateless_auth_cache_reuses_only_live_generations_and_rejects_late_refills() {
    let cache=Cache::default();
    assert_eq!(cache.generation(),None);
    cache.connected();
    let generation=cache.generation().unwrap();
    let device=device();
    cache.insert(generation,"hash".into(),device.clone());
    assert_eq!(cache.get(generation,"hash").unwrap().id,device.id);
    cache.invalidate();
    let next=cache.generation().unwrap();
    assert_ne!(generation,next);
    assert!(cache.get(next,"hash").is_none());
    cache.insert(generation,"hash".into(),device);
    assert!(cache.get(next,"hash").is_none(),"Late DB reads cannot repopulate the current generation");
    cache.disconnected();
    assert_eq!(cache.generation(),None,"Loss of invalidation delivery forces authoritative authentication");
    cache.connected();
    assert!(cache.get(cache.generation().unwrap(),"hash").is_none());
}

#[test]
fn stateless_revocation_serializes_against_authentication_and_invalidates_after_commit() {
    let source=include_str!("../../../src/store/devices.rs");
    let revoke=source.split("pub fn revoke_device(").nth(1).unwrap();
    assert!(revoke.find("cache.gate.write()").unwrap()<revoke.find("self.0.get()").unwrap());
    assert!(revoke.find("tx.commit()?").unwrap()<revoke.find("cache.invalidate()").unwrap());
    assert!(source.contains("cache.gate.read()"));
    let principal=include_str!("../../../src/access.rs");
    assert!(principal.contains("store.device_active(id).unwrap_or(false)"));
}
