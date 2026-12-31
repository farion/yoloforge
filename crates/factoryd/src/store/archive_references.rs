use super::*;
use factory_core::conversation_order::{BodyInventory, BODY_REFERENCE};

impl Store {
    pub(crate) fn archive_inventory(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<BodyInventory> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = super::work::command_access(&tx, id, runner, epoch, true)?;
        if command.root == id {
            return Ok(Default::default());
        }
        // One prior completed turn, never all copies of the session history.
        // The size cap only limits reuse; misses are sent in full.
        let mut stmt = tx.prepare(
            "WITH previous AS (
            SELECT a.command_id FROM command_agents a JOIN archive_status s USING(command_id)
            JOIN commands c ON c.id=a.command_id
            WHERE (a.continuation_root=$1 OR a.command_id=$1) AND a.role='direct'
              AND s.final_scan_complete AND c.rowid<(SELECT rowid FROM commands WHERE id=$2)
            ORDER BY c.rowid DESC LIMIT 1)
            SELECT h.message_id,COALESCE(m.body_sequence,m.sequence),m.fingerprint
            FROM previous p JOIN archive_conversation_messages h USING(command_id)
            JOIN archive_messages m ON m.sequence=h.content_sequence
            WHERE h.child_id='' ORDER BY h.message_id LIMIT 16384",
        )?;
        let rows = stmt.query_map(params![command.root.to_string(), id.to_string()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, u64>(1)?, r.get::<_, String>(2)?),
            ))
        })?;
        Ok(rows.collect::<pg::Result<_>>()?)
    }
}

// An inventory is only a hint. Authorize every reference in the write
// transaction, independent of the client, the inventory and the cache.
pub(super) fn resolve(
    tx: &Transaction<'_>,
    root: CommandId,
    id: CommandId,
    messages: &[serde_json::Value],
) -> Result<std::collections::BTreeMap<String, (u64, String, usize)>> {
    let mut keys = Vec::new();
    let mut ids = Vec::new();
    let mut hashes = Vec::new();
    for msg in messages.iter().filter(|m| m["type"] == BODY_REFERENCE) {
        let invalid = StoreError::Invalid("Invalid archive body reference");
        let Some(seq) = msg["metadata"]["sequence"]
            .as_u64()
            .filter(|s| *s <= i64::MAX as u64)
        else {
            return Err(invalid);
        };
        let Some(hash) = msg["metadata"]["fingerprint"].as_str() else {
            return Err(invalid);
        };
        keys.push(seq.to_string());
        ids.push(msg["id"].as_str().ok_or(invalid)?.to_owned());
        hashes.push(hash.to_owned());
    }
    if keys.is_empty() {
        return Ok(Default::default());
    }
    let mut stmt=tx.prepare("SELECT m.message_id,m.sequence,m.fingerprint,m.estimated_bytes
        FROM unnest($1::text[],$2::text[],$3::text[]) r(seq,mid,hash)
        JOIN archive_messages m ON m.sequence=r.seq::bigint AND m.message_id=r.mid AND m.fingerprint=r.hash
        JOIN command_agents a ON a.command_id=m.command_id
        JOIN command_agents target ON target.command_id=$5 AND target.continuation_root=$4
        WHERE COALESCE(a.continuation_root,a.command_id)=$4 AND a.role='direct' AND target.role='direct'
          AND m.command_id<>$5 AND m.child_session_id IS NULL AND m.body_sequence IS NULL")?;
    let resolved = stmt
        .query_map(
            params![keys, ids, hashes, root.to_string(), id.to_string()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (
                        r.get::<_, u64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, usize>(3)?,
                    ),
                ))
            },
        )?
        .collect::<pg::Result<std::collections::BTreeMap<_, _>>>()?;
    if resolved.len() != keys.len() {
        return Err(StoreError::WorkConflict);
    }
    Ok(resolved)
}
