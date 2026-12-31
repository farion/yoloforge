use super::*;
use factory_protocol::RunnerDetails;

pub(super) fn names(db: &Connection) -> Result<std::collections::BTreeMap<RunnerId, String>> {
    let mut statement = db.prepare("SELECT id,name FROM runner_identities ORDER BY id")?;
    statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                row.get::<_, String>(1)?,
            ))
        })?
        .collect::<pg::Result<_>>()
        .map_err(Into::into)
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
    if id == super::factory_merger::actor() {
        return Err(StoreError::Invalid(
            "Factory-Ausführung ist kein registrierbarer Runner",
        ));
    }
    let id_text = id.to_string();
    if let Some((name, removed)) = tx
        .query_row(
            "SELECT name,removed FROM runner_identities WHERE id=$1",
            [&id_text],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
        )
        .optional()?
    {
        return if removed {
            Err(StoreError::NotFound)
        } else {
            Ok(name)
        };
    }
    let mut name = preferred.to_owned();
    let mut number = 2;
    while name_taken(tx, id, &name)? {
        name = alternate_name(preferred, number);
        number += 1;
    }
    tx.execute(
        "INSERT INTO runner_identities(id,name) VALUES($1,$2)",
        params![id_text, name],
    )?;
    Ok(name)
}

#[derive(Clone, Copy, Default)]
struct RunnerPolicy {
    removed: bool,
    no_intents: bool,
}

impl RunnerPolicy {
    fn accepts_intents(self) -> bool {
        !self.removed && !self.no_intents
    }

    fn require_intents(self) -> Result<()> {
        if self.accepts_intents() {
            Ok(())
        } else {
            Err(StoreError::Invalid("Dieser Runner nimmt keine neuen Intent-, Review-, Integrations- oder Release-Aufträge an."))
        }
    }

    fn require_command(
        self,
        command: &RunnerCommand,
        draining: impl FnOnce(StreamId, RunnerId) -> Result<bool>,
    ) -> Result<()> {
        if self.removed {
            return Err(StoreError::NotFound);
        }
        if self.accepts_intents()
            || factory_protocol::directs::is_chat(command)
            || command.kind == CommandKind::CheckOpenCode
            || draining(command.stream_id, command.runner_id)?
        {
            return Ok(());
        }
        self.require_intents()
    }
}

fn identity(db: &Connection, id: RunnerId) -> Result<Option<RunnerPolicy>> {
    Ok(db
        .query_row(
            "SELECT removed,no_intents FROM runner_identities WHERE id=$1",
            [id.to_string()],
            |r| {
                Ok(RunnerPolicy {
                    removed: r.get(0)?,
                    no_intents: r.get(1)?,
                })
            },
        )
        .optional()?)
}

fn policy(db: &Connection, id: RunnerId) -> Result<RunnerPolicy> {
    // Legacy runners may still have a device but no identity.
    Ok(identity(db, id)?.unwrap_or_default())
}

pub(super) fn is_removed(db: &Connection, id: RunnerId) -> Result<bool> {
    Ok(policy(db, id)?.removed)
}

pub(super) fn accepts_intents(db: &Connection, id: RunnerId) -> Result<bool> {
    Ok(policy(db, id)?.accepts_intents())
}

pub(super) fn require_intents(db: &Connection, id: RunnerId) -> Result<()> {
    policy(db, id)?.require_intents()
}

