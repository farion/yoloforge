use super::*;
pub(super) fn digest(value: &str) -> String {
    format!("{:x}", Sha256::digest(value.as_bytes()))
}
pub(super) fn secret() -> String {
    format!(
        "yf_{}{}",
        RequestId::new().to_string().replace('-', ""),
        RequestId::new().to_string().replace('-', "")
    )
}
impl Store {
    pub fn authenticate_device(&self, token: &str) -> Result<Option<Device>> {
        let cache = &self.0.work_wakeups.auth;
        let _guard = cache.gate.read().map_err(|_| StoreError::Internal)?;
        let revision = cache.generation();
        let hash = digest(token);
        if let Some(device) = revision.and_then(|revision| cache.get(revision, &hash)) {
            return Ok(Some(device));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let device = super::catalog_storage::device_by_token(&db, &hash)?;
        if let (Some(revision), Some(device)) = (revision, device.as_ref()) {
            cache.insert(revision, hash, device.clone());
        }
        Ok(device)
    }
    pub(crate) fn device_active(&self, id: DeviceId) -> Result<bool> {
        let cache = &self.0.work_wakeups.auth;
        let _guard = cache.gate.read().map_err(|_| StoreError::Internal)?;
        if let Some(active) = cache
            .generation()
            .and_then(|revision| cache.active(revision, id))
        {
            return Ok(active);
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(super::catalog_storage::device_by_id(&db, id)?.is_some_and(|device| !device.revoked))
    }
    pub fn create_device(&self, body: CreateDevice) -> Result<DeviceCredential> {
        if body.runner_id == Some(super::factory_merger::actor()) {
            return Err(StoreError::Invalid(
                "Factory-Ausführung ist kein registrierbarer Runner",
            ));
        }
        line(&body.name, 80)?;
        if (body.role == DeviceRole::Runner) != body.runner_id.is_some() {
            return Err(StoreError::Invalid("Invalid device role or runner binding"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let device = Device {
            id: DeviceId::new(),
            name: body.name,
            role: body.role,
            runner_id: body.runner_id,
            created_unix_ms: super::super::unix_ms(),
            revoked: false,
        };
        let token = secret();
        super::catalog_storage::insert_device(&tx, &digest(&token), &device)?;
        event(&tx, "device.created", device.id.to_string(), &device)?;
        tx.commit()?;
        Ok(DeviceCredential { device, token })
    }
    pub fn devices(&self) -> Result<Vec<Device>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        super::catalog_storage::all_devices(&tx)
    }
    pub fn revoke_device(&self, id: DeviceId) -> Result<Device> {
        // A request cannot refill an old credential while revocation commits.
        let cache = &self.0.work_wakeups.auth;
        let _guard = cache.gate.write().map_err(|_| StoreError::Internal)?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut device =
            super::catalog_storage::device_by_id(&tx, id)?.ok_or(StoreError::NotFound)?;
        if !device.revoked {
            device.revoked = true;
            tx.execute("UPDATE devices SET revoked=1 WHERE id=$1", [id.to_string()])?;
            event(&tx, "device.revoked", id.to_string(), &device)?;
        }
        tx.commit()?;
        cache.invalidate();
        Ok(device)
    }
}
