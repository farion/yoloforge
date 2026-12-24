use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

pub(crate) const SCHEMA_VERSION: u32 = 37;

mod storage;
mod checkpoints;
mod repositories;
mod operations;
mod observations;
mod harnesses;
mod executions;
mod outcomes;
mod review_evidence;
mod predicates;
mod records;
mod command_inputs;
mod question_receipts;
mod archive_outbox;
pub(crate) mod statistics;
pub(crate) mod conversation_archive;
mod plan_bindings;
#[cfg(test)]
mod relational_tests;
#[cfg(test)]
pub(crate) mod legacy_fixtures_tests;
#[cfg(test)]
mod harnesses_tests;
#[cfg(test)]
mod observations_tests;
#[cfg(test)]
mod operations_tests;
#[cfg(test)]
mod repositories_tests;
#[cfg(test)]
mod checkpoints_tests;
#[cfg(test)]
mod atomicity_tests;

#[cfg(test)]
pub(crate) fn remove_harness_schema_for_test(db:&Connection) {
    db.execute_batch("DROP TABLE workspace_harness_instructions; DROP TABLE git_harness_instructions;").unwrap();
    for table in ["workspaces","target_git_executions"] {
        for column in ["harness_instructions_present","harness_mcp_present","harness_servers_present"] {
            db.execute_batch(&format!("ALTER TABLE {table} DROP COLUMN {column}")).unwrap();
        }
    }
}

pub struct Journal {
    pub(crate) db: Connection,
    path: std::path::PathBuf,
    lock: Arc<JournalLock>,
    work_claims: Arc<Mutex<std::collections::BTreeSet<WorkKey>>>,
    writes: Arc<Mutex<()>>,
    changed: Arc<tokio::sync::Notify>,
}

struct JournalLock(File);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum WorkKey { Stream(StreamId), Session(CommandId), Archive(CommandId), Interrupt(CommandId) }

pub(crate) struct WorkClaim<'a> {
    journal: &'a Journal,
    keys: Vec<WorkKey>,
}

impl Drop for WorkClaim<'_> {
    fn drop(&mut self) {
        let mut active = self.journal.work_claims.lock().unwrap();
        for key in &self.keys { active.remove(key); }
    }
}

impl Journal {
    // Serialize only local writes, never whole jobs or external I/O. Deferred
    // read-then-write transactions cannot wait for a competing WAL writer:
    // SQLite returns BUSY/BUSY_SNAPSHOT on promotion even with busy_timeout.
    fn write<T>(&self, save: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let _writer = self.write_guard()?;
        let before=self.db.total_changes();
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let value = save(&tx)?;
        tx.commit()?;
        if self.db.total_changes()!=before {self.changed.notify_waiters();}
        Ok(value)
    }

    pub(crate) fn changed(&self)->Arc<tokio::sync::Notify> {self.changed.clone()}

