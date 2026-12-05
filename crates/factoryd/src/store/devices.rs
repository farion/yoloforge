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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        super::catalog_storage::device_by_token(&db, &digest(token))
    }
    pub fn create_device(&self, body: CreateDevice) -> Result<DeviceCredential> {
        if body.runner_id==Some(super::factory_merger::actor()) {
            return Err(StoreError::Invalid("Factory-Ausführung ist kein registrierbarer Runner"));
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
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut device = super::catalog_storage::device_by_id(&tx, id)?.ok_or(StoreError::NotFound)?;
        if !device.revoked {
            device.revoked = true;
            tx.execute("UPDATE devices SET revoked=1 WHERE id=$1", [id.to_string()])?;
            event(&tx, "device.revoked", id.to_string(), &device)?;
        }
        tx.commit()?;
        Ok(device)
    }
}
