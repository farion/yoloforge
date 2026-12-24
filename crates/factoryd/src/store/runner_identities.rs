use super::*;
use factory_protocol::RunnerDetails;

pub(super) fn names(db: &Connection) -> Result<std::collections::BTreeMap<RunnerId, String>> {
    let mut statement = db.prepare("SELECT id,name FROM runner_identities ORDER BY id")?;
    statement.query_map([], |row| Ok((
        row.get::<_, String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
        row.get::<_, String>(1)?,
    )))?.collect::<pg::Result<_>>().map_err(Into::into)
}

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

pub(super) fn accepts_intents(db: &Connection, id: RunnerId) -> Result<bool> {
    Ok(!db.query_row("SELECT EXISTS(SELECT 1 FROM runner_identities WHERE id=$1 AND no_intents)",
        [id.to_string()], |r| r.get::<_,bool>(0))?)
}

pub(super) fn require_intents(db: &Connection, id: RunnerId) -> Result<()> {
    if accepts_intents(db,id)? { Ok(()) } else {
        Err(StoreError::Invalid("Dieser Runner nimmt keine neuen Intent-, Review-, Integrations- oder Release-Aufträge an."))
    }
}

fn command_admitted(accepts_intents: bool, chat: bool, diagnostic: bool, draining: bool) -> bool {
    accepts_intents || chat || diagnostic || draining
}

/// This is the final write-side fence, shared by every command creation path.
/// Already queued commands are deliberately not withdrawn or stopped.
pub(super) fn require_command(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let accepts = accepts_intents(tx,command.runner_id)?;
    let chat = factory_protocol::directs::is_chat(command);
    let diagnostic = command.kind == CommandKind::CheckOpenCode;
    let draining = !accepts && tx.query_row("SELECT EXISTS(
        SELECT 1 FROM runner_intent_drains d JOIN streams s ON s.id=d.stream_id
        WHERE d.stream_id=$1 AND s.runner_id=$2
          AND EXISTS(SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
                WHERE st.stream_id=s.id AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')))",
        params![command.stream_id.to_string(),command.runner_id.to_string()],|r|r.get::<_,bool>(0))?;
    if command_admitted(accepts,chat,diagnostic,draining) { Ok(()) } else {
        require_intents(tx,command.runner_id)
    }
}

impl Store {
    pub(crate) fn set_runner_intent_policy(&self, id: RunnerId, no_intents: bool) -> Result<()> {
        let mut db=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous:bool=tx.query_row("SELECT no_intents FROM runner_identities WHERE id=$1",
            [id.to_string()],|r|r.get(0))?;
        if previous != no_intents {
            tx.execute("DELETE FROM runner_intent_drains WHERE stream_id IN
                (SELECT id FROM streams WHERE runner_id=$1)",[id.to_string()])?;
            if no_intents {
                tx.execute("INSERT INTO runner_intent_drains(stream_id)
                    SELECT s.id FROM streams s WHERE s.runner_id=$1
                      AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=s.id)
                      AND EXISTS(SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
                            WHERE st.stream_id=s.id
                              AND (t.execution_command IS NOT NULL OR EXISTS(
                                  SELECT 1 FROM commands c WHERE c.stream_id=s.id AND c.state IN ('pending','accepted')))
                              AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
                    ON CONFLICT DO NOTHING",[id.to_string()])?;
            }
            tx.execute("UPDATE runner_identities SET no_intents=$2 WHERE id=$1",
                params![id.to_string(),no_intents])?;
        }
        tx.commit()?;
        if previous != no_intents { self.wake_scheduler(); }
        Ok(())
    }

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
        if tx.query_row(super::runner_work::WORK_STATUS_SQL, params![key,now], |r| r.get::<_, bool>(0))?
            || tx.query_row("SELECT EXISTS(SELECT 1 FROM project_releases WHERE runner_id=$1 AND active=1)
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
    fn stateless_no_intents_admission_preserves_chats_diagnostics_and_existing_assignments() {
        for (accepts,chat,diagnostic,draining,expected) in [
            (true,false,false,false,true),
            (false,true,false,false,true),
            (false,false,true,false,true),
            (false,false,false,true,true),
            (false,false,false,false,false),
        ] {
            assert_eq!(command_admitted(accepts,chat,diagnostic,draining),expected);
        }
    }

    #[test]
    fn stateless_no_intents_fences_every_work_admission_without_disabling_presence_or_sync() {
        let insertion=include_str!("command_storage.rs").split("pub(super) fn insert(").nth(1).unwrap();
        assert!(insertion.find("require_command(tx,value)").unwrap()
            < insertion.find("INSERT INTO commands").unwrap());
        assert!(include_str!("work.rs").contains("require_intents(tx,body.runner_id)"));
        assert!(include_str!("tasks.rs").contains("require_intents(tx,runner)"));
        assert!(include_str!("checkpoints.rs").contains("require_intents(tx,body.target_runner)"));
        assert!(include_str!("project_checks.rs").contains("accepts_intents(&db,runner)? { return Ok(None); }"));
        assert!(include_str!("releases.rs").contains("accepts_intents(tx,candidate.1.id)?"));
        let scheduling=include_str!("scheduler.rs");
        assert!(scheduling.contains("i.id=l.runner_id AND i.no_intents"));
        assert!(scheduling.contains("accepts_intents(&tx,runner)?"));
        assert!(scheduling.contains("observe_runner_hardware"));
        // Sync continues to use all live runners, not only execution runners.
        assert!(!include_str!("project_sync.rs").contains("no_intents"));
    }

    #[test]
    fn runner_alternate_names_are_numbered_and_unicode_safe() {
        assert_eq!(alternate_name("Local Runner 1", 2), "Local Runner 2");
        assert_eq!(alternate_name("Builder", 3), "Builder (3)");
        let long = alternate_name(&"ä".repeat(80), 2);
        assert_eq!(long.len(), 80);
        assert!(long.ends_with(" (2)"));
    }
}
