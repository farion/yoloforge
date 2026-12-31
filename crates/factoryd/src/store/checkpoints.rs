use super::*;

fn snapshot_receipt(
    previous: Option<(String, u64, Option<String>)>,
    snapshot: Option<&str>,
) -> Result<Option<BundleReceipt>> {
    previous
        .map(|(sha256, bytes, saved_snapshot)| {
            if saved_snapshot.as_deref() != snapshot {
                return Err(StoreError::WorkConflict);
            }
            Ok(BundleReceipt { sha256, bytes })
        })
        .transpose()
}

#[cfg(test)]
#[path = "../../tests/unit/store/checkpoints/receipt_tests.rs"]
mod receipt_tests;

pub(super) fn load(tx: &Transaction<'_>, id: CommandId) -> Result<Option<CheckpointSpec>> {
    super::checkpoint_storage::load(tx, id)
}
pub(super) fn create(
    tx: &Transaction<'_>,
    cmd: &RunnerCommand,
    owner: &Workstream,
    project_result: Option<ProjectCheckpointOrigin>,
) -> Result<()> {
    let prepared: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND state='succeeded'
        AND kind='prepare_workspace' AND ownership_epoch=$2)",
        params![owner.id.to_string(), owner.ownership_epoch],
        |r| r.get(0),
    )?;
    if !prepared {
        return Err(StoreError::WorkConflict);
    }
    // This proof check needs IDs, state and pinned runtime identities only.
    // Do not load historical prompts, attachments or complete result documents.
    let mut stmt=tx.prepare("SELECT c.id,c.state,
        (a.command_id IS NOT NULL AND NOT a.read_only AND a.continuation_root IS NULL) AS eligible_completed,
        COALESCE(t.state='stopped',false) AS stopped,t.proof_container,t.proof_started_at,
        t.proof_daemon,t.proof_observed_ms::text AS proof_observed_ms,
        b.container_id AS bound_container,b.started_at AS bound_started_at,b.daemon_id AS bound_daemon
        FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN runtime_terminations t ON t.command_id=c.id LEFT JOIN runtime_bindings b ON b.command_id=c.id
        WHERE c.stream_id=$1 AND c.kind='run_agent' AND c.ownership_epoch=$2 ORDER BY c.rowid NULLS FIRST,c.id")?;
    let commands = stmt
        .query_map(
            params![owner.id.to_string(), owner.ownership_epoch],
            |row| {
                let proof = row
                    .get::<_, Option<String>>("proof_container")?
                    .map(|container| {
                        Ok::<_, pg::Error>(RemovalProof {
                            runtime: RuntimeRef {
                                container_id: container,
                                started_at: row.get("proof_started_at")?,
                            },
                            daemon_id: row.get("proof_daemon")?,
                            observed_unix_ms: row
                                .get::<_, String>("proof_observed_ms")?
                                .parse()
                                .map_err(|_| pg::Error::Conversion)?,
                        })
                    })
                    .transpose()?;
                let bound = row
                    .get::<_, Option<String>>("bound_container")?
                    .map(|container| {
                        Ok::<_, pg::Error>((
                            RuntimeRef {
                                container_id: container,
                                started_at: row.get("bound_started_at")?,
                            },
                            row.get::<_, String>("bound_daemon")?,
                        ))
                    })
                    .transpose()?;
                Ok((
                    row.get::<_, String>("id")?
                        .parse::<CommandId>()
                        .map_err(|_| pg::Error::Conversion)?,
                    row.get::<_, String>("state")?,
                    row.get::<_, bool>("eligible_completed")?,
                    row.get::<_, bool>("stopped")?,
                    proof,
                    bound,
                ))
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut proofs = Vec::new();
    for (_, _, _, stopped, proof, _) in &commands {
        if *stopped {
            let proof = proof.as_ref().ok_or(StoreError::WorkConflict)?;
            if !proofs.contains(proof) {
                proofs.push(proof.clone());
            }
        }
    }
    for (_, state, eligible, own_stop, _, bound) in &commands {
        let completed_result =
            project_result.is_some() && commands.len() == 1 && state == "succeeded" && *eligible;
        if !*own_stop
            && !completed_result
            && !bound.as_ref().is_some_and(|(runtime, daemon)| {
                proofs
                    .iter()
                    .any(|p| &p.runtime == runtime && &p.daemon_id == daemon)
            })
        {
            return Err(StoreError::WorkConflict);
        }
    }
    let project = super::relational::load_project(tx, owner.project_id)?;
    let spec=CheckpointSpec {command_id:cmd.id,committed_only:project_result.is_some(),project_result,source_commands:commands.iter().map(|c|c.0).collect(),stopped_runtimes:proofs,context:serde_json::json!({"project_id":owner.project_id,"stream_id":owner.id,"goal":owner.goal,"ticket_ids":owner.ticket_ids,"branch":owner.branch,"predecessor_checkpoint":owner.checkpoint,"profile":project.profile,"knowledge":"","archives_may_be_incomplete":!commands.is_empty()}).to_string()};
    super::checkpoint_storage::save(tx, &spec)?;
    event(tx, "checkpoint.requested", cmd.id.to_string(), &spec)
}

pub(super) fn prompt_metadata(raw: &str) -> Result<String> {
    let mut value: serde_json::Value = serde_json::from_str(raw)?;
    value
        .as_object_mut()
        .ok_or(StoreError::Internal)?
        .remove("knowledge");
    Ok(value.to_string())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/checkpoints/support/stateless_resume_does_not_inject_legacy_checkpoint_notes.rs"));
pub(super) fn mark_committed_only(tx: &Transaction<'_>, id: CommandId) -> Result<()> {
    if tx.execute(
        "UPDATE checkpoints SET committed_only=true WHERE command_id=$1",
        [id.to_string()],
    )? != 1
    {
        return Err(StoreError::Internal);
    }
    Ok(())
}

pub(super) fn automatic_baseline(
    tx: &Transaction<'_>,
    owner: &Workstream,
) -> Result<Option<RunnerCommand>> {
    Ok(super::command_storage::select(
        tx,
        "SELECT c.id FROM commands c
        JOIN checkpoints p ON p.command_id=c.id
        WHERE c.stream_id=$1 AND c.state='succeeded'
        AND c.ownership_epoch=$2 AND p.committed_only AND p.origin_runner IS NULL
        ORDER BY c.rowid DESC NULLS LAST,c.id DESC LIMIT 1",
        params![owner.id.to_string(), owner.ownership_epoch],
    )?
    .pop())
}

/// Only reuse a project snapshot from its pinned source checkout. A newer
/// writer (or one still in flight) makes this snapshot unsafe for new work.
pub(super) fn offline_project_seed(
    tx: &Transaction<'_>,
    project: &Project,
    source: &ProjectSetup,
) -> Result<Option<CheckpointImport>> {
    offline_project_seed_except(tx, project, source, None)
}

fn offline_project_seed_except(
    tx: &Transaction<'_>,
    project: &Project,
    source: &ProjectSetup,
    completed: Option<CommandId>,
) -> Result<Option<CheckpointImport>> {
    let raw: Option<String> = tx.query_row(
        "SELECT c.id FROM commands c
         JOIN streams s ON s.id=c.stream_id
          JOIN checkpoints spec ON spec.command_id=c.id
          LEFT JOIN command_workspaces w ON w.command_id=c.id
         JOIN checkpoint_bundles BYTEA ON BYTEA.command_id=c.id
         JOIN events uploaded ON uploaded.aggregate_id=c.id AND uploaded.kind='checkpoint.bundle'
         WHERE s.project_id=$1 AND c.state='succeeded'
            AND spec.committed_only
           AND (
                (c.runner_id=$2 AND w.setup_source=$3 AND w.base_branch=$4 AND w.setup_path=$5)
                OR (spec.origin_runner=$2 AND spec.origin_repository=$3 AND spec.origin_base_branch=$4 AND spec.origin_path=$5)
           )
           AND NOT EXISTS(
                SELECT 1 FROM commands writer JOIN streams ws ON ws.id=writer.stream_id
                LEFT JOIN command_agents wa ON wa.command_id=writer.id
                 WHERE ws.project_id=s.project_id AND writer.id<>$6
               AND (
                    writer.kind='target_git' OR (writer.kind='run_agent' AND NOT COALESCE(wa.read_only,false))
               )
               AND (writer.state='accepted' OR (writer.state='succeeded' AND EXISTS(
                   SELECT 1 FROM events changed
                   WHERE changed.aggregate_id=writer.id AND changed.kind='command.updated'
                   AND changed.sequence>uploaded.sequence
               )))
           )
         ORDER BY uploaded.sequence DESC NULLS LAST LIMIT 1",
        params![project.id.to_string(), source.runner_id.to_string(), source.repository_source,
            project.base_branch, source.repository_path, completed.map_or_else(String::new, |id| id.to_string())], |row| row.get(0),
    ).optional()?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    let command =
        super::command_storage::outcome(tx, raw.parse().map_err(|_| StoreError::Internal)?)?;
    let Some(CommandOutput::Checkpoint { checkpoint }) = command.result else {
        return Err(StoreError::Internal);
    };
    verify_bundle(tx, command.id, &checkpoint)?;
    Ok(Some(CheckpointImport {
        command_id: command.id,
        commit: checkpoint.commit,
        bundle_sha256: checkpoint.bundle_sha256,
        bundle_bytes: checkpoint.bundle_bytes,
    }))
}

pub(super) fn portable_result_origin(
    tx: &Transaction<'_>,
    owner: &Workstream,
    completed: &RunnerCommand,
) -> Result<Option<ProjectCheckpointOrigin>> {
    let direct_managed = completed
        .workspace_spec
        .as_ref()
        .and_then(|spec| spec.setup.as_ref())
        .is_some_and(|setup| setup.repository_source == "factory:managed");
    let base = if let Some(base) = &owner.checkpoint {
        base.clone()
    } else if direct_managed {
        let Some(command) = automatic_baseline(tx, owner)? else {
            return Ok(None);
        };
        let Some(CommandOutput::Checkpoint { checkpoint }) = command.result else {
            return Err(StoreError::Internal);
        };
        verify_bundle(tx, command.id, &checkpoint)?;
        CheckpointImport {
            command_id: command.id,
            commit: checkpoint.commit,
            bundle_sha256: checkpoint.bundle_sha256,
            bundle_bytes: checkpoint.bundle_bytes,
        }
    } else {
        return Ok(None);
    };
    if completed.state != CommandState::Succeeded
        || command_publication_blocked(completed)
        || completed.workspace_spec.as_ref().is_none_or(|spec| {
            spec.target_git.is_some()
                || (!direct_managed && spec.checkpoint.as_ref() != Some(&base))
                || spec.setup.as_ref().is_none_or(|setup| {
                    !matches!(
                        setup.repository_source.as_str(),
                        CHECKPOINT_REPOSITORY | "factory:managed"
                    )
                })
        })
    {
        return Ok(None);
    }
    let project = super::relational::load_project(tx, owner.project_id)?;
    let Some(source) = &project.setup else {
        return Ok(None);
    };
    if offline_project_seed_except(tx, &project, source, Some(completed.id))?.as_ref()
        != Some(&base)
    {
        return Ok(None);
    }
    Ok(Some(ProjectCheckpointOrigin {
        runner_id: source.runner_id,
        repository: source.repository_source.clone(),
        repository_path: source.repository_path.clone(),
        base_branch: project.base_branch,
    }))
}

pub(super) fn has_unreturned_portable_result(
    tx: &Transaction<'_>,
    project: &Project,
    source: &ProjectSetup,
) -> Result<bool> {
    Ok(tx.query_row("SELECT COALESCE((
        SELECT NOT EXISTS(SELECT 1 FROM commands returned JOIN command_workspaces rw ON rw.command_id=returned.id
            WHERE returned.runner_id=$2 AND returned.state='succeeded'
               AND rw.checkpoint_command=c.id AND rw.setup_source=$6)
        FROM checkpoints cp JOIN commands c ON c.id=cp.command_id
        JOIN streams s ON s.id=c.stream_id WHERE s.project_id=$1
           AND cp.origin_runner=$2 AND cp.origin_repository=$3 AND cp.origin_base_branch=$4 AND cp.origin_path=$5
        ORDER BY c.rowid DESC NULLS LAST LIMIT 1
    ),false)", params![project.id.to_string(), source.runner_id.to_string(),
        source.repository_source, project.base_branch, source.repository_path, CHECKPOINT_RETURN], |row| row.get(0))?)
}

