//! Snapshot-consistent Claude catalog and runner-selection reads.
use super::*;

impl Store {
    pub(crate) fn claude_catalog_enabled(&self) -> Result<bool> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM factory_model_accesses WHERE access_id=$1)",
            [CLAUDE_AGENT_ACCESS],
            |row| row.get(0),
        )
        .map_err(Into::into)
    }

    pub(crate) fn claude_runner_options(&self) -> Result<ClaudeRunnerOptions> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let selected = claude_runner(&db)?;
        let selected_id = selected.map(|id| id.to_string());
        let mut stmt = db.prepare(
            "SELECT i.id,i.name,COALESCE(a.seen_ms >= $1 AND NOT i.removed,false),
                COALESCE(l.seen_ms >= $1 AND l.server_runner=0 AND c.verified_ms > 0,false)
            FROM runner_identities i LEFT JOIN live_automatic_runners l ON l.runner_id=i.id
            LEFT JOIN automatic_runner_contacts a ON a.runner_id=i.id
            LEFT JOIN claude_runner_catalogs c ON c.runner_id=i.id
            WHERE NOT i.removed OR i.id=$2
            ORDER BY lower(i.name),i.id",
        )?;
        let rows = stmt
            .query_map(params![fresh_after(), selected_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut runners = Vec::new();
        for (id, name, online, catalog_ready) in rows {
            let id = id.parse().map_err(|_| StoreError::Internal)?;
            runners.push(ClaudeRunner {
                id,
                name,
                online,
                catalog_ready: online && catalog_ready,
                models: claude_models(&db, id)?,
            });
        }
        Ok(ClaudeRunnerOptions {
            selected,
            runners,
            factory_granted: FACTORY_CLAUDE_AGENT.load(std::sync::atomic::Ordering::Relaxed),
        })
    }

    pub(crate) fn selected_claude_runner(&self) -> Result<Option<RunnerId>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        claude_runner(&db)
    }
}
