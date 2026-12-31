//! Durable import scheduling. A parked source wakes on native/journal changes;
//! only an actual unfinished transfer or stored error owns a deadline.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

impl Journal {
    pub(crate) fn navigation_commands(&self) -> Result<Vec<(CommandId, CommandId, u64)>> {
        Ok(self
            .db
            .prepare(
                "SELECT s.command_id,COALESCE(i.agent_continuation_root,c.id),c.ownership_epoch
            FROM statistics_sessions s JOIN commands c ON c.id=s.command_id
            JOIN command_inputs i ON i.command_id=c.id
            WHERE s.parent_session_id IS NULL AND c.inputs_purged=0 ORDER BY s.session_id",
            )?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? as u64,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .map(|(id, root, epoch)| Ok((id.parse()?, root.parse()?, epoch)))
            .collect::<Result<_>>()?)
    }
    pub(crate) fn import_version(&self) -> Result<u64> {
        Ok(self
            .db
            .query_row("PRAGMA data_version", [], |row| row.get(0))?)
    }

    pub(crate) fn import_registrations(
        &self,
        args: &crate::Args,
    ) -> Result<BTreeMap<std::path::PathBuf, BTreeSet<String>>> {
        let mut paths: BTreeMap<std::path::PathBuf, BTreeSet<String>> = BTreeMap::new();
        let mut query=self.db.prepare("WITH sources AS (
            SELECT session_id,command_id FROM statistics_sessions WHERE next_read_ms<?1
            UNION ALL SELECT NULL,command_id FROM archive_cursors a WHERE
                finished=0 OR supplement_scan_complete=0
                OR EXISTS(SELECT 1 FROM archive_blobs b WHERE b.command_id=a.command_id AND b.received<b.bytes))
            SELECT DISTINCT n.session_id,COALESCE(i.agent_continuation_root,c.id),
                s.setup_registration,s.setup_runner,c.runner_id
            FROM sources n JOIN commands c ON c.id=n.command_id
            JOIN command_inputs i ON i.command_id=c.id
            LEFT JOIN workspace_specs s ON s.spec_id=i.workspace_spec_id
            WHERE c.inputs_purged=0 AND c.kind='run_agent'")?;
        let registrations = query
            .query_map([executions::unsigned(u64::MAX)], |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (session, root, custom, owner, runner) in registrations {
            let path = if let Some(custom) = custom.filter(|path| !path.is_empty()) {
                ensure!(
                    owner.as_deref() == Some(runner.as_str()),
                    "Project setup belongs to another runner"
                );
                ensure!(
                    args.managed_opencode.is_none(),
                    "External OpenCode registration is not allowed on this managed Runner"
                );
                Some(custom.into())
            } else {
                args.opencode_registration.clone()
            };
            if let Some(path) = path {
                paths.entry(path).or_default().insert(match session {
                    Some(session) => session,
                    None => agent_session_id(root.parse()?),
                });
            }
        }
        Ok(paths)
    }

    pub(crate) fn archive_backfill_deadline(&self) -> Result<Option<u64>> {
        let due:Option<String>=self.db.query_row(
            "SELECT min(a.retry_after_ms) FROM archive_cursors a
             JOIN commands c ON c.id=a.command_id
             JOIN agent_executions e ON e.command_id=c.id
             JOIN command_inputs i ON i.command_id=c.id
             JOIN command_outcomes o ON o.command_id=c.id AND o.source='local'
             WHERE c.reported=1 AND c.kind='run_agent' AND c.inputs_purged=0 AND a.retry_after_ms<?1
             AND (((
                 a.finished=0 OR a.supplement_scan_complete=0
                 OR EXISTS(SELECT 1 FROM archive_blobs b WHERE b.command_id=c.id AND b.received<b.bytes))
               AND NOT EXISTS(SELECT 1 FROM command_agent_results lost
                 WHERE lost.command_id=c.id AND lost.source='local'
                   AND lost.phase='failed' AND lost.summary=?2
                   AND NOT EXISTS(SELECT 1 FROM archive_outbox b WHERE b.command_id=c.id AND b.batch_present=1)
                   AND NOT EXISTS(SELECT 1 FROM archive_blobs b WHERE b.command_id=c.id AND b.received<b.bytes)))
               OR (e.prompt_attempted=1 AND a.finished=1 AND a.native_archived=0 AND i.agent_read_only=1
                   AND i.agent_role IN ('orchestrator','orchestrator-question','orchestrator-memory','supervisor','memorizer')))",
            params![executions::unsigned(u64::MAX),WORKER_SESSION_LOST],|row|row.get(0))?;
        due.map(|due| due.parse().map_err(Into::into)).transpose()
    }
}