const CAPTURE_DRAINS: &str = "INSERT INTO runner_intent_drains(stream_id)
    SELECT s.id FROM streams s WHERE s.runner_id=$1
      AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=s.id)
      AND EXISTS(SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
            WHERE st.stream_id=s.id
              AND (t.execution_command IS NOT NULL OR EXISTS(
                  SELECT 1 FROM commands c WHERE c.stream_id=s.id AND c.state IN ('pending','accepted')))
              AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
    ON CONFLICT DO NOTHING";

const ACTIVE_DRAIN: &str = "SELECT EXISTS(
    SELECT 1 FROM runner_intent_drains d JOIN streams s ON s.id=d.stream_id
    WHERE d.stream_id=$1 AND s.runner_id=$2
      AND EXISTS(SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
            WHERE st.stream_id=s.id AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')))";

/// This is the final write-side fence, shared by every command creation path.
/// Already queued commands are deliberately not withdrawn or stopped.
pub(super) fn require_command(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    policy(tx, command.runner_id)?.require_command(command, |stream, runner| {
        Ok(tx.query_row(
            ACTIVE_DRAIN,
            params![stream.to_string(), runner.to_string()],
            |r| r.get(0),
        )?)
    })
}

#[derive(Debug, PartialEq)]
enum Removal {
    AlreadyRemoved,
    MarkIdentity,
    TombstoneLegacyDevice(String),
}

fn removal(
    identity: Option<RunnerPolicy>,
    legacy_name: impl FnOnce() -> Result<Option<String>>,
) -> Result<Removal> {
    match identity {
        Some(policy) if policy.removed => Ok(Removal::AlreadyRemoved),
        Some(_) => Ok(Removal::MarkIdentity),
        None => legacy_name()?
            .map(Removal::TombstoneLegacyDevice)
            .ok_or(StoreError::NotFound),
    }
}

impl Store {
    pub(crate) fn set_runner_intent_policy(&self, id: RunnerId, no_intents: bool) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let previous: bool = tx.query_row(
            "SELECT no_intents FROM runner_identities WHERE id=$1",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if previous != no_intents {
            tx.execute(
                "DELETE FROM runner_intent_drains WHERE stream_id IN
                (SELECT id FROM streams WHERE runner_id=$1)",
                [id.to_string()],
            )?;
            if no_intents {
                tx.execute(CAPTURE_DRAINS, [id.to_string()])?;
            }
            tx.execute(
                "UPDATE runner_identities SET no_intents=$2 WHERE id=$1",
                params![id.to_string(), no_intents],
            )?;
        }
        tx.commit()?;
        if previous != no_intents {
            self.wake_scheduler();
        }
        Ok(())
    }

    pub(crate) fn enroll_runner(&self, id: RunnerId, preferred: &str) -> Result<DeviceCredential> {
        let preferred = preferred.trim();
        line(preferred, 80)?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let name = claim(&tx, id, preferred)?;
        let device = Device {
            id: DeviceId::new(),
            name,
            role: DeviceRole::Runner,
            runner_id: Some(id),
            created_unix_ms: super::super::unix_ms(),
            revoked: false,
        };
        let token = super::devices::secret();
        super::catalog_storage::insert_device(&tx, &super::devices::digest(&token), &device)?;
        event(&tx, "device.created", device.id.to_string(), &device)?;
        tx.commit()?;
        Ok(DeviceCredential { device, token })
    }

    pub(crate) fn identify_runner(
        &self,
        id: RunnerId,
        preferred: &str,
        workspace: Option<String>,
    ) -> Result<String> {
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
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        db.query_row(
            "SELECT name,workspace_path FROM runner_identities WHERE id=$1 AND NOT removed",
            [id.to_string()],
            |r| {
                Ok(RunnerDetails {
                    issues: Vec::new(),
                    name: r.get(0)?,
                    workspace_path: r.get(1)?,
                })
            },
        )
        .optional()?
        .ok_or(StoreError::NotFound)
    }

    pub(crate) fn rename_runner(&self, id: RunnerId, name: &str) -> Result<Option<String>> {
        let name = name.trim();
        line(name, 80)?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if name_taken(&tx, id, name)? {
            return Ok(None);
        }
        if tx.execute(
            "UPDATE runner_identities SET name=$2 WHERE id=$1 AND NOT removed",
            params![id.to_string(), name],
        )? == 0
        {
            return Err(StoreError::NotFound);
        }
        tx.commit()?;
        Ok(Some(name.to_owned()))
    }

    pub(crate) fn remove_runner(&self, id: RunnerId) -> Result<()> {
        let cache = &self.0.work_wakeups.auth;
        let _guard = cache.gate.write().map_err(|_| StoreError::Internal)?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let key = id.to_string();
        match removal(identity(&tx, id)?, || {
            Ok(tx
                .query_row(
                    "SELECT name FROM devices WHERE runner_id=$1 AND role='runner'
                 ORDER BY created_ms DESC,id LIMIT 1",
                    [&key],
                    |r| r.get(0),
                )
                .optional()?)
        })? {
            Removal::AlreadyRemoved => return Ok(()),
            Removal::MarkIdentity => {
                tx.execute(
                    "UPDATE runner_identities SET removed=TRUE WHERE id=$1",
                    [&key],
                )?;
            }
            Removal::TombstoneLegacyDevice(name) => {
                tx.execute(
                    "INSERT INTO runner_identities(id,name,removed) VALUES($1,$2,TRUE)",
                    params![key, name],
                )?;
            }
        }
        super::catalog_storage::revoke_runner_devices(&tx, id)?;
        tx.execute(
            "DELETE FROM live_automatic_runners WHERE runner_id=$1",
            [&key],
        )?;
        tx.execute(
            "DELETE FROM automatic_runner_contacts WHERE runner_id=$1",
            [&key],
        )?;
        tx.execute(
            "DELETE FROM factory_merger_workers WHERE runner_id=$1",
            [&key],
        )?;
        super::scheduler::runner_inputs_changed(&tx, id)?;
        super::sync_targets::runner_removed(&tx, id)?;
        super::runner_work::cancel_all(&tx, id)?;
        event(&tx, "runner.connection", key, &false)?;
        tx.commit()?;
        cache.invalidate();
        self.wake_scheduler();
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/runner_identities/tests.rs"]
mod tests;