pub(super) fn seed_stream(
    tx: &Transaction<'_>,
    owner: &mut Workstream,
    seed: Option<&CheckpointImport>,
) -> Result<()> {
    if let Some(seed) = seed {
        owner.checkpoint = Some(seed.clone());
        super::work::save_stream(tx, owner, StreamState::Idle)?;
    }
    Ok(())
}

pub(super) fn offline_seed_is_current(tx: &Transaction<'_>, owner: &Workstream) -> Result<bool> {
    let Some(seed) = owner
        .checkpoint
        .as_ref()
        .filter(|_| owner.ownership_epoch == 1)
    else {
        // A same-stream ownership transfer intentionally resumes its own checkpoint.
        return Ok(true);
    };
    let project = super::relational::load_project(tx, owner.project_id)?;
    let Some(source) = &project.setup else {
        return Ok(false);
    };
    Ok(offline_project_seed(tx, &project, source)?.as_ref() == Some(seed))
}

pub(super) fn portable_return_is_current(
    tx: &Transaction<'_>,
    owner: &Workstream,
    path: &str,
) -> Result<bool> {
    let project = super::relational::load_project(tx, owner.project_id)?;
    if project.repository == "factory:managed" {
        let configured = project
            .mirrors
            .get(&owner.runner_id)
            .is_some_and(|mirror| mirror.path == path);
        let current = if let Some(source) = project.setup.as_ref() {
            offline_project_seed(tx, &project, source)?
        } else {
            None
        };
        return Ok(configured && current.as_ref() == owner.checkpoint.as_ref());
    }
    let Some(source) = project.setup else {
        return Ok(false);
    };
    let expected = if source.repository_path.is_empty() {
        &source.repository_source
    } else {
        &source.repository_path
    };
    Ok(source.runner_id == owner.runner_id
        && path == expected
        && offline_seed_is_current(tx, owner)?)
}

