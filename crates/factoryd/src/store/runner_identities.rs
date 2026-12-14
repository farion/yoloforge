use super::*;
use factory_protocol::RunnerDetails;

fn name_taken(tx: &Transaction<'_>, id: RunnerId, name: &str) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM runner_identities WHERE NOT removed AND lower(name)=lower($1) AND id<>$2)",
        params![name, id.to_string()], |row| row.get(0),
    )?)
}

fn alternate_name(name: &str, number: u64) -> String {
    let (base, suffix) = if let Some(base) = name.strip_suffix(" 1") {
        (base, format!(" {number}"))
    } else {
        (name, format!(" ({number})"))
    };
    let end = base.floor_char_boundary((80 - suffix.len()).min(base.len()));
    format!("{}{suffix}", base[..end].trim_end())
}

// Store writers serialize the availability check and insert. The unique index
// is the final invariant, independent of desktop, runner process or Factory boot.
fn claim(tx: &Transaction<'_>, id: RunnerId, preferred: &str) -> Result<String> {
    if id==super::factory_merger::actor() {
        return Err(StoreError::Invalid("Factory-Ausführung ist kein registrierbarer Runner"));
    }
    let id_text = id.to_string();
    if let Some((name, removed)) = tx.query_row(
        "SELECT name,removed FROM runner_identities WHERE id=$1", [&id_text],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
    ).optional()? {
        return if removed { Err(StoreError::NotFound) } else { Ok(name) };
    }
    let mut name = preferred.to_owned();
    let mut number = 2;
    while name_taken(tx, id, &name)? {
        name = alternate_name(preferred, number);
        number += 1;
    }
    tx.execute("INSERT INTO runner_identities(id,name) VALUES($1,$2)", params![id_text, name])?;
    Ok(name)
}

pub(super) fn is_removed(db: &Connection, id: RunnerId) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM runner_identities WHERE id=$1 AND removed)",
        [id.to_string()], |r| r.get(0))?)
}

impl Store {
    pub(crate) fn enroll_runner(&self, id: RunnerId, preferred: &str) -> Result<DeviceCredential> {
        let preferred = preferred.trim();
        line(preferred, 80)?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let name = claim(&tx, id, preferred)?;
        let device = Device { id: DeviceId::new(), name, role: DeviceRole::Runner, runner_id: Some(id),
            created_unix_ms: super::super::unix_ms(), revoked: false };
        let token = super::devices::secret();
        super::catalog_storage::insert_device(&tx, &super::devices::digest(&token), &device)?;
        event(&tx, "device.created", device.id.to_string(), &device)?;
        tx.commit()?;
        Ok(DeviceCredential { device, token })
    }

    pub(crate) fn identify_runner(&self, id: RunnerId, preferred: &str, workspace: Option<String>) -> Result<String> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let name = claim(&tx, id, preferred.trim())?;
        if let Some(workspace) = workspace {
            tx.execute("UPDATE runner_identities SET workspace_path=$2 WHERE id=$1 AND workspace_path IS DISTINCT FROM $2",
                params![id.to_string(), workspace])?;
        }
        tx.commit()?;
        Ok(name)
    }

    pub(crate) fn runner_details(&self, id: RunnerId) -> Result<RunnerDetails> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        db.query_row("SELECT name,workspace_path FROM runner_identities WHERE id=$1 AND NOT removed",
            [id.to_string()], |r| Ok(RunnerDetails { issues: Vec::new(), name: r.get(0)?, workspace_path: r.get(1)? }))
            .optional()?.ok_or(StoreError::NotFound)
    }

    pub(crate) fn rename_runner(&self, id: RunnerId, name: &str) -> Result<Option<String>> {
        let name = name.trim();
        line(name, 80)?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if name_taken(&tx, id, name)? { return Ok(None); }
        if tx.execute("UPDATE runner_identities SET name=$2 WHERE id=$1 AND NOT removed",
            params![id.to_string(), name])? == 0 { return Err(StoreError::NotFound); }
        tx.commit()?;
        Ok(Some(name.to_owned()))
    }

    pub(crate) fn remove_runner(&self, id: RunnerId) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let key = id.to_string();
        if is_removed(&tx, id)? { return Ok(()); }
        let now = super::super::unix_ms();
        if tx.query_row(super::runner_restart::WORK_STATUS_SQL, params![key,now], |r| r.get::<_, bool>(0))?
            || tx.query_row("SELECT EXISTS(SELECT 1 FROM project_releases WHERE runner_id=$1 AND active=1)
                OR EXISTS(SELECT 1 FROM runner_restart_holds WHERE runner_id=$1 AND expires_ms>$2)
                OR EXISTS(SELECT 1 FROM publication_recovery_holds WHERE runner_id=$1 AND expires_ms>$2)",
                params![key, now], |r| r.get::<_, bool>(0))? {
            return Err(StoreError::WorkConflict);
        }
        // Old local enrollments may have a device but no identity until their
        // first registration on this version. Never create tombstones for random IDs.
        if tx.execute("UPDATE runner_identities SET removed=TRUE WHERE id=$1", [&key])? == 0 {
            let name: String = tx.query_row("SELECT name FROM devices WHERE runner_id=$1 AND role='runner'
                ORDER BY created_ms DESC,id LIMIT 1", [&key], |r| r.get(0)).optional()?.ok_or(StoreError::NotFound)?;
            tx.execute("INSERT INTO runner_identities(id,name,removed) VALUES($1,$2,TRUE)", params![key, name])?;
        }
        tx.execute("UPDATE devices SET revoked=1 WHERE runner_id=$1 AND role='runner' AND revoked=0", [&key])?;
        tx.execute("DELETE FROM live_automatic_runners WHERE runner_id=$1", [&key])?;
        tx.execute("DELETE FROM live_mcp_runners WHERE runner_id=$1", [&key])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runner_alternate_names_are_numbered_and_unicode_safe() {
        assert_eq!(alternate_name("Local Runner 1", 2), "Local Runner 2");
        assert_eq!(alternate_name("Builder", 3), "Builder (3)");
        let long = alternate_name(&"ä".repeat(80), 2);
        assert_eq!(long.len(), 80);
        assert!(long.ends_with(" (2)"));
    }
}