    pub(crate) fn write_guard(&self) -> Result<std::sync::MutexGuard<'_, ()>> {
        self.writes.lock().map_err(|_| anyhow::anyhow!("Runner journal writer panicked"))
    }

    /// Pin before dispatch, but keep failed delivery retryable for this turn only.
    pub(crate) fn pin_session_interrupt(&self, command: CommandId, request: RequestId, busy: Option<f64>) -> Result<Option<f64>> {
        self.write(|tx| {
            tx.execute("INSERT OR IGNORE INTO session_interrupt_attempts(request_id,command_id,turn_busy) VALUES(?1,?2,?3)",
                params![request.to_string(), command.to_string(), busy])?;
            Ok(tx.query_row("SELECT turn_busy FROM session_interrupt_attempts WHERE request_id=?1 AND command_id=?2",
                params![request.to_string(), command.to_string()], |row| row.get(0))?)
        })
    }

    pub(crate) fn cancel_initial_prompt(&self, command: CommandId) -> Result<()> {
        self.write(|tx| {
            tx.execute("INSERT OR IGNORE INTO cancelled_initial_prompts(command_id) VALUES(?1)", [command.to_string()])?;
            Ok(())
        })
    }

    pub(crate) fn initial_prompt_cancelled(&self, command: CommandId) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM cancelled_initial_prompts WHERE command_id=?1)",
            [command.to_string()], |row| row.get(0))?)
    }

    pub(crate) fn session_interrupt_generation(&self, command: CommandId) -> Result<u64> {
        Ok(self.db.query_row("SELECT COUNT(*) FROM session_interrupt_attempts WHERE command_id=?1",
            [command.to_string()], |row|row.get(0))?)
    }

    // Inbox and maintenance share a journal. Only jobs touching the same
    // stream/session exclude each other; never wait behind unrelated I/O.
    pub(crate) fn claim(&self, stream: Option<StreamId>, root: CommandId) -> Option<WorkClaim<'_>> {
        let keys: Vec<_> = stream.map(WorkKey::Stream).into_iter().chain([WorkKey::Session(root)]).collect();
        let mut active = self.work_claims.lock().unwrap();
        if keys.iter().any(|key| active.contains(key)) { return None; }
        active.extend(keys.iter().copied());
        Some(WorkClaim { journal: self, keys })
    }

    pub(crate) fn claim_interrupt(&self, command: CommandId) -> Option<WorkClaim<'_>> {
        let key = WorkKey::Interrupt(command);
        let mut active = self.work_claims.lock().unwrap();
        if !active.insert(key) { return None; }
        Some(WorkClaim { journal: self, keys: vec![key] })
    }

    pub(crate) fn claim_command(&self, command: &RunnerCommand) -> Option<WorkClaim<'_>> {
        let mut claim = self.claim(Some(command.stream_id), command.session_root())?;
        let key = WorkKey::Archive(command.id);
        let mut active = self.work_claims.lock().unwrap();
        if !active.insert(key) { return None; }
        claim.keys.push(key);
        Some(claim)
    }

    /// Immutable archive delivery never owns the live OpenCode session.
    pub(crate) fn claim_archive(&self, id: CommandId) -> Option<WorkClaim<'_>> {
        let key = WorkKey::Archive(id);
        let mut active = self.work_claims.lock().unwrap();
        if !active.insert(key) { return None; }
        Some(WorkClaim { journal: self, keys: vec![key] })
    }

    pub(crate) fn claim_record(&self, id: CommandId) -> Result<Option<WorkClaim<'_>>> {
        Ok(self.record(id)?.and_then(|record| self.claim_command(&record.command)))
    }
}
pub(crate) struct TargetGitEvidence {
    pub id: CommandId,
    pub spec: Option<WorkspaceSpec>,
    pub result: Option<CommandOutput>,
    pub recovery_required: bool,
    pub explicitly_unstarted: bool,
}
impl Drop for JournalLock {
    fn drop(&mut self) {
        // Explicit unlock also releases the lock if a concurrent fork briefly
        // inherited the descriptor before close-on-exec. Closing alone can keep
        // the lock alive until that child reaches exec.
        let _ = fs2::FileExt::unlock(&self.0);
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
        predicates::register(&db)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")?;
        let tx = db.transaction()?;
        let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version <= SCHEMA_VERSION, "runner journal schema is too new");
        if version == 0 {
            tx.execute_batch(storage::SCHEMA_DDL)?;
            tx.execute_batch(harnesses::DDL)?;
            tx.execute(
                "INSERT INTO identity VALUES(1,?1,?2)",
                params![server.trim_end_matches('/'), runner.to_string()],
            )?;
            tx.execute_batch(checkpoints::DDL)?;
            tx.execute_batch(repositories::DDL)?;
            tx.execute_batch("PRAGMA user_version=18;")?;
        } else if version < 12 {
            storage::migrate_v12(&tx)?;
            checkpoints::migrate(&tx)?;
        } else if version == 12 {
            checkpoints::migrate(&tx)?;
        }
        if version > 0 && version < 14 {
            repositories::migrate(&tx)?;
        }
        let hosting_locks = if version < 15 {
            let locks = crate::hosting::receipts::migrate(&tx, path)?;
            tx.execute_batch("PRAGMA user_version=15;")?;
            locks
        } else { Vec::new() };
        if version < 16 {
            operations::migrate(&tx)?;
        }
        if version < 17 {
            observations::migrate(&tx)?;
        }
        if (12..18).contains(&version) {
            tx.execute_batch(harnesses::DDL)?;
        }
        if version < 18 {tx.execute_batch("PRAGMA user_version=18")?;}
        if version < 19 {records::migrate(&tx)?;}
        if version == 19 {tx.execute_batch(executions::LEGACY_PRESENCE_DDL)?;}
        if version < 20 {tx.execute_batch(include_str!("journal/records_finalize20.sql"))?;}
        if version < 28 {
            archive_outbox::migrate_generic_storage(&tx)?;
            tx.execute_batch("PRAGMA user_version=28")?;
        }
        if version < 29 {
            archive_outbox::migrate_native_payload(&tx)?;
            tx.execute_batch("PRAGMA user_version=29")?;
        }
        if version < 30 {
            tx.execute_batch("CREATE TABLE failed_inbox_cancellations(
                command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE);
                PRAGMA user_version=30")?;
        }
        if version < 31 {
            tx.execute_batch("CREATE TABLE session_interrupt_attempts(
                request_id TEXT PRIMARY KEY,
                command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE);
                PRAGMA user_version=31")?;
        }
        if version < 32 {
            // Legacy attempts have no turn fence and must never be replayed.
            tx.execute_batch("ALTER TABLE session_interrupt_attempts ADD COLUMN turn_busy REAL;
                PRAGMA user_version=32")?;
        }
        if version < 33 {
            tx.execute_batch("CREATE TABLE cancelled_initial_prompts(
                command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE);
                PRAGMA user_version=33")?;
        }
        if version < 34 {
            tx.execute_batch(statistics::DDL)?;
            // Existing executions are queued below by normal record saves;
            // no transcript export or Git operation belongs in this migration.
            tx.execute_batch("PRAGMA user_version=34")?;
        }
        if version < 35 {
            statistics::migrate_unsigned(&tx)?;
            tx.execute_batch("PRAGMA user_version=35")?;
        }
        if version < 36 {
            archive_outbox::migrate_metadata_payload(&tx)?;
            tx.execute_batch("PRAGMA user_version=36")?;
        }
        if version < 37 {
            tx.execute_batch(statistics::MEASUREMENTS_DDL)?;
            tx.execute_batch("PRAGMA user_version=37")?;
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
        drop(hosting_locks);
        Ok(Self { db, path: path.canonicalize()?, lock: Arc::new(JournalLock(lock)), work_claims: Default::default(), writes: Default::default(),changed:Default::default() })
    }

    /// A separate SQLite connection on the maintenance thread; share the
    /// process lock and stream claims, not a non-Sync rusqlite connection.
    pub(crate) fn maintenance_lane(&self) -> Result<Self> {
        let db = Connection::open(&self.path)?;
        predicates::register(&db)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")?;
        Ok(Self { db, path: self.path.clone(), lock: self.lock.clone(), work_claims: self.work_claims.clone(), writes: self.writes.clone(),changed:self.changed.clone() })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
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

    pub(crate) fn preview_workspace(path: &Path, id: CommandId, runner: RunnerId) -> Result<String> {
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok(db.query_row(
            "SELECT e.workspace_path FROM agent_executions e JOIN commands c ON c.id=e.command_id
             WHERE c.id=?1 AND c.runner_id=?2",
            params![id.to_string(), runner.to_string()], |row| row.get(0),
        )?)
    }

    pub fn save(&self, record: &Record) -> Result<()> {
        self.write(|tx| {
            storage::save_record_in(tx, record, true)?;
            statistics::enqueue(tx,record)
        })
    }

    pub(crate) fn failed_inbox_cancellation_requested(&self, id: CommandId) -> Result<bool> {
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM failed_inbox_cancellations WHERE command_id=?1)",
            [id.to_string()], |row| row.get(0))?)
    }

    pub(crate) fn request_failed_inbox_cancellation(&self, id: CommandId) -> Result<()> {
        let _writer = self.write_guard()?;
        self.db.execute("INSERT INTO failed_inbox_cancellations(command_id) VALUES(?1) ON CONFLICT DO NOTHING",
            [id.to_string()])?;
        Ok(())
    }

    pub(crate) fn clear_failed_inbox_cancellation(&self, id: CommandId) -> Result<()> {
        let _writer = self.write_guard()?;
        self.db.execute("DELETE FROM failed_inbox_cancellations WHERE command_id=?1", [id.to_string()])?;
        Ok(())
    }

    pub(crate) fn repository_binding(db: &Connection, directory: &Path) -> Result<Option<crate::managed::Plan>> {
        repositories::binding(db, directory)
    }

    pub(crate) fn bind_repository(&self, record: &Record) -> Result<()> {
        self.write(|tx| {
            storage::save_record_in(tx, record, true)?;
            repositories::bind(tx, record)
        })
    }

    pub fn input_source(&self, workspace: &Path, after: Option<CommandId>) -> Result<Option<Record>> {
        let path = workspace.to_str().context("Non-UTF8 input workspace")?;
        let id=self.db.query_row("SELECT c.id FROM agent_executions e JOIN commands c ON c.id=e.command_id
            WHERE e.workspace_path=?1 AND c.inputs_purged=0 AND c.id>?2 ORDER BY c.id LIMIT 1",
            params![path,after.map(|v|v.to_string()).unwrap_or_default()],|r|r.get::<_,String>(0)).optional()?;
        id.map(|id|storage::load_record_by_str(&self.db,&id)).transpose().map(Option::flatten)
    }

    /// A chat only references files from its own native session. Filter before
    /// decoding records: unrelated prompts, images and archives can be large.
    pub(crate) fn session_input_source(&self, workspace: &Path, root: CommandId,
        after: Option<CommandId>) -> Result<Option<Record>> {
        let path = workspace.to_str().context("Non-UTF8 input workspace")?;
        let id = self.db.query_row("SELECT c.id FROM commands c
            JOIN command_inputs i ON i.command_id=c.id
            JOIN agent_executions e ON e.command_id=c.id
            WHERE c.stream_id=(SELECT stream_id FROM commands WHERE id=?1)
              AND (c.id=?1 OR i.agent_continuation_root=?1)
              AND e.workspace_path=?2 AND e.prompt_attempted=1 AND c.inputs_purged=0 AND c.id>?3
              AND (EXISTS(SELECT 1 FROM command_agent_attachments f WHERE f.command_id=c.id AND f.kind='file')
                OR EXISTS(SELECT 1 FROM agent_input_batches b WHERE b.command_id=c.id))
            ORDER BY c.id LIMIT 1",
            params![root.to_string(),path,after.map(|id|id.to_string()).unwrap_or_default()],
            |r|r.get::<_,String>(0)).optional()?;
        id.map(|id|storage::load_record_by_str(&self.db,&id)).transpose().map(Option::flatten)
    }

    pub fn has_live_input_neighbor(&self, workspace:&Path, exclude:CommandId)->Result<bool> {
        let path=workspace.to_str().context("Non-UTF8 input workspace")?;
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM agent_executions e JOIN commands c ON c.id=e.command_id
            WHERE e.workspace_path=?1 AND c.id<>?2 AND c.inputs_purged=0
            AND (c.reported=0 OR NOT EXISTS(SELECT 1 FROM command_outcomes o WHERE o.command_id=c.id AND o.source='local')))",
            params![path,exclude.to_string()],|r|r.get(0))?)
    }

    pub fn input_cleanup_candidate(&self, now: u64) -> Result<Option<Record>> {
        let id: Option<String> = self
            .db
            .query_row(
                "SELECT c.id FROM agent_executions e JOIN commands c ON c.id=e.command_id
                  JOIN command_outcomes o ON o.command_id=c.id AND o.source='local'
                  JOIN archive_cursors a ON a.command_id=c.id
                  WHERE c.reported=1 AND (a.finished=1 OR e.prompt_attempted=0)
                  AND e.inputs_cleaned=0 AND e.input_prompt IS NOT NULL
                  AND (EXISTS(SELECT 1 FROM command_agent_attachments f WHERE f.command_id=c.id AND f.kind='file')
                    OR EXISTS(SELECT 1 FROM agent_input_batches b WHERE b.command_id=c.id))
                  AND e.input_cleanup_after_ms<=?1
                  ORDER BY e.input_cleanup_after_ms,c.rowid,c.id LIMIT 1",
                [executions::unsigned(now)],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            Some(id) => storage::load_record_by_str(&self.db, &id),
            None => Ok(None),
        }
    }

    pub(crate) fn input_cleanup_deadline(&self)->Result<Option<u64>> {
        Ok(self.db.query_row("SELECT min(e.input_cleanup_after_ms) FROM agent_executions e
            JOIN commands c ON c.id=e.command_id
            JOIN command_outcomes o ON o.command_id=c.id AND o.source='local'
            JOIN archive_cursors a ON a.command_id=c.id
            WHERE c.reported=1 AND (a.finished=1 OR e.prompt_attempted=0)
              AND e.inputs_cleaned=0 AND e.input_prompt IS NOT NULL
              AND (EXISTS(SELECT 1 FROM command_agent_attachments f WHERE f.command_id=c.id AND f.kind='file')
                OR EXISTS(SELECT 1 FROM agent_input_batches b WHERE b.command_id=c.id))",
            [],|r|r.get::<_,Option<String>>(0))?.map(|due|due.parse::<u64>()).transpose()?)
    }

    /// One metadata-only outbox page. The caller opens a command only when it
    /// actually reports it; attachment/native detail never travels in this list.
    pub fn unreported(&self) -> Result<Vec<CommandId>> {
        let mut stmt = self
            .db
            .prepare("SELECT c.id FROM commands c JOIN command_outcomes o ON o.command_id=c.id AND o.source='local'
                WHERE c.reported=0 ORDER BY c.rowid,c.id LIMIT 32")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter().map(|id|id.parse().map_err(Into::into)).collect()
    }

    pub fn archive_backfill(&self, now: u64) -> Result<Option<Record>> {
        let bound = executions::unsigned(now);
        let id: Option<String> = self
            .db
            .query_row(
                "SELECT c.id FROM archive_cursors a JOIN commands c ON c.id=a.command_id
                  JOIN agent_executions e ON e.command_id=c.id
                  JOIN command_inputs i ON i.command_id=c.id
                  JOIN command_outcomes o ON o.command_id=c.id AND o.source='local'
                  WHERE c.reported=1 AND c.kind='run_agent' AND c.inputs_purged=0
                  AND NOT EXISTS(SELECT 1 FROM command_agent_results lost
                    WHERE lost.command_id=c.id AND lost.source='local'
                      AND lost.phase='failed' AND lost.summary=?2
                      AND NOT EXISTS(SELECT 1 FROM archive_outbox b WHERE b.command_id=c.id AND b.batch_present=1)
                      AND NOT EXISTS(SELECT 1 FROM archive_blobs b WHERE b.command_id=c.id AND b.received<b.bytes))
                  AND (a.finished=0 OR a.supplement_scan_complete=0
                    OR EXISTS(SELECT 1 FROM archive_blobs b WHERE b.command_id=c.id AND b.received<b.bytes))
                  AND a.retry_after_ms<=?1
                   ORDER BY CASE WHEN a.finished=0 AND a.final_scan=0
                       AND i.agent_role='direct' AND e.prompt_attempted=1 THEN -1
                       WHEN a.finished=0
                      AND (COALESCE(i.agent_discussion,0)=1 OR e.prompt_attempted=0)
                      THEN 0 ELSE 1 END,
                      a.retry_after_ms,c.rowid,c.id LIMIT 1",
                params![bound, WORKER_SESSION_LOST],
                |r| r.get(0),
            )
            .optional()?;
        let id = match id {
            Some(id) => Some(id),
            None => self
                .db
                .query_row(
                    "SELECT c.id FROM archive_cursors a JOIN commands c ON c.id=a.command_id
                      JOIN agent_executions e ON e.command_id=c.id
                      JOIN command_inputs i ON i.command_id=c.id
                      JOIN command_outcomes o ON o.command_id=c.id AND o.source='local'
                      WHERE c.reported=1 AND c.kind='run_agent' AND c.inputs_purged=0
                      AND e.prompt_attempted=1 AND a.finished=1 AND a.native_archived=0
                      AND i.agent_read_only=1
                      AND i.agent_role IN ('orchestrator','orchestrator-question','orchestrator-memory','supervisor','memorizer')
                      AND a.retry_after_ms<=?1
                      ORDER BY a.retry_after_ms,c.rowid,c.id LIMIT 1",
                    [&bound],
                    |r| r.get(0),
                )
                .optional()?,
        };
        match id {
            Some(id) => storage::load_record_by_str(&self.db, &id),
            None => Ok(None),
        }
    }

    pub(crate) fn prior_target_git_record(
        &self,
        exclude: CommandId,
        stream: StreamId,
        epoch: u64,
        after: Option<CommandId>,
    ) -> Result<Option<TargetGitEvidence>> {
        let tx=self.db.unchecked_transaction()?;
        let next=tx.query_row(
            "SELECT c.id,c.target_git_started,c.target_git_started_known,c.recovery_required,i.workspace_spec_id
              FROM commands c JOIN command_inputs i ON i.command_id=c.id
              WHERE c.id<>?1 AND c.stream_id=?2 AND c.ownership_epoch=?3 AND c.kind='target_git'
              AND c.id>?4 ORDER BY c.id LIMIT 1",
            params![exclude.to_string(),stream.to_string(),epoch as i64,after.map(|v|v.to_string()).unwrap_or_default()],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,r.get::<_,bool>(2)?,r.get::<_,bool>(3)?,r.get::<_,Option<String>>(4)?))).optional()?;
        let result=if let Some((id,started,known,recovery_required,spec_id))=next {
            let id=id.parse()?;
            Some(TargetGitEvidence{id,recovery_required,explicitly_unstarted:known && !started,
                spec:spec_id.map(|key|command_inputs::load_workspace_spec(&tx,&key)).transpose()?.flatten(),
                result:outcomes::load(&tx,id,"local")?})
        }else{None};
        tx.commit()?;
        Ok(result)
    }

    pub(crate) fn save_workspace_plan(&self, stream_key: &str, plan: &crate::workspace::Plan) -> Result<()> {
        self.write(|tx| storage::save_workspace(tx, stream_key, plan))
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

    pub(crate) fn retire_workspace_plan(&self, stream_key: &str, path: &std::path::Path) -> Result<()> {
        self.write(|tx| {
            tx.execute("UPDATE workspaces SET ready=0 WHERE stream_id=?1 AND path=?2",
                params![stream_key,path.to_str().context("Non-UTF8 Intent worktree path")?])?;
            Ok(())
        })
    }

    pub(crate) fn save_publication(&self, id: CommandId, plan: &crate::publication::Plan) -> Result<()> {
        let _writer = self.write_guard()?;
        storage::save_publication(&self.db, id, plan, false)
    }

    pub(crate) fn insert_publication_if_absent(&self, id: CommandId, plan: &crate::publication::Plan) -> Result<()> {
        let _writer = self.write_guard()?;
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
        let sql=if managed {
            "SELECT p.command_id FROM publications p
                JOIN command_inputs a INDEXED BY command_inputs_merger_policy ON a.command_id=p.command_id
                WHERE p.stream=?1 AND p.epoch=?2 AND p.published=1
                AND runner_merger_publication_eligible(a.agent_role,a.agent_prompt)=1
                ORDER BY p.rowid DESC,p.command_id DESC LIMIT 1"
        }else{
            "SELECT p.command_id FROM publications p WHERE p.stream=?1 AND p.epoch=?2 AND p.published=1
                ORDER BY p.rowid DESC,p.command_id DESC LIMIT 1"
        };
        let cid: Option<String> = self
            .db
            .query_row(
                sql,
                params![stream.to_string(), epoch.to_string()],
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
        let _writer = self.write_guard()?;
        self.db.execute(
            "UPDATE publications SET recovery_reported=1 WHERE command_id=?1",
            [id.to_string()],
        )?;
        Ok(())
    }

    pub(crate) fn publication_recovery_candidate(&self, position: usize) -> Result<Option<CommandId>> {
        const PREDICATE: &str = "FROM publications p JOIN commands c ON c.id=p.command_id
            JOIN command_inputs a ON a.command_id=c.id
            JOIN command_agent_results r INDEXED BY command_agent_result_recovery ON r.command_id=c.id
            WHERE c.reported=1
               AND c.recovery_required=0
               AND COALESCE(a.agent_defer_publication,0)=0
               AND p.recovery_reported=0
               AND r.source='local' AND r.phase='succeeded'
               AND p.snapshot IS NOT NULL
               AND runner_publication_blocked(r.summary)=1";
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
        const PREDICATE:&str="FROM commands c JOIN command_inputs a ON a.command_id=c.id
            JOIN command_agent_results r INDEXED BY command_agent_result_recovery ON r.command_id=c.id
            WHERE c.reported=1 AND c.recovery_required=0
            AND COALESCE(a.agent_read_only,0)=0 AND COALESCE(a.agent_role,'') IN ('','implementer')
            AND r.source='local' AND r.phase='succeeded' AND runner_publication_blocked(r.summary)=1
            AND NOT EXISTS(SELECT 1 FROM publications p WHERE p.command_id=c.id AND p.recovery_reported=1)";
        let count:i64=self.db.query_row(&format!("SELECT COUNT(*) {PREDICATE}"),[],|r|r.get(0))?;
        if count==0{return Ok(None)}
        let id:String=self.db.query_row(&format!("SELECT c.id {PREDICATE} ORDER BY c.rowid DESC,c.id DESC LIMIT 1 OFFSET ?1"),
            [(position as u64%count as u64) as i64],|r|r.get(0))?;
        Ok(Some(id.parse()?))
    }

    pub(crate) fn target_git_execution(&self, key: &str) -> Result<Option<crate::target_git::Execution>> {
        storage::load_target_git(&self.db, key)
    }

    pub(crate) fn save_target_git_execution(&self, key: &str, state: &crate::target_git::Execution) -> Result<()> {
        self.write(|tx| storage::save_target_git(tx, key, state))
    }

    pub(crate) fn input_purge_receipt(&self, request_id: RequestId) -> Result<Option<crate::input_purges::Receipt>> {
        storage::load_purge_receipt(&self.db, request_id)
    }

    pub(crate) fn save_input_purge_receipt(&self, receipt: &crate::input_purges::Receipt) -> Result<()> {
        self.write(|tx| storage::save_purge_receipt(tx, receipt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn journal_wakes_other_lanes_only_after_a_changed_transaction_commits() {
        let temp=tempfile::tempdir().unwrap();
        let runner=RunnerId::new();
        let journal=Journal::open(&temp.path().join("journal"),"http://127.0.0.1:7432",runner).unwrap();
        let command=RunnerCommand {
            intent_key:None,id:CommandId::new(),stream_id:StreamId::new(),runner_id:runner,
            ownership_epoch:1,kind:CommandKind::CheckOpenCode,state:CommandState::Pending,
            result:None,created_unix_ms:1,workspace_spec:None,agent_spec:None,agent_progress:None,
        };
        journal.receive(command.clone()).unwrap();
        let writer=journal.maintenance_lane().unwrap();
        let channel=journal.changed();
        let changed=channel.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        writer.write(|tx| {
            tx.execute("UPDATE commands SET reported=1 WHERE id=?1",[command.id.to_string()])?;
            Ok(())
        }).unwrap();
        tokio::time::timeout(Duration::from_millis(50),&mut changed).await.unwrap();
        assert!(journal.record(command.id).unwrap().unwrap().reported);
        let unchanged=channel.notified();
        tokio::pin!(unchanged);
        unchanged.as_mut().enable();
        writer.write(|_|Ok(())).unwrap();
        assert!(writer.write::<()>(|tx| {
            tx.execute("UPDATE commands SET reported=0 WHERE id=?1",[command.id.to_string()])?;
            anyhow::bail!("Rollback must not publish work");
        }).is_err());
        assert!(tokio::time::timeout(Duration::from_millis(20),&mut unchanged).await.is_err());
        assert!(journal.record(command.id).unwrap().unwrap().reported);
    }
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
        let record=journal.record(outbox[0]).unwrap().unwrap();
        assert_eq!(record.result, Some(OpenCodeStatus::NotConfigured.into()));
        assert!(record.command.workspace_spec.is_none());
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