fn native_boot(tx: &Transaction<'_>, runner: RunnerId) -> Result<Option<NativeRunnerBoot>> {
    Ok(tx
        .query_row(
            "SELECT machine,boot FROM native_runner_boots WHERE runner_id=$1",
            [runner.to_string()],
            |row| {
                Ok(NativeRunnerBoot {
                    machine: row.get(0)?,
                    boot: row.get(1)?,
                })
            },
        )
        .optional()?)
}

pub(super) fn pin_native_start(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let Some(boot) = native_boot(tx, command.runner_id)? else {
        return Ok(());
    };
    let already_pinned: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM events
        WHERE aggregate_id=$1 AND kind='agent.native_start_boot')",
        [command.id.to_string()],
        |row| row.get(0),
    )?;
    if !already_pinned {
        let owner = super::work::stream(tx, command.stream_id)?;
        if automatic_baseline(tx, &owner)?.is_some() {
            event(tx, "agent.native_start_boot", command.id.to_string(), &boot)?;
        }
    }
    Ok(())
}

pub(super) fn native_reboot_stopped(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<bool> {
    if command.kind != CommandKind::RunAgent
        || command.state != CommandState::Accepted
        || command
            .agent_progress
            .as_ref()
            .is_none_or(|p| !matches!(p.phase, AgentPhase::Starting | AgentPhase::Running))
        || command
            .agent_spec
            .as_ref()
            .is_none_or(|s| s.read_only || s.continuation.is_some())
        || command
            .workspace_spec
            .as_ref()
            .is_some_and(|s| s.target_git.is_some())
        || super::termination::binding(tx, command.id)?.is_some()
        || super::termination::active(tx, command.stream_id)?
        || super::controls::load(tx, command.stream_id)?
            .is_some_and(|c| c.state != PauseState::Released)
    {
        return Ok(false);
    }
    let scheduled: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduler_runs WHERE agent_id=$1)",
        [command.id.to_string()],
        |row| row.get(0),
    )?;
    if !scheduled {
        return Ok(false);
    }
    let Some(current) = native_boot(tx, command.runner_id)? else {
        return Ok(false);
    };
    let original = tx.query_row("SELECT boot_machine,boot_id FROM events
        WHERE aggregate_id=$1 AND kind='agent.native_start_boot' ORDER BY sequence NULLS FIRST LIMIT 1",
        [command.id.to_string()], |row| Ok(NativeRunnerBoot {
            machine: row.get(0)?, boot: row.get(1)?,
        })).optional()?;
    Ok(native_boot_replaced(original.as_ref(), Some(&current)))
}

