//! Transient, per-Store native bodies. Membership, ordering, fingerprint and
//! answer attribution always come from the reader's own database snapshot.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct Bodies(moka::sync::Cache<(u64, String), bytes::Bytes>);

impl Default for Bodies {
    fn default() -> Self {
        Self(
            moka::sync::Cache::builder()
                .weigher(|_: &(u64, String), value: &bytes::Bytes| {
                    value.len().saturating_add(160).min(u32::MAX as usize) as u32
                })
                .max_capacity(96 * 1024 * 1024)
                .time_to_idle(std::time::Duration::from_secs(600))
                .build(),
        )
    }
}

impl Bodies {
    pub(super) fn committed(
        &self,
        sequences: Vec<u64>,
        hashes: impl Iterator<Item = String>,
        bodies: Vec<Option<bytes::Bytes>>,
    ) {
        // insert_archive_batch returns sequences in input order. References
        // consume their position but never store their wire envelope as JSON.
        for (key, body) in sequences.into_iter().zip(hashes).zip(bodies) {
            if let Some(bytes) = body {
                self.0.insert(key, bytes);
            }
        }
    }

    pub(super) fn load(
        &self,
        db: &Connection,
        keys: impl IntoIterator<Item = (u64, String)>,
    ) -> Result<BTreeMap<u64, serde_json::Value>> {
        self.resolve(keys, |missing| {
            structured_storage::archive_messages_by_sequences(db, missing)
        })
    }

    fn resolve(
        &self,
        keys: impl IntoIterator<Item = (u64, String)>,
        read: impl FnOnce(&[u64]) -> Result<BTreeMap<u64, serde_json::Value>>,
    ) -> Result<BTreeMap<u64, serde_json::Value>> {
        let mut result = BTreeMap::new();
        let mut missing = BTreeMap::new();
        for key in keys {
            if let Some(bytes) = self.0.get(&key) {
                result.insert(key.0, serde_json::from_slice(&bytes)?);
            } else {
                missing.insert(key.0, key.1);
            }
        }
        if !missing.is_empty() {
            let mut rows = read(&missing.keys().copied().collect::<Vec<_>>())?;
            for (sequence, hash) in missing {
                let value = rows.remove(&sequence).ok_or(StoreError::Internal)?;
                self.0
                    .insert((sequence, hash), serde_json::to_vec(&value)?.into());
                result.insert(sequence, value);
            }
        }
        Ok(result)
    }
}

impl Store {
    pub(crate) fn prepare_recent_archives(&self) -> Result<()> {
        let cache = self
            .4
            .lock()
            .map_err(|_| StoreError::Internal)?
            .archive_bodies
            .clone();
        let mut connection = self.0.observation()?;
        let tx = connection.read_transaction()?;
        let keys=tx.prepare("WITH recent AS MATERIALIZED (
            SELECT id FROM tickets t WHERE execution_command IS NOT NULL
                AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            ORDER BY created_ms DESC LIMIT 12
        ), sources AS (
            SELECT i.command_id FROM recent r JOIN intent_input_commands i ON i.ticket_id=r.id
            UNION SELECT a.command_id FROM recent r JOIN command_agents a ON a.review_of=r.id AND a.role='reviewer'
        ), latest AS (
            SELECT a.sequence,a.fingerprint,sum(a.estimated_bytes) OVER(ORDER BY a.sequence DESC) AS bytes
            FROM (SELECT DISTINCT m.content_sequence FROM sources i
                JOIN archive_conversation_messages m ON m.command_id=i.command_id AND m.child_id='') h
            JOIN archive_messages a ON a.sequence=h.content_sequence
        ) SELECT sequence,fingerprint FROM latest WHERE bytes<=16777216 ORDER BY sequence DESC LIMIT 4096")?
            .query_map([],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<pg::Result<Vec<(u64,String)>>>()?;
        for group in keys.chunks(256) {
            cache.load(&tx, group.iter().cloned())?;
        }
        let recent = tx
            .prepare(
                "SELECT id FROM tickets t WHERE execution_command IS NOT NULL
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            ORDER BY created_ms DESC LIMIT 12",
            )?
            .query_map([], |r| {
                r.get::<_, String>(0)?
                    .parse::<TicketId>()
                    .map_err(|_| pg::Error::Conversion)
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        drop(tx);
        drop(connection);
        for ticket in recent {
            match self.intent_document(ticket) {
                Ok(_) | Err(StoreError::NotFound) => {}
                Err(error) => eprintln!("Preparing Intent {ticket} failed: {error:?}"),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/archive_observations.rs"]
mod tests;
