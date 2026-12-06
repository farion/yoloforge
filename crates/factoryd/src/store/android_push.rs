use super::*;
use crate::android_push::{Config, Entry, Registration, SettingsUpdate, Target};

impl Store {
    pub(crate) fn android_push_config(&self) -> Result<Option<Config>> {
        match std::fs::read(self.2.as_ref()) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(StoreError::Internal),
        }
    }

    pub(crate) fn save_android_push(&self, update: SettingsUpdate) -> Result<serde_json::Value> {
        let _db = self.0.get().map_err(|_| StoreError::Internal)?;
        let config = update.apply(self.android_push_config()?)?;
        use std::io::Write;
        let parent = self
            .2
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| StoreError::Internal)?;
        file.write_all(&serde_json::to_vec(&config)?)
            .map_err(|_| StoreError::Internal)?;
        file.as_file()
            .sync_all()
            .map_err(|_| StoreError::Internal)?;
        file.persist(self.2.as_ref())
            .map_err(|_| StoreError::Internal)?;
        Ok(config.status())
    }

    pub(crate) fn register_android_push(
        &self,
        id: &str,
        owner: &str,
        input: Registration,
    ) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let config = self
            .android_push_config()?
            .filter(|c| c.enabled)
            .ok_or(StoreError::NotFound)?;
        if input.sender != config.sender()
            || input.token.is_empty()
            || input.token.len() > 4096
            || !input.token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(StoreError::Invalid("Invalid Android push registration"));
        }
        let tx = db.transaction()?;
        // Same app installation may return the same FCM token after a local re-login.
        tx.execute(
            "DELETE FROM android_push_devices WHERE token=$1 AND owner=$2 AND id<>$3",
            params![input.token, owner, id],
        )?;
        let count = tx
            .execute(
                "INSERT INTO android_push_devices(id,owner,sender,token,inbox_cursor)
                 VALUES($1,$2,$3,$4,COALESCE((SELECT max(id) FROM inbox_entries),0))
             ON CONFLICT(id) DO UPDATE SET sender=excluded.sender,token=excluded.token,retry_after=0
             WHERE android_push_devices.owner=excluded.owner AND (android_push_devices.sender<>excluded.sender OR android_push_devices.token<>excluded.token)",
                params![id, owner, input.sender, input.token],
            )
            .map_err(|e| {
                if e.is_constraint_violation() { StoreError::WorkConflict }
                else { StoreError::Internal }
            })?;
        if count == 0
            && !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM android_push_devices WHERE id=$1 AND owner=$2)",
                params![id, owner],
                |r| r.get(0),
            )?
        {
            return Err(StoreError::NotFound);
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn unregister_android_push(&self, id: &str, owner: &str) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        db.execute(
            "DELETE FROM android_push_devices WHERE id=$1 AND owner=$2",
            params![id, owner],
        )?;
        Ok(())
    }

    pub(crate) fn android_push_batch(
        &self,
        sender: &str,
        bootstrap: &str,
        now: u64,
    ) -> Result<Vec<(Target, Entry)>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        tx.execute(
            "DELETE FROM android_push_devices WHERE (owner<>$1 OR owner='') AND NOT EXISTS
            (SELECT 1 FROM devices WHERE id=owner AND revoked=0)",
            [bootstrap],
        )?;
        let batch = {
            let mut stmt = tx.prepare("SELECT d.id,d.token,i.id FROM android_push_devices d
                JOIN LATERAL (SELECT id FROM inbox_entries WHERE id>d.inbox_cursor ORDER BY id LIMIT 1) i ON true
                WHERE d.sender=$1 AND d.retry_after<=$2 ORDER BY i.id,d.id LIMIT 32")?;
            let rows = stmt.query_map(params![sender,now], |r| {
                let id = r.get::<_,u64>(2)?.to_string();
                Ok((Target { id:r.get(0)?, token:r.get(1)? }, Entry {kind:"entry",id}))
            })?;
            rows.collect::<pg::Result<Vec<_>>>()?
        };
        tx.commit()?;
        Ok(batch)
    }

    pub(crate) fn android_push_result(
        &self,
        target: Target,
        entry: Entry,
        result: crate::android_push::Delivery,
    ) -> Result<()> {
        use crate::android_push::Delivery;
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        match result {
            Delivery::Sent => db.execute(
                "UPDATE android_push_devices SET inbox_cursor=GREATEST(inbox_cursor,$3) WHERE id=$1 AND token=$2",
                params![target.id, target.token, entry.id.parse::<u64>().map_err(|_|StoreError::Internal)?],
            )?,
            Delivery::Unregistered => db.execute(
                "DELETE FROM android_push_devices WHERE id=$1 AND token=$2",
                params![target.id, target.token],
            )?,
            Delivery::Retry => db.execute(
                "UPDATE android_push_devices SET retry_after=$3 WHERE id=$1 AND token=$2",
                params![target.id, target.token, super::super::unix_ms() + 60_000],
            )?,
        };
        Ok(())
    }
}