fn native_boot_replaced(
    original: Option<&NativeRunnerBoot>,
    current: Option<&NativeRunnerBoot>,
) -> bool {
    match (original, current) {
        (Some(original), Some(current)) => {
            original.machine == current.machine && original.boot != current.boot
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/checkpoints/restart_logic_tests.rs"]
mod restart_logic_tests;

impl Store {
    pub(crate) fn observe_native_runner_boot(
        &self,
        runner: RunnerId,
        boot: Option<NativeRunnerBoot>,
    ) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        if let Some(boot) = boot {
            db.execute(
                "INSERT INTO native_runner_boots(runner_id,machine,boot) VALUES($1,$2,$3)
                ON CONFLICT(runner_id) DO UPDATE SET machine=EXCLUDED.machine,boot=EXCLUDED.boot",
                params![runner.to_string(), boot.machine, boot.boot],
            )?;
        } else {
            db.execute(
                "DELETE FROM native_runner_boots WHERE runner_id=$1",
                [runner.to_string()],
            )?;
        }
        self.wake_scheduler();
        Ok(())
    }

    pub fn require_checkpoint_support(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        supported: bool,
        automatic: bool,
    ) -> Result<()> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = super::work::command(&tx, id, runner, epoch)?;
        Self::require_checkpoint_support_for(&tx, &command, supported, automatic)
    }

    pub(crate) fn require_checkpoint_support_for(
        tx: &Transaction<'_>,
        command: &RunnerCommand,
        supported: bool,
        automatic: bool,
    ) -> Result<()> {
        let id = command.id;
        if native_reboot_stopped(tx, command)? {
            let owner = super::work::stream(tx, command.stream_id)?;
            if automatic_baseline(tx, &owner)?.is_some() {
                return Err(StoreError::WorkConflict);
            }
        }
        if !supported && command.requires_checkpoint() {
            return Err(StoreError::WorkConflict);
        }
        if !automatic
            && ((command.kind == CommandKind::Checkpoint
                && load(tx, id)?.is_some_and(|spec| spec.committed_only))
                || command
                    .workspace_spec
                    .as_ref()
                    .and_then(|spec| spec.setup.as_ref())
                    .is_some_and(|setup| {
                        matches!(
                            setup.repository_source.as_str(),
                            CHECKPOINT_REPOSITORY | CHECKPOINT_RETURN
                        )
                    }))
        {
            return Err(StoreError::WorkConflict);
        }
        if !automatic && command.kind == CommandKind::RunAgent {
            let owner = super::work::stream(tx, command.stream_id)?;
            if automatic_baseline(tx, &owner)?.is_some() {
                return Err(StoreError::WorkConflict);
            }
        }
        Ok(())
    }
    pub fn upload_checkpoint_bundle(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        bytes: Vec<u8>,
    ) -> Result<BundleReceipt> {
        self.upload_snapshot_bundle(runner, id, epoch, None, bytes)
    }
    /// Metadata only, on reserved read capacity and without upload admission.
    /// A replay remains valid after completion, but never across runner/epoch
    /// or immutable snapshot identity changes.
    pub(crate) fn snapshot_bundle_receipt(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        snapshot: Option<&str>,
    ) -> Result<Option<BundleReceipt>> {
        let mut db = self.0.read()?;
        let tx = db.read_transaction()?;
        let (owner, saved_epoch): (String, u64) = tx
            .query_row(
                "SELECT runner_id,ownership_epoch FROM commands WHERE id=$1",
                [id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        if owner != runner.to_string() || saved_epoch != epoch {
            return Err(StoreError::WorkConflict);
        }
        let previous: Option<(String, u64, Option<String>)> = tx
            .query_row(
                "SELECT b.sha256,b.size,s.commit_oid FROM checkpoint_bundles b
             LEFT JOIN direct_snapshot_bundles s USING(command_id) WHERE b.command_id=$1",
                [id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        snapshot_receipt(previous, snapshot)
    }
    pub fn upload_snapshot_bundle(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        snapshot: Option<&str>,
        bytes: Vec<u8>,
    ) -> Result<BundleReceipt> {
        self.upload_snapshot_bytes(runner, id, epoch, snapshot, bytes.into())
    }
    pub(crate) fn upload_snapshot_bytes(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        snapshot: Option<&str>,
        bytes: bytes::Bytes,
    ) -> Result<BundleReceipt> {
        if bytes.is_empty() || bytes.len() > CHECKPOINT_BUNDLE_LIMIT {
            return Err(StoreError::Invalid(
                "Checkpoint bundle exceeds 64 MiB limit",
            ));
        }
        let receipt = BundleReceipt {
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            bytes: bytes.len() as u64,
        };
        let mut db = self.0.get()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Admission belongs to this worker until commit/rollback. Bound SQL
        // itself, not just its HTTP waiter: detaching a timed-out worker would
        // otherwise keep the sole upload slot occupied.
        tx.execute_batch(
            "SET LOCAL statement_timeout='60s'; SET LOCAL lock_timeout='15s';
            SET LOCAL idle_in_transaction_session_timeout='60s'",
        )?;
        let c = super::command_storage::outcome(&tx, id)?;
        let authorized = if let Some(commit) = snapshot {
            matches!(commit.len(), 40 | 64)
                && commit.bytes().all(|b| b.is_ascii_hexdigit())
                && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM directs d JOIN command_agents a ON a.command_id=$1
                    WHERE d.stream_id=$2 AND a.role='direct' AND NOT d.release_agent)",
                    params![id.to_string(), c.stream_id.to_string()],
                    |r| r.get::<_, bool>(0),
                )?
        } else {
            c.kind == CommandKind::Checkpoint && load(&tx, id)?.is_some()
        };
        if c.runner_id != runner || c.ownership_epoch != epoch || !authorized {
            return Err(StoreError::WorkConflict);
        }
        let previous: Option<(String, u64)> = tx
            .query_row(
                "SELECT sha256,size FROM checkpoint_bundles WHERE command_id=$1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((sha, size)) = previous {
            let previous_snapshot: Option<String> = tx
                .query_row(
                    "SELECT commit_oid FROM direct_snapshot_bundles WHERE command_id=$1",
                    [id.to_string()],
                    |r| r.get(0),
                )
                .optional()?;
            return if sha == receipt.sha256
                && size == receipt.bytes
                && previous_snapshot.as_deref() == snapshot
            {
                Ok(receipt)
            } else {
                Err(StoreError::WorkConflict)
            };
        }
        // Direct snapshots are captured locally before the conversational
        // result; their immutable bundle may arrive after a later turn starts.
        // Checkpoint operations still require the normal accepted lifecycle.
        if c.state != CommandState::Accepted
            && !(snapshot.is_some()
                && matches!(c.state, CommandState::Succeeded | CommandState::Failed))
        {
            return Err(StoreError::WorkConflict);
        }
        // Existing matching bytes are a read-only receipt replay even after
        // handoff. New writes still require the current ownership epoch.
        super::work::command_access(&tx, id, runner, epoch, true)?;
        tx.execute(
            "INSERT INTO checkpoint_bundles(command_id,sha256,size,content) VALUES($1,$2,$3,$4)",
            params![id.to_string(), receipt.sha256, receipt.bytes, bytes],
        )?;
        if let Some(commit) = snapshot {
            tx.execute(
                "INSERT INTO direct_snapshot_bundles(command_id,commit_oid) VALUES($1,$2)",
                params![id.to_string(), commit],
            )?;
        }
        event(&tx, "checkpoint.bundle", id.to_string(), &receipt)?;
        tx.commit()?;
        Ok(receipt)
    }
    pub fn download_checkpoint_bundle(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Vec<u8>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let c = super::work::command(&tx, id, runner, epoch)?;
        if !matches!(
            c.kind,
            CommandKind::PrepareWorkspace | CommandKind::ReviewCheckpoint
        ) || c.state != CommandState::Accepted
        {
            return Err(StoreError::WorkConflict);
        }
        let import = if c.kind == CommandKind::ReviewCheckpoint {
            let ReviewJob::Review { checkpoint, .. } = super::reviews::load(&tx, id)? else {
                return Err(StoreError::WorkConflict);
            };
            checkpoint
        } else {
            c.workspace_spec
                .and_then(|s| s.checkpoint)
                .ok_or(StoreError::WorkConflict)?
        };
        let bytes: Vec<u8> = tx.query_row(
            "SELECT content FROM checkpoint_bundles WHERE command_id=$1 AND sha256=$2 AND size=$3",
            params![
                import.command_id.to_string(),
                import.bundle_sha256,
                import.bundle_bytes
            ],
            |r| r.get(0),
        )?;
        Ok(bytes)
    }
    pub fn handoff(&self, id: StreamId, body: HandoffStream) -> Result<Workstream> {
        self.mutate(
            body.request_id,
            &format!("stream.handoff/{id}"),
            &body,
            |tx| {
                line(&body.reason, 512)?;
                super::runner_identities::require_intents(tx,body.target_runner)?;
                let mut owner = super::work::stream(tx, id)?;
                if owner.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(owner.revision));
                }
                if body.target_runner == owner.runner_id
                    || super::draft_resets::retired(tx, id)?
                    || super::controls::load(tx, id)?
                        .is_some_and(|c| c.state != PauseState::Released)
                    || super::termination::active(tx, id)?
                {
                    return Err(StoreError::WorkConflict);
                }
                let fixed_runner: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM supervisor_policies WHERE stream_id=$1 UNION ALL SELECT 1 FROM directs WHERE stream_id=$1)",
                    [id.to_string()],
                    |r| r.get(0),
                )?;
                if fixed_runner {
                    return Err(StoreError::WorkConflict);
                }
                let selected: Option<String> = tx
                    .query_row(
                        "SELECT id FROM commands WHERE stream_id=$1 ORDER BY rowid DESC NULLS LAST,id DESC LIMIT 1",
                        [id.to_string()],
                        |r| r.get(0),
                    )
                    .optional()?;
                let selected=selected.ok_or(StoreError::WorkConflict)?;
                let c=super::command_storage::outcome(tx,selected.parse().map_err(|_|StoreError::Internal)?)?;
                if c.id != body.checkpoint_command
                    || c.kind != CommandKind::Checkpoint
                    || c.state != CommandState::Succeeded
                    || c.runner_id != owner.runner_id
                    || c.ownership_epoch != owner.ownership_epoch
                {
                    return Err(StoreError::WorkConflict);
                }
                let Some(CommandOutput::Checkpoint { checkpoint }) = c.result else {
                    return Err(StoreError::WorkConflict);
                };
                verify_bundle(tx, c.id, &checkpoint)?;
                owner.checkpoint = Some(CheckpointImport {
                    command_id: c.id,
                    commit: checkpoint.commit,
                    bundle_sha256: checkpoint.bundle_sha256,
                    bundle_bytes: checkpoint.bundle_bytes,
                });
                owner.runner_id = body.target_runner;
                owner.ownership_epoch = owner
                    .ownership_epoch
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                owner.branch = format!("factory/{id}-epoch-{}", owner.ownership_epoch);
                super::work::save_stream(tx, &mut owner, StreamState::Idle)?;
                event(
                    tx,
                    "stream.handoff",
                    id.to_string(),
                    &serde_json::json!({"request":body,"stream":owner}),
                )?;
                Ok(owner)
            },
        )
    }
    pub fn checkpoint(&self, id: CommandId) -> Result<Option<CheckpointSpec>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        load(&tx, id)
    }
    pub fn runner_checkpoint(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<CheckpointSpec> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let c = super::work::command_access(&tx, id, runner, epoch, true)?;
        if c.kind != CommandKind::Checkpoint || c.state != CommandState::Accepted {
            return Err(StoreError::WorkConflict);
        }
        load(&tx, id)?.ok_or(StoreError::NotFound)
    }
}
pub(super) fn verify_bundle(tx: &Transaction<'_>, id: CommandId, c: &GitCheckpoint) -> Result<()> {
    let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM checkpoint_bundles WHERE command_id=$1 AND sha256=$2 AND size=$3)",params![id.to_string(),c.bundle_sha256,c.bundle_bytes],|r|r.get(0))?;
    if !valid {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}
pub(super) fn validate(c: &GitCheckpoint) -> Result<()> {
    for hash in [&c.commit, &c.parent, &c.tree] {
        if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(StoreError::Invalid("Invalid checkpoint object ID"));
        }
    }
    if c.bundle_sha256.len() != 64
        || !c.bundle_sha256.bytes().all(|b| b.is_ascii_hexdigit())
        || c.bundle_bytes == 0
    {
        return Err(StoreError::Invalid("Invalid checkpoint bundle"));
    }
    for path in std::iter::once(&c.bundle_path)
        .chain((!c.manifest_path.is_empty()).then_some(&c.manifest_path))
    {
        line(path, 4096)?;
        if !super::work::absolute_runner_path(path) {
            return Err(StoreError::Invalid("Absolute artifact path required"));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/checkpoints/tests.rs"]
mod tests;
