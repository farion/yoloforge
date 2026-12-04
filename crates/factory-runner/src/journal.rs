use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    path::Path,
    time::Duration,
};

mod storage;

pub struct Journal {
    pub(crate) db: Connection,
    _lock: File,
}
impl Drop for Journal {
    fn drop(&mut self) {
        // Explicit unlock also releases the lock if a concurrent fork briefly
        // inherited the descriptor before close-on-exec. Closing alone can keep
        // the lock alive until that child reaches exec.
        let _ = fs2::FileExt::unlock(&self._lock);
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    #[serde(default)]
    pub inputs_purged: bool,
    /// The server already accepted this command, but its local write-ahead
    /// history was absent. Never infer that no external side effect occurred.
    #[serde(default)]
    pub recovery_required: bool,
    /// A crash during target Git requires inspection, never a guessed replay.
    #[serde(default)]
    pub target_git_started: bool,
    #[serde(default)]
    pub repository: Option<crate::managed::Plan>,
    #[serde(default)]
    pub review: Option<crate::hosting::ReviewEvidence>,
    #[serde(default)]
    pub checkpoint: Option<crate::checkpoint::Plan>,
    #[serde(default)]
    pub runtime_published: bool,
    #[serde(default)]
    pub removals: std::collections::BTreeMap<RequestId, crate::containment::RemovalAttempt>,
    #[serde(default)]
    pub container_actions: std::collections::BTreeMap<RequestId, crate::containment::Attempt>,
    pub command: RunnerCommand,
    pub ack_request: RequestId,
    pub result_request: RequestId,
    pub result: Option<CommandOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publication_notice: Option<PublicationNotice>,
    pub reported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_reset_verified: Option<RequestId>,
    #[serde(default)]
    pub agent: Option<crate::agent::Execution>,
    #[serde(default)]
    pub excerpt: Option<SessionExcerpt>,
    #[serde(default)]
    pub archive: crate::archive::Cursor,
    #[serde(default)]
    pub compactions: std::collections::BTreeMap<RequestId, crate::compaction::Receipt>,
    #[serde(default)]
    pub question_snapshot: Option<Vec<ExternalQuestion>>,
    #[serde(default)]
    pub replies: std::collections::BTreeMap<RequestId, crate::questions::Receipt>,
}

impl Journal {
    pub fn open(path: &Path, server: &str, runner: RunnerId) -> Result<Self> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))?;
        fs2::FileExt::try_lock_exclusive(&lock)?;
        let mut db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
        let tx = db.transaction()?;
        let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version <= 12, "runner journal schema is too new");
        if version == 0 {
            tx.execute_batch(storage::SCHEMA_DDL)?;
            tx.execute(
                "INSERT INTO identity VALUES(1,?1,?2)",
                params![server.trim_end_matches('/'), runner.to_string()],
            )?;
            tx.execute_batch("PRAGMA user_version=12;")?;
        } else if version < 12 {
            storage::migrate_v12(&tx)?;
        }
        let json_artifacts: i64 = tx.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE sql IS NOT NULL AND sql LIKE '%json_%'",
            [],
            |r| r.get(0),
        )?;
        ensure!(json_artifacts == 0, "runner journal schema must not contain JSON checks or projections");
        let (saved_server, saved_runner): (String, String) =
            tx.query_row("SELECT server,runner FROM identity WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        ensure!(
            saved_server == server.trim_end_matches('/') && saved_runner == runner.to_string(),
            "journal belongs to a different runner or server"
        );
        tx.commit()?;
        Ok(Self { db, _lock: lock })
    }

    pub fn receive(&self, mut command: RunnerCommand) -> Result<Record> {
        if let Some(record) = self.record(command.id)? {
            if record.inputs_purged {
                ensure!(
                    matches!(command.state, CommandState::Succeeded | CommandState::Failed),
                    "A purged command must never be executed again"
                );
                if let Some(spec) = &mut command.agent_spec {
                    spec.files.clear();
                    spec.images.clear();
                }
            }
            let old = &record.command;
            ensure!(
                old.runner_id == command.runner_id
                    && old.stream_id == command.stream_id
                    && old.ownership_epoch == command.ownership_epoch
                    && old.kind == command.kind
                    && old.intent_key == command.intent_key
                    && old.workspace_spec == command.workspace_spec
                    && old.agent_spec == command.agent_spec
                    && old.created_unix_ms == command.created_unix_ms,
                "command ID reused with different immutable payload"
            );
            return Ok(record);
        }
        let record = Record {
            inputs_purged: false,
            target_git_started: false,
            recovery_required: command.state != CommandState::Pending
                && command.kind != CommandKind::CheckOpenCode,
            repository: None,
            review: None,
            checkpoint: None,
            runtime_published: false,
            removals: Default::default(),
            container_actions: Default::default(),
            command,
            ack_request: RequestId::new(),
            result_request: RequestId::new(),
            result: None,
            publication_notice: None,
            reported: false,
            draft_reset_verified: None,
            agent: None,
            question_snapshot: None,
            replies: Default::default(),
            excerpt: None,
            archive: Default::default(),
            compactions: Default::default(),
        };
        self.save(&record)?;
        Ok(record)
    }

    pub fn record(&self, id: CommandId) -> Result<Option<Record>> {
        storage::load_record_by_str(&self.db, &id.to_string())
    }

    pub(crate) fn read_record_from_conn(db: &Connection, id: CommandId) -> Result<Option<Record>> {
        storage::load_record_by_str(db, &id.to_string())
    }

    pub fn save(&self, record: &Record) -> Result<()> {
        storage::save_record_in(&self.db, record, true)
    }

    pub fn input_sources(&self, workspace: &Path) -> Result<Vec<Record>> {
        let path = workspace.to_str().context("Non-UTF8 input workspace")?;
        let mut stmt = self.db.prepare(
            "SELECT id FROM commands WHERE agent_workspace_path=?1 AND inputs_purged=0 ORDER BY rowid",
        )?;
        let ids = stmt
            .query_map([path], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(rec) = storage::load_record_by_str(&self.db, &id)? {
                out.push(rec);
            }
        }
        Ok(out)
    }

    pub fn input_cleanup_candidate(&self, now: u64) -> Result<Option<Record>> {
        let id: Option<String> = self
            .db
            .query_row(
                "SELECT id FROM commands WHERE reported=1
                 AND has_result=1
                 AND (archive_finished=1 OR agent_prompt_attempted=0)
                 AND COALESCE(agent_inputs_cleaned,0)=0
                 AND COALESCE(agent_has_input_prompt,0)=1
                 AND (COALESCE(agent_has_files,0)=1 OR COALESCE(agent_has_input_batches,0)=1)
                 AND COALESCE(agent_input_cleanup_after_ms,0)<=?1
                 ORDER BY COALESCE(agent_input_cleanup_after_ms,0), rowid LIMIT 1",
                [now.min(i64::MAX as u64) as i64],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            Some(id) => storage::load_record_by_str(&self.db, &id),
            None => Ok(None),
        }
    }

    pub fn unreported(&self) -> Result<Vec<Record>> {
        let mut stmt = self
            .db
            .prepare("SELECT id FROM commands WHERE reported=0 AND has_result=1 ORDER BY rowid")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(rec) = storage::load_record_by_str(&self.db, &id)? {
                out.push(rec);
            }
        }
        Ok(out)
    }

    pub fn archive_backfill(&self, now: u64) -> Result<Option<Record>> {
        let bound = now.min(i64::MAX as u64) as i64;
        let id: Option<String> = self
            .db
            .query_row(
                "SELECT id FROM commands WHERE reported=1
                 AND kind='run_agent'
                 AND has_result=1
                 AND inputs_purged=0
                 AND agent_prompt_attempted IN (0,1)
                 AND (archive_finished=0 OR archive_supplement_complete=0 OR archive_has_incomplete_blobs=1)
                 AND archive_retry_after_ms<=?1
                 ORDER BY CASE WHEN archive_finished=0
                     AND (COALESCE(agent_discussion,0)=1 OR agent_prompt_attempted=0)
                     THEN 0 ELSE 1 END,
                     archive_retry_after_ms, rowid LIMIT 1",
                [bound],
                |r| r.get(0),
            )
            .optional()?;
        let id = match id {
            Some(id) => Some(id),
            None => self
                .db
                .query_row(
                    "SELECT id FROM commands WHERE reported=1
                     AND kind='run_agent'
                     AND has_result=1
                     AND inputs_purged=0
                     AND agent_prompt_attempted=1
                     AND archive_finished=1
                     AND archive_native_archived=0
                     AND COALESCE(agent_read_only,0)=1
                     AND agent_role IN ('orchestrator','orchestrator-question','orchestrator-memory','supervisor','memorizer','reviewer')
                     AND archive_retry_after_ms<=?1
                     ORDER BY archive_retry_after_ms, rowid LIMIT 1",
                    [bound],
                    |r| r.get(0),
                )
                .optional()?,
        };
        match id {
            Some(id) => storage::load_record_by_str(&self.db, &id),
            None => Ok(None),
        }
    }

    pub(crate) fn prior_target_git_records(
        &self,
        exclude: CommandId,
        stream: StreamId,
        epoch: u64,
    ) -> Result<Vec<(Record, bool)>> {
        let mut stmt = self.db.prepare(
            "SELECT id, target_git_started, target_git_started_known FROM commands
             WHERE id<>?1 AND stream_id=?2 AND ownership_epoch=?3 AND kind='target_git'
             ORDER BY rowid",
        )?;
        let rows = stmt
            .query_map(
                params![exclude.to_string(), stream.to_string(), epoch as i64],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, i64>(2)? != 0)),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for (id, started, known) in rows {
            if let Some(rec) = storage::load_record_by_str(&self.db, &id)? {
                out.push((rec, known && !started));
            }
        }
        Ok(out)
    }

    pub(crate) fn save_workspace_plan(&self, stream_key: &str, plan: &crate::workspace::Plan) -> Result<()> {
        storage::save_workspace(&self.db, stream_key, plan)
    }

    pub(crate) fn has_workspace_plan(&self, stream_key: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM workspaces WHERE stream_id=?1)",
            [stream_key],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn workspace_plan(&self, stream_key: &str) -> Result<Option<crate::workspace::Plan>> {
        storage::load_workspace(&self.db, stream_key)
    }

    pub(crate) fn save_publication(&self, id: CommandId, plan: &crate::publication::Plan) -> Result<()> {
        storage::save_publication(&self.db, id, plan, false)
    }

    pub(crate) fn insert_publication_if_absent(&self, id: CommandId, plan: &crate::publication::Plan) -> Result<()> {
        storage::save_publication(&self.db, id, plan, true)
    }

    pub(crate) fn has_publication(&self, id: CommandId) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM publications WHERE command_id=?1)",
            [id.to_string()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn publication(&self, id: CommandId) -> Result<Option<crate::publication::Plan>> {
        storage::load_publication_by_str(&self.db, &id.to_string())
    }

    pub(crate) fn previous_published(
        &self,
        stream: StreamId,
        epoch: u64,
        managed: bool,
    ) -> Result<Option<(crate::publication::Plan, Record)>> {
        let cid: Option<String> = self
            .db
            .query_row(
                "SELECT p.command_id FROM publications p JOIN commands c ON c.id=p.command_id
                 WHERE p.stream=?1 AND p.epoch=?2 AND p.published=1
                   AND (?3=0 OR (c.agent_role=?4
                       AND (COALESCE(c.agent_reviewed_merger,0)=1 OR COALESCE(c.agent_direct_merge,0)=1)))
                 ORDER BY p.rowid DESC LIMIT 1",
                params![stream.to_string(), epoch.to_string(), i64::from(managed), MERGER_ROLE],
                |r| r.get(0),
            )
            .optional()?;
        let Some(cid) = cid else { return Ok(None); };
        let plan = storage::load_publication_by_str(&self.db, &cid)?
            .context("Published plan missing")?;
        let rec = storage::load_record_by_str(&self.db, &cid)?
            .context("Published command record missing")?;
        Ok(Some((plan, rec)))
    }

    pub(crate) fn latest_published_for_stream(
        &self,
        stream: StreamId,
        epoch: u64,
    ) -> Result<Option<crate::publication::Plan>> {
        let cid: Option<String> = self
            .db
            .query_row(
                "SELECT command_id FROM publications WHERE stream=?1 AND epoch=?2 AND published=1
                 ORDER BY rowid DESC LIMIT 1",
                params![stream.to_string(), epoch.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        match cid {
            Some(cid) => storage::load_publication_by_str(&self.db, &cid),
            None => Ok(None),
        }
    }

    pub(crate) fn acknowledge_publication_recovery(&self, id: CommandId) -> Result<()> {
        self.db.execute(
            "UPDATE publications SET recovery_reported=1 WHERE command_id=?1",
            [id.to_string()],
        )?;
        Ok(())
    }

    pub(crate) fn publication_recovery_candidate(&self, position: usize) -> Result<Option<CommandId>> {
        const PREDICATE: &str = "FROM publications p JOIN commands c ON c.id=p.command_id
            WHERE c.reported=1
              AND c.recovery_required=0
              AND COALESCE(c.agent_defer_publication,0)=0
              AND p.recovery_reported=0
              AND c.result_agent_phase='succeeded'
              AND p.snapshot IS NOT NULL
              AND COALESCE(c.result_pub_blocked,0)=1";
        let candidates: i64 = self.db.query_row(&format!("SELECT COUNT(*) {PREDICATE}"), [], |r| r.get(0))?;
        if candidates == 0 {
            return Ok(None);
        }
        let id: String = self.db.query_row(
            &format!("SELECT p.command_id {PREDICATE} ORDER BY p.rowid LIMIT 1 OFFSET ?1"),
            [(position as u64 % candidates as u64) as i64],
            |r| r.get(0),
        )?;
        Ok(Some(id.parse()?))
    }

    pub(crate) fn review_snapshot_candidate(&self, position: usize) -> Result<Option<CommandId>> {
        let mut stmt = self.db.prepare(
            "SELECT id FROM commands
             WHERE reported=1
               AND recovery_required=0
               AND COALESCE(agent_read_only,0)=0
               AND COALESCE(agent_role,'') IN ('','implementer')
               AND result_agent_phase='succeeded'
               AND (COALESCE(result_pub_blocked,0)=1 OR COALESCE(result_pub_conflict,0)=1)
               AND NOT EXISTS(SELECT 1 FROM publications p WHERE p.command_id=commands.id AND p.recovery_reported=1)
             ORDER BY rowid DESC",
        )?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if ids.is_empty() {
            return Ok(None);
        }
        Ok(Some(ids[position % ids.len()].parse()?))
    }

    pub(crate) fn target_git_execution(&self, key: &str) -> Result<Option<crate::target_git::Execution>> {
        storage::load_target_git(&self.db, key)
    }

    pub(crate) fn save_target_git_execution(&self, key: &str, state: &crate::target_git::Execution) -> Result<()> {
        storage::save_target_git(&self.db, key, state)
    }

    pub(crate) fn input_purge_receipt(&self, request_id: RequestId) -> Result<Option<crate::input_purges::Receipt>> {
        storage::load_purge_receipt(&self.db, request_id)
    }

    pub(crate) fn save_input_purge_receipt(&self, receipt: &crate::input_purges::Receipt) -> Result<()> {
        storage::save_purge_receipt(&self.db, receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrates_v1_journal_without_losing_legacy_results_and_eliminates_all_json_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runner.db");
        let runner = RunnerId::new();
        let id = CommandId::new();
        let legacy = serde_json::json!({
            "command": {"id":id,"stream_id":StreamId::new(),"runner_id":runner,
                "ownership_epoch":1,"kind":"check_open_code","state":"accepted",
                "result":null,"created_unix_ms":1},
            "ack_request":RequestId::new(),"result_request":RequestId::new(),
            "result":{"status":"not_configured"},"reported":false
        });
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE identity(id INTEGER PRIMARY KEY,server TEXT,runner TEXT); CREATE TABLE commands(id TEXT PRIMARY KEY,data TEXT); PRAGMA user_version=1;").unwrap();
        db.execute(
            "INSERT INTO identity VALUES(1,?1,?2)",
            params!["http://localhost:7432", runner.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO commands VALUES(?1,?2)",
            params![id.to_string(), legacy.to_string()],
        )
        .unwrap();
        drop(db);
        let journal = Journal::open(&path, "http://localhost:7432", runner).unwrap();
        let outbox = journal.unreported().unwrap();
        assert_eq!(outbox.len(), 1);
        assert_eq!(outbox[0].result, Some(OpenCodeStatus::NotConfigured.into()));
        assert!(outbox[0].command.workspace_spec.is_none());
        let count: u64 = journal
            .db
            .query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
        let data_cols: i64 = journal
            .db
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('commands') WHERE name='data'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(data_cols, 0);
    }

    #[test]
    fn restart_keeps_receipts_and_results_and_rejects_payload_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runner.db");
        let runner = RunnerId::new();
        let command = RunnerCommand {
            intent_key: None,
            id: CommandId::new(),
            stream_id: StreamId::new(),
            runner_id: runner,
            ownership_epoch: 1,
            kind: CommandKind::CheckOpenCode,
            state: CommandState::Pending,
            result: None,
            created_unix_ms: 1,
            workspace_spec: None,
            agent_spec: None,
            agent_progress: None,
        };
        let journal = Journal::open(&path, "http://127.0.0.1:7432", runner).unwrap();
        assert!(Journal::open(&path, "http://127.0.0.1:7432", runner).is_err());
        let mut record = journal.receive(command.clone()).unwrap();
        record.result = Some(OpenCodeStatus::NotConfigured.into());
        journal.save(&record).unwrap();
        drop(journal);
        let journal = Journal::open(&path, "http://127.0.0.1:7432", runner).unwrap();
        let replay = journal.receive(command.clone()).unwrap();
        assert_eq!(replay.ack_request, record.ack_request);
        assert_eq!(replay.result_request, record.result_request);
        assert_eq!(journal.unreported().unwrap().len(), 1);
        let mut changed = command;
        changed.ownership_epoch = 2;
        assert!(journal.receive(changed).is_err());
        record.reported = true;
        journal.save(&record).unwrap();
        assert!(journal.unreported().unwrap().is_empty());
        drop(journal);
        assert!(Journal::open(&path, "http://127.0.0.1:7432", RunnerId::new()).is_err());
    }

    #[test]
    fn lost_accepted_write_journal_is_quarantined_durably_but_lost_ack_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runner.db");
        let runner = RunnerId::new();
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": runner,
            "ownership_epoch": 1, "kind": "run_agent", "state": "pending", "created_unix_ms": 1
        }))
        .unwrap();
        let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
        let original = journal.receive(command.clone()).unwrap();
        assert!(!original.recovery_required);
        command.state = CommandState::Accepted;
        let replay = journal.receive(command.clone()).unwrap();
        assert!(!replay.recovery_required);
        assert_eq!(replay.ack_request, original.ack_request);
        command.id = CommandId::new();
        assert!(journal.receive(command.clone()).unwrap().recovery_required);
        drop(journal);
        let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
        assert!(journal.receive(command.clone()).unwrap().recovery_required);
        command.id = CommandId::new();
        command.kind = CommandKind::PrepareWorkspace;
        assert!(journal.receive(command.clone()).unwrap().recovery_required);
        command.id = CommandId::new();
        command.kind = CommandKind::CheckOpenCode;
        assert!(!journal.receive(command).unwrap().recovery_required);
    }
}
