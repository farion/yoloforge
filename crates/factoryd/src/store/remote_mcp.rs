use super::*;
use factory_protocol::mcp::{RemoteMcp, RemoteMcpAuth, RemoveRemoteMcp};

type Stored = (RemoteMcp, Option<Vec<u8>>);

pub(super) fn entries(db: &Connection) -> Result<Vec<RemoteMcp>> {
    super::catalog_storage::active_remote_mcps(db)
}

fn entry(db: &Connection, id: &str) -> Result<Option<Stored>> {
    super::catalog_storage::load_remote_mcp(db, id)
}

impl Store {
    pub(crate) fn refresh_remote_mcp_secret(
        &self,
        id: &str,
        revision: Revision,
        expected: &[u8],
        replacement: &[u8],
    ) -> Result<bool> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        Ok(db.execute(
            "UPDATE remote_mcps SET sealed=$1 WHERE id=$2 AND sealed=$3 AND revision=$4",
            params![replacement, id, expected, revision.0],
        )? == 1)
    }

    pub fn has_remote_mcp_key(&self) -> Result<bool> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM remote_mcps WHERE sealed IS NOT NULL)",
            [],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn remote_mcps(&self) -> Result<Vec<RemoteMcp>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        entries(&db)
    }

    pub(crate) fn remote_mcp_credentials(&self, id: &str) -> Result<Stored> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        entry(&db, id)?.ok_or(StoreError::NotFound)
    }

    pub(crate) fn save_remote_mcp(
        &self,
        mut meta: RemoteMcp,
        expected: Revision,
        replacement: Option<Vec<u8>>,
        remove: bool,
    ) -> Result<RemoteMcp> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = &meta.reference.id;
        if super::mcp::catalog(&tx)?
            .entries
            .iter()
            .any(|local| &local.id == id)
        {
            return Err(StoreError::Invalid(
                "Diese MCP-ID ist bereits lokal vergeben",
            ));
        }
        let current = entry(&tx, id)?;
        let revision = current
            .as_ref()
            .map_or(Revision(0), |(old, _)| old.reference.revision);
        if expected != revision {
            return Err(StoreError::RevisionConflict(revision));
        }
        if current.is_none() && entries(&tx)?.len() >= 32 {
            return Err(StoreError::Invalid("Maximal 32 Remote-MCPs"));
        }
        let sealed = match (
            current,
            replacement,
            remove || matches!(meta.auth, RemoteMcpAuth::None),
        ) {
            (_, _, true) => None,
            (_, Some(new), false) => Some(new),
            (Some((old, Some(sealed))), None, false) => {
                if old.url != meta.url || old.auth != meta.auth {
                    return Err(StoreError::Invalid(
                        "Bei Änderung des Endpunkts oder Headers den Schlüssel erneut eingeben",
                    ));
                }
                Some(sealed)
            }
            _ => None,
        };
        meta.has_key = sealed.is_some();
        let previous = super::catalog_storage::remote_mcp_revision(&tx, id)?;
        meta.reference.revision = Revision(previous.unwrap_or(0) + 1);
        super::catalog_storage::save_remote_mcp_row(&tx, &meta, sealed)?;
        event(&tx, "mcp.remote", id.clone(), &meta.reference)?;
        tx.commit()?;
        Ok(meta)
    }

    pub(crate) fn remove_remote_mcp(&self, id: &str, body: RemoveRemoteMcp) -> Result<bool> {
        self.mutate(body.request_id, &format!("mcp.remote.remove/{id}"), &body, |tx| {
            let (entry, _) = entry(tx, id)?.ok_or(StoreError::NotFound)?;
            if body.expected_revision != entry.reference.revision {
                return Err(StoreError::RevisionConflict(entry.reference.revision));
            }
            let in_use: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_mcp_grants g JOIN active_projects p ON p.id=g.project_id WHERE g.mcp_id=$1)",
                [id],
                |r| r.get(0),
            )?;
            if in_use {
                return Err(StoreError::Invalid("MCP zuerst in allen Projekten entfernen"));
            }
            super::catalog_storage::tombstone_remote_mcp(tx, id, entry.reference.revision)?;
            event(tx, "mcp.remote.removed", id.to_owned(), &entry.reference)?;
            Ok(true)
        })
    }

    pub(crate) fn remote_for_command(
        &self,
        runner: RunnerId,
        command: CommandId,
        id: &str,
    ) -> Result<Stored> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let raw: Option<(String, String)> = db
            .query_row(
                "SELECT c.id, s.id FROM commands c JOIN streams s ON s.id=c.stream_id
             JOIN active_projects p ON p.id=s.project_id
             WHERE c.id=$1 AND c.runner_id=$2 AND c.state='accepted'",
                params![command.to_string(), runner.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (raw, stream) = raw.ok_or(StoreError::NotFound)?;
        let command =
            super::command_storage::load(&db, raw.parse().map_err(|_| StoreError::Internal)?)?;
        let stream =
            super::relational::load_stream(&db, stream.parse().map_err(|_| StoreError::Internal)?)?;
        let selected = command
            .agent_spec
            .as_ref()
            .filter(|a| !a.read_only)
            .and_then(|a| a.remote_mcps.iter().find(|m| m.id == id))
            .ok_or(StoreError::NotFound)?;
        if command.ownership_epoch != stream.ownership_epoch
            || stream.runner_id != runner
            || !super::mcp::granted(&db, stream.project_id, id)?
        {
            return Err(StoreError::NotFound);
        }
        let (meta, sealed) = entry(&db, id)?.ok_or(StoreError::NotFound)?;
        if &meta.reference != selected {
            return Err(StoreError::NotFound);
        }
        Ok((meta, sealed))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/remote_mcp/tests.rs"]
mod tests;
