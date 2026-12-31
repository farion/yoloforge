//! Bounded positive credential cache. Committed events invalidate generations;
//! a failed notification connection disables reuse until LISTEN is restored.
use crate::{Device, DeviceId};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    RwLock,
};

pub(crate) struct Cache {
    entries: moka::sync::Cache<(u64, String), Device>,
    generation: AtomicU64,
    online: AtomicBool,
    pub(crate) gate: RwLock<()>,
}

impl Default for Cache {
    fn default() -> Self {
        Self {
            entries: moka::sync::Cache::new(1024),
            generation: AtomicU64::new(0),
            online: AtomicBool::new(false),
            gate: RwLock::new(()),
        }
    }
}

impl Cache {
    pub(crate) fn generation(&self) -> Option<u64> {
        self.online
            .load(Ordering::Acquire)
            .then(|| self.generation.load(Ordering::Acquire))
    }
    pub(crate) fn get(&self, revision: u64, hash: &str) -> Option<Device> {
        self.entries.get(&(revision, hash.to_owned()))
    }
    pub(crate) fn insert(&self, revision: u64, hash: String, device: Device) {
        self.entries.insert((revision, hash), device);
    }
    pub(crate) fn active(&self, revision: u64, id: DeviceId) -> Option<bool> {
        self.entries.iter().find_map(|(key, device)| {
            (key.0 == revision && device.id == id).then_some(!device.revoked)
        })
    }
    pub(crate) fn invalidate(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.entries.invalidate_all();
    }
    pub(crate) fn connected(&self) {
        self.invalidate();
        self.online.store(true, Ordering::Release);
    }
    pub(crate) fn disconnected(&self) {
        self.online.store(false, Ordering::Release);
        self.invalidate();
    }
}

#[cfg(test)]
#[path = "../tests/unit/device_auth_cache/tests.rs"]
mod tests;
