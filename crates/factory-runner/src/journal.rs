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

pub(crate) const SCHEMA_VERSION: u32 = 41;

mod schema;
mod storage;
mod checkpoints;
mod repositories;
mod operations;
mod observations;
mod executions;
mod outcomes;
mod review_evidence;
mod predicates;
mod records;
mod historical;
mod command_inputs;
#[cfg(windows)]
pub(crate) mod relocate;
mod question_receipts;
mod archive_outbox;
pub(crate) mod chat_sync;
pub(crate) mod statistics;
pub(crate) mod conversation_archive;
#[cfg(test)]
#[path = "../tests/unit/journal/relational_tests.rs"]
mod relational_tests;
#[cfg(test)]
#[path = "../tests/unit/journal/schema_tests.rs"]
mod schema_tests;
#[cfg(test)]
#[path = "../tests/unit/journal/harnesses_tests.rs"]
mod harnesses_tests;
#[cfg(test)]
#[path = "../tests/unit/journal/observations_tests.rs"]
mod observations_tests;
#[cfg(test)]
#[path = "../tests/unit/journal/operations_tests.rs"]
mod operations_tests;
#[cfg(test)]
#[path = "../tests/unit/journal/repositories_tests.rs"]
mod repositories_tests;
#[cfg(test)]
#[path = "../tests/unit/journal/checkpoints_tests.rs"]
mod checkpoints_tests;
#[cfg(test)]
#[path = "../tests/unit/journal/atomicity_tests.rs"]
mod atomicity_tests;

pub struct Journal {
    pub(crate) db: Connection,
    path: std::path::PathBuf,
    lock: Arc<JournalLock>,
    work_claims: Arc<Mutex<std::collections::BTreeSet<WorkKey>>>,
    claims_changed: Arc<tokio::sync::Notify>,
    writes: Arc<Mutex<()>>,
    changed: Arc<tokio::sync::Notify>,
    pub(crate) checkout_events: chat_sync::CheckoutEvents,
    pub(crate) live_receipts: crate::archive::LiveReceipts,
    pub(crate) excerpt_receipts: crate::archive::LiveReceipts,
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
        drop(active);
        self.journal.claims_changed.notify_waiters();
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

    pub(crate) fn stream_is_claimed(&self,stream:StreamId)->bool {
        self.work_claims.lock().unwrap().contains(&WorkKey::Stream(stream))
    }

    pub(crate) async fn wait_for_stream_release(&self,streams:&std::collections::BTreeSet<StreamId>) {
        loop {
            let changed=self.claims_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if streams.iter().any(|id|!self.work_claims.lock().unwrap().contains(&WorkKey::Stream(*id))) {return;}
            changed.await;
        }
    }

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
        // Inspect existing files read-only, before even creating a lock sidecar.
        // An unsupported journal must remain byte-for-byte unchanged.
        if path.exists() {
            let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            predicates::register(&db)?;
            schema::validate(&db, server, runner)?;
        }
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
        // Recheck under the process lock before WAL or any persistent mutation.
        let version = schema::validate(&db, server, runner)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")?;
        let tx = db.transaction()?;
        schema::install(&tx, version, server, runner)?;
        let json_artifacts: i64 = tx.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE sql IS NOT NULL AND sql LIKE '%json_%'",
            [],
            |r| r.get(0),
        )?;
        ensure!(json_artifacts == 0, "runner journal schema must not contain JSON checks or projections");
        tx.commit()?;
        Ok(Self { db, path: path.canonicalize()?, lock: Arc::new(JournalLock(lock)), work_claims: Default::default(), claims_changed:Default::default(), writes: Default::default(),changed:Default::default(),checkout_events:Default::default(),
            live_receipts:Default::default(),excerpt_receipts:Default::default() })
    }

    /// A separate SQLite connection on the maintenance thread; share the
    /// process lock and stream claims, not a non-Sync rusqlite connection.
    pub(crate) fn maintenance_lane(&self) -> Result<Self> {
        let db = Connection::open(&self.path)?;
        predicates::register(&db)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")?;
        Ok(Self { db, path: self.path.clone(), lock: self.lock.clone(), work_claims: self.work_claims.clone(), claims_changed:self.claims_changed.clone(), writes: self.writes.clone(),changed:self.changed.clone(),checkout_events:self.checkout_events.clone(),
            live_receipts:self.live_receipts.clone(),excerpt_receipts:self.excerpt_receipts.clone() })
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
        let completed=self.write(|tx| {
            let completed=factory_protocol::directs::is_chat(&record.command)
                && matches!(&record.result,Some(CommandOutput::Agent{agent}) if matches!(agent.phase,
                    AgentPhase::Succeeded|AgentPhase::Failed|AgentPhase::Interrupted))
                && !tx.query_row("SELECT EXISTS(SELECT 1 FROM command_agent_results
                    WHERE command_id=?1 AND source='local' AND phase IN ('succeeded','failed','interrupted'))",
                    [record.command.id.to_string()],|r|r.get::<_,bool>(0))?;
            statistics::boundary_changed(tx,record)?;
            storage::save_record_in(tx, record, true)?;
            statistics::enqueue(tx,record)?;
            Ok(completed)
        })?;
        if completed {self.checkout_events.completed(record);}
        Ok(())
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
        self.write(|tx| {
            let previous=storage::load_publication_by_str(tx,&id.to_string())?;
            let changed=previous.as_ref().is_none_or(|old|
                (&old.repository,&old.snapshot,&old.commit,old.published)
                    !=(&plan.repository,&plan.snapshot,&plan.commit,plan.published));
            storage::save_publication(tx,id,plan,false)?;
            if changed {statistics::publication_changed(tx,id)?;}
            Ok(())
        })
    }

    pub(crate) fn insert_publication_if_absent(&self, id: CommandId, plan: &crate::publication::Plan) -> Result<()> {
        self.write(|tx|storage::save_publication(tx,id,plan,true))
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
#[path = "../tests/unit/journal/tests.rs"]
mod tests;
