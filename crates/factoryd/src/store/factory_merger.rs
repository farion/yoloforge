//! Shared direct Factory execution for Integrator and Project Engineer.
//! The compatibility actor ID is never registered as
//! a device or Runner; native sessions and archives remain ordinary commands.
use super::*;
use std::{collections::BTreeMap, path::PathBuf};

pub fn actor() -> RunnerId {
    FACTORY_EXECUTOR_ID.parse().expect("Factory actor ID")
}

fn retry_after_ms(blocker: Option<&str>, now: u64) -> u64 {
    let delay = match blocker {
        Some("claude_agent_unconfigured") => 60_000,
        Some("execution_idle") => 30_000,
        Some(_) => 5_000,
        None => return 0,
    };
    now.saturating_add(delay)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/factory_merger/support/stateless_native_result_grace_is_durable_and_automatic.rs"));

pub(super) fn blocker_requires_input(code: &str) -> bool {
    !matches!(
        code,
        "opencode_unavailable"
            | "prompt_unconfirmed"
            | "workspace_failed"
            | "archive_failed"
            | "busy"
            | "execution_idle"
            | "agent_failed"
            | "internal_failure"
    )
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/factory_merger/support/automatic_merger_retries_are_distinct_from_user_blockers.rs"));

pub(super) fn blocker_reason(code: &str) -> &'static str {
    match code {
        "opencode_unavailable" => "Die Factory kann ihren OpenCode-Dienst nicht erreichen. Der Zugriff auf dieselbe Session wird automatisch erneut versucht; bei anhaltendem Ausfall den Factory-Dienst und dessen Ressourcenbudget prüfen.",
        "prompt_unconfirmed" => "OpenCode hat die Merger-Nachricht noch nicht bestätigt. Verlauf, Inbox und aktive Ausführung werden automatisch abgeglichen; eine fehlende Nachricht wird nur bei inaktiver Session mit derselben Nachrichten-ID zugestellt.",
        "execution_idle" => "Die Factory gleicht das Ergebnis der inaktiven OpenCode-Session nach einer Wartefrist automatisch erneut ab. Session und Arbeitsstand bleiben erhalten.",
        "workspace_failed" => "Der Merger-Arbeitsbereich konnte nicht vorbereitet werden. Die Vorbereitung wird automatisch erneut versucht; bei anhaltendem Fehler im Merger-Tab Pfad und Git-Basis prüfen.",
        "archive_failed" => "Der native Merger-Verlauf konnte nicht gelesen werden. Die Archivierung wird automatisch erneut versucht; bei anhaltendem Fehler die OpenCode-Verbindung prüfen.",
        "git_failed" => "Die Git-Prüfung des Merger-Arbeitsstands ist fehlgeschlagen. Im Merger-Tab den erhaltenen Arbeitsstand prüfen und den Git-Fehler beheben.",
        "claude_agent_unconfigured" => "Der Merger ist auf Claude Agent eingestellt, aber das Factory-OpenCode meldet das Modell nicht. Läuft factoryd ohne --claude-agent-config-dir, mit dieser Option neu starten; sonst den Benutzer von factoryd dort selbst in Claude Code anmelden (claude auth login). Der Merger versucht es danach jede Minute erneut; alternativ ein anderes Merger-Modell wählen.",
        "agent_failed" => "Der Integrator-Versuch ist beendet. Die Factory setzt die Konfliktlösung nach einer kurzen Wartezeit automatisch fort; Arbeitsstand und Verlauf bleiben erhalten.",
        "internal_failure" => "Ein interner Factory-Fehler verhindert die Integration. Die konkrete Ursache steht im Merger-Verlauf und Serverlog. Dieselbe Ausführung wird automatisch erneut versucht; Session und Arbeitsstand bleiben erhalten.",
        _ => "Der Merger meldet eine nicht unterstützte Blocker-Kennung. Factory aktualisieren und die Diagnose im Merger-Tab prüfen.",
    }
}

fn integration_observed(db: &Transaction<'_>, project: &str, command: CommandId) -> Result<()> {
    let rows = db
        .prepare(
            "SELECT sequence FROM project_integrations
        WHERE project_id=$1 AND status<>'integrated'
          AND (merger_command=$2 OR merger_prepare=$2) ORDER BY sequence",
        )?
        .query_map(params![project, command.to_string()], |r| {
            r.get::<_, u64>(0)
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let project = project.parse().map_err(|_| StoreError::Internal)?;
    for sequence in rows {
        super::intent_state::integration_transition(db, project, sequence)?;
    }
    Ok(())
}

// A retry gets the preceding diagnosis. If the same pinned repair returns
// the same failed Git check again, a timer is not a new repair instruction.
fn repeated_git_failure(db: &Connection, current: &RunnerCommand) -> Result<bool> {
    let Some((sequence, _, _)) = personal_merger(current) else {
        return Ok(false);
    };
    let previous = db
        .query_row(
            "SELECT c.id FROM integration_merger_commands h
        JOIN commands c ON c.id=h.command_id WHERE h.integration=$1 AND c.id<>$2
        ORDER BY c.rowid DESC LIMIT 1",
            params![sequence, current.id.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    let Some(id) = previous else { return Ok(false) };
    let prior = super::command_storage::load(db, id.parse().map_err(|_| StoreError::Internal)?)?;
    Ok(same_failed_check(current, &prior))
}

fn same_failed_check(current: &RunnerCommand, prior: &RunnerCommand) -> bool {
    current.state == CommandState::Failed
        && prior.state == CommandState::Failed
        && personal_merger(current).is_some()
        && personal_merger(current) == personal_merger(prior)
        && matches!((&current.result,&prior.result),
            (Some(CommandOutput::Agent{agent:a}),Some(CommandOutput::Agent{agent:b}))
                if a.phase==AgentPhase::Failed && b.phase==AgentPhase::Failed && a.summary==b.summary)
}

fn personal_result_needs_publication(
    status: &str,
    owner: Option<&str>,
    command: &str,
) -> Result<bool> {
    // Another submission may already have integrated this source while its
    // native Merger turn was running. Retire that turn, not the integration:
    // never turn an integrated row back into a proposal or validate it again.
    if status == "integrated" {
        return Ok(false);
    }
    if matches!(status, "conflict" | "proposed") && owner == Some(command) {
        return Ok(true);
    }
    Err(StoreError::WorkConflict)
}

#[cfg(test)]
#[path = "../../tests/unit/store/factory_merger/tests.rs"]
mod tests;

fn valid_takeover_observation(
    receipt: &factory_protocol::project_sync::AdoptEmptyMerger,
    now: u64,
) -> bool {
    receipt.observed_ms <= now
        && now.saturating_sub(receipt.observed_ms) <= 600_000
        && valid_git_oid(&receipt.head)
        && PathBuf::from(&receipt.directory).is_absolute()
}

fn legacy_identity_matches(
    command: &RunnerCommand,
    prepare: &RunnerCommand,
    session: &str,
) -> bool {
    command.runner_id != actor()
        && command.kind == CommandKind::RunAgent
        && command.state == CommandState::Accepted
        && command.session_root() == command.id
        && command
            .agent_spec
            .as_ref()
            .is_some_and(|agent| agent.role == MERGER_ROLE)
        && command.session_id() == session
        && prepare.kind == CommandKind::PrepareWorkspace
        && prepare.state == CommandState::Succeeded
        && prepare.runner_id == command.runner_id
        && prepare.stream_id == command.stream_id
        && prepare.ownership_epoch == command.ownership_epoch
}

pub struct Execution {
    pub command: RunnerCommand,
    pub directory: PathBuf,
    pub repository: PathBuf,
    pub archive_cursor: Option<String>,
    pub archive_revision: u64,
    pub prompt_admitted: bool,
    pub prompt_attempted: bool,
    pub archive_complete: bool,
    pub settlement_ready: bool,
    pub rowid: u64,
}

pub(super) fn schedule_prepare(db: &Transaction<'_>, project: ProjectId) -> Result<()> {
    let head = super::project_sync::confirmed_checkout_base(db, project)?;
    let project_record = super::relational::load_project(db, project)?;
    let mut owner = Store::create_stream_in(
        db,
        &CreateStream {
            request_id: RequestId::new(),
            project_id: project,
            runner_id: actor(),
            goal: "Project Merger".into(),
            ticket_ids: vec![],
        },
    )?;
    let command = RunnerCommand {
        id: CommandId::new(),
        intent_key: None,
        stream_id: owner.id,
        runner_id: actor(),
        ownership_epoch: owner.ownership_epoch,
        kind: CommandKind::PrepareWorkspace,
        state: CommandState::Pending,
        result: None,
        agent_spec: None,
        agent_progress: None,
        created_unix_ms: crate::unix_ms(),
        workspace_spec: Some(WorkspaceSpec {
            project_id: project,
            branch: owner.branch.clone(),
            base_branch: project_record.base_branch,
            checkpoint: None,
            target_git: None,
            setup: Some(ProjectSetup {
                repository_source: format!("{SYNC_REPOSITORY_PREFIX}{head}"),
                runner_id: actor(),
                repository_path: String::new(),
                service_registration: String::new(),
                harness: None,
            }),
        }),
    };
    super::command_storage::insert(db, &command)?;
    event(db, "command.created", command.id.to_string(), &command)?;
    super::work::save_stream(db, &mut owner, StreamState::Queued)?;
    db.execute(
        "INSERT INTO project_mergers(project_id,stream_id,prepare_id) VALUES($1,$2,$3)
        ON CONFLICT(project_id) DO UPDATE SET stream_id=excluded.stream_id,
        prepare_id=excluded.prepare_id,command_id=NULL",
        params![
            project.to_string(),
            owner.id.to_string(),
            command.id.to_string()
        ],
    )?;
    db.execute(
        "INSERT INTO factory_merger_executions(command_id,project_id,workspace_path)
        VALUES($1,$2,'')",
        params![command.id.to_string(), project.to_string()],
    )?;
    Ok(())
}

pub(super) fn track(db: &Transaction<'_>, project: ProjectId, command: CommandId) -> Result<()> {
    db.execute(
        "INSERT INTO factory_merger_executions(command_id,project_id,workspace_path)
        SELECT $1,$2,workspace_path FROM project_mergers m JOIN factory_merger_executions e
        ON e.command_id=m.prepare_id WHERE m.project_id=$2",
        params![command.to_string(), project.to_string()],
    )?;
    Ok(())
}

impl Store {
    /// Only migrate the Factory's own registered directories. A historical
    /// runner path or a workspace with a live agent must never be adopted.
    pub fn idle_merger_directories(&self) -> Result<Vec<(PathBuf, PathBuf, String)>> {
        let mut lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = lease.read_transaction()?;
        let rows = db
            .prepare(
                "SELECT m.project_id,c.stream_id,e.workspace_path,w.branch
            FROM project_mergers m JOIN commands c ON c.id=m.prepare_id
            JOIN command_workspaces w ON w.command_id=c.id
            JOIN factory_merger_executions e ON e.command_id=c.id
            WHERE c.state='succeeded' AND NOT EXISTS (SELECT 1 FROM commands active
                WHERE active.stream_id=c.stream_id AND active.state IN ('pending','accepted'))",
            )?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(project, stream, path, branch)| {
                let directory = self
                    .2
                    .join("factory-merger-workspaces")
                    .join(&project)
                    .join(&stream);
                (directory == PathBuf::from(path) && branch == format!("factory/{stream}"))
                    .then(|| (self.2.join(project), directory, branch))
            })
            .collect())
    }

    pub(crate) fn adopt_empty_merger(
        &self,
        project: ProjectId,
        receipt: factory_protocol::project_sync::AdoptEmptyMerger,
    ) -> Result<()> {
        self.mutate(receipt.request_id,&format!("project.merger.adopt/{project}"),&receipt,|db| {
            let now=crate::unix_ms();
            if !valid_takeover_observation(&receipt,now) {
                return Err(StoreError::Invalid("Frische Prüfung des leeren, sauberen Merger-Arbeitsstands erforderlich"));
            }
            let (prepare,id)=db.query_row("SELECT prepare_id,command_id FROM project_mergers WHERE project_id=$1",
                [project.to_string()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?)))?;
            if id.as_deref()!=Some(receipt.command.to_string().as_str()) {return Err(StoreError::WorkConflict);}
            let mut command=super::command_storage::load(db,receipt.command)?;
            let prepare=super::command_storage::load(db,prepare.parse().map_err(|_|StoreError::Internal)?)?;
            let stopped:bool=db.query_row("SELECT NOT EXISTS(SELECT 1 FROM factory_merger_workers w
                JOIN automatic_runner_contacts c ON c.runner_id=w.runner_id
                WHERE w.runner_id=$1 AND c.seen_ms>=$2)",params![command.runner_id.to_string(),now.saturating_sub(RUNNER_LEASE_MS)],|r|r.get(0))?;
            let empty:bool=db.query_row("SELECT NOT EXISTS(SELECT 1 FROM archive_messages WHERE command_id=$1)",
                [command.id.to_string()],|r|r.get(0))?;
            let exclusive:bool=db.query_row("SELECT NOT EXISTS(SELECT 1 FROM commands
                WHERE stream_id=$1 AND id<>$2 AND state IN ('pending','accepted'))",
                params![command.stream_id.to_string(),command.id.to_string()],|r|r.get(0))?;
            let base_matches=matches!(&prepare.result,Some(CommandOutput::Workspace {workspace})
                if workspace.path==receipt.directory && workspace.base_commit==receipt.head);
            if !legacy_identity_matches(&command,&prepare,&receipt.session) || !stopped || !empty || !exclusive || !base_matches {
                return Err(StoreError::Invalid("Merger-Übernahme gesperrt: Ausführung, Verlauf oder Arbeitsstand stimmen nicht mit der Prüfung überein"));
            }
            db.execute("INSERT INTO factory_merger_takeovers(old_command_id,project_id,old_directory,head_oid,session_id,observed_ms)
                VALUES($1,$2,$3,$4,$5,$6)",
                params![command.id.to_string(),project.to_string(),receipt.directory,receipt.head,receipt.session,receipt.observed_ms])?;
            command.state=CommandState::Failed;
            command.result=Some(CommandOutput::Agent {agent:AgentProgress {
                session_id:command.session_id(),message_id:agent_message_id(command.id),phase:AgentPhase::Interrupted,
                summary:"Leere, nicht zugestellte Merger-Session nach geprüfter Übernahme stillgelegt. Alter Arbeitsbereich bleibt erhalten.".into(),
            }});
            if let Some(CommandOutput::Agent {agent})=&command.result {command.agent_progress=Some(agent.clone());}
            super::work::save_command(db,&command,"failed")?;
            let mut owner=super::work::stream(db,command.stream_id)?;
            // This verified empty stream has been retired, not left waiting for
            // a Runner that must now be removed. The failed command and audited
            // takeover retain the exact reason; no successful merge is claimed.
            super::work::save_stream(db,&mut owner,StreamState::Completed)?;
            db.execute("UPDATE project_integrations SET status='queued',merger_prepare=NULL,merger_command=NULL,
                retry_after_ms=0 WHERE project_id=$1 AND merger_command=$2 AND status='conflict'",
                params![project.to_string(),command.id.to_string()])?;
            // Only the active pointer is retired. Old streams, archives, native
            // state, credentials and filesystem contents are not deleted here.
            db.execute("DELETE FROM project_mergers WHERE project_id=$1",[project.to_string()])?;
            Ok(())
        })?;
        self.wake_scheduler();
        Ok(())
    }

    /// One bounded batch. No global command history or native messages are read.
    /// Only actual retry/cleanup deadlines can wake an empty native executor.
    /// New jobs and changed inputs use the existing committed event channel.
    pub fn factory_session_wakeup(&self) -> std::sync::Arc<tokio::sync::Notify> {
        self.command_wakeup(actor())
    }

    pub fn factory_session_cleanup_wakeup(&self) -> std::sync::Arc<tokio::sync::Notify> {
        self.0.work_wakeups.background("queue:session")
    }

    pub fn factory_session_deadline(&self, orchestrator: bool) -> Result<Option<u64>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db.query_row("SELECT min(due) FROM (
            SELECT greatest(e.retry_after_ms,COALESCE(retry.retry_after_ms,0)) AS due
            FROM factory_merger_executions e JOIN commands c ON c.id=e.command_id
            LEFT JOIN command_workspaces w ON w.command_id=c.id
            LEFT JOIN command_agents agent ON agent.command_id=c.id
            LEFT JOIN archive_status a ON a.command_id=c.id
            LEFT JOIN direct_queue_retries retry ON retry.command_id=c.id
            JOIN active_projects p ON p.id=e.project_id
            WHERE c.runner_id=$1 AND (c.state IN ('pending','accepted')
                OR (c.kind='run_agent' AND c.state IN ('succeeded','failed') AND e.prompt_admitted
                    AND NOT COALESCE(a.final_scan_complete,false)))
                AND (($2 AND agent.role IN ('orchestrator','orchestrator-question','orchestrator-memory'))
                    OR (NOT $2 AND COALESCE(agent.role,'') NOT IN ('orchestrator','orchestrator-question','orchestrator-memory')))
                AND (w.branch IS NULL OR w.branch<>$3 OR (c.state='accepted' AND EXISTS(
                    SELECT 1 FROM agent_policy_stops stopped WHERE stopped.command_id=c.id)))
                AND (c.state='accepted' OR NOT p.paused)
                AND greatest(e.retry_after_ms,COALESCE(retry.retry_after_ms,0))>$4
            UNION ALL SELECT j.retry_after_ms FROM project_agent_session_deletions j
                JOIN commands c ON c.id=j.execution_id
                WHERE NOT $2 AND c.runner_id=$1 AND NOT j.complete AND j.retry_after_ms>$4
            ) deadlines",params![actor().to_string(),orchestrator,
                factory_protocol::releases::AGENT_WORKSPACE,crate::unix_ms()],|r|r.get(0))?)
    }

    pub fn factory_session_executions(
        &self,
        after: Option<(u64, String)>,
        orchestrator: bool,
    ) -> Result<Vec<Execution>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let (after_row, after_id) = after.unwrap_or_default();
        let records=db.prepare("SELECT e.command_id,e.workspace_path,e.archive_cursor,
            COALESCE(a.revision,0)::text,e.prompt_admitted,e.project_id,c.stream_id,COALESCE(a.final_scan_complete,false),e.prompt_attempted,c.rowid,
              COALESCE(e.blocker='execution_idle',false)
            FROM factory_merger_executions e JOIN commands c ON c.id=e.command_id
            LEFT JOIN command_workspaces w ON w.command_id=c.id
            LEFT JOIN command_agents agent ON agent.command_id=c.id
            LEFT JOIN archive_status a ON a.command_id=c.id
            JOIN active_projects p ON p.id=e.project_id
            WHERE c.runner_id=$4 AND (c.state IN ('pending','accepted')
                OR (c.kind='run_agent' AND c.state IN ('succeeded','failed') AND e.prompt_admitted
                    AND NOT COALESCE(a.final_scan_complete,false)))
                AND (($6 AND agent.role IN ('orchestrator','orchestrator-question','orchestrator-memory'))
                    OR (NOT $6 AND COALESCE(agent.role,'') NOT IN ('orchestrator','orchestrator-question','orchestrator-memory')))
                AND (w.branch IS NULL OR w.branch<>$5 OR (c.state='accepted' AND EXISTS(
                    SELECT 1 FROM agent_policy_stops stopped WHERE stopped.command_id=c.id)))
              AND (c.state='accepted' OR NOT p.paused)
              AND e.retry_after_ms<=$1
              AND NOT EXISTS(SELECT 1 FROM direct_queue_retries retry WHERE retry.command_id=c.id AND retry.retry_after_ms>$1)
              AND (c.rowid,c.id)>($2,$3)
            ORDER BY c.rowid,c.id LIMIT 4")?
            .query_map(params![crate::unix_ms(),after_row,after_id,actor().to_string(),factory_protocol::releases::AGENT_WORKSPACE,orchestrator],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,
                r.get::<_,Option<String>>(2)?,r.get::<_,String>(3)?.parse::<u64>().map_err(|_|pg::Error::Conversion)?,r.get::<_,bool>(4)?,
                r.get::<_,String>(5)?,r.get::<_,String>(6)?,r.get::<_,bool>(7)?,r.get::<_,bool>(8)?,r.get::<_,u64>(9)?,r.get::<_,bool>(10)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let ids = records
            .iter()
            .map(|r| r.0.parse().map_err(|_| StoreError::Internal))
            .collect::<Result<Vec<CommandId>>>()?;
        let commands = super::command_storage::for_ids(&db, &ids)?
            .into_iter()
            .map(|c| (c.id.to_string(), c))
            .collect::<BTreeMap<_, _>>();
        records
            .into_iter()
            .map(
                |(
                    id,
                    path,
                    cursor,
                    revision,
                    admitted,
                    project,
                    stream,
                    complete,
                    attempted,
                    rowid,
                    settlement_ready,
                )| {
                    let command = commands.get(&id).cloned().ok_or(StoreError::Internal)?;
                    let directory = if super::factory_orchestrator::is_command(&command) {
                        // OpenCode's location is a technical configuration namespace,
                        // not a project workspace. No repository is copied or prepared.
                        let profile = &command
                            .agent_spec
                            .as_ref()
                            .ok_or(StoreError::Internal)?
                            .profile;
                        let key = format!("{:x}", Sha256::digest(serde_json::to_vec(profile)?));
                        self.2.join("factory-control").join(key)
                    } else if path.is_empty() {
                        self.2
                            .join("factory-merger-workspaces")
                            .join(project.clone())
                            .join(stream)
                    } else {
                        PathBuf::from(path)
                    };
                    Ok(Execution {
                        command,
                        directory,
                        repository: self.2.join(project),
                        archive_cursor: cursor,
                        archive_revision: revision,
                        prompt_admitted: admitted,
                        prompt_attempted: attempted,
                        archive_complete: complete,
                        settlement_ready,
                        rowid,
                    })
                },
            )
            .collect()
    }

    pub fn factory_merger_started(&self, id: CommandId, path: &str) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let mut command = super::command_storage::load(&db, id)?;
        accept_merger(&mut command)?;
        super::work::save_command(&db, &command, "accepted")?;
        let mut owner = super::work::stream(&db, command.stream_id)?;
        super::work::save_stream(&db, &mut owner, StreamState::Running)?;
        db.execute("UPDATE factory_merger_executions SET workspace_path=$1,blocker=NULL WHERE command_id=$2",
            params![path,id.to_string()])?;
        // Clearing the previous blocker starts recovery, not a successful
        // integration. Publish that transition atomically with the new owner.
        integration_observed(&db, &owner.project_id.to_string(), id)?;
        db.commit()?;
        Ok(())
    }

    pub fn factory_merger_receipt(
        &self,
        id: CommandId,
        admitted: bool,
        cursor: Option<&str>,
        blocker: Option<&str>,
    ) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let (project, previous_blocker, previous_retry) = db.query_row(
            "SELECT project_id,blocker,retry_after_ms FROM factory_merger_executions
             WHERE command_id=$1 FOR UPDATE",
            [id.to_string()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, u64>(2)?,
                ))
            },
        )?;
        let (current_blocker, current_retry) = db.query_row(
            "UPDATE factory_merger_executions SET prompt_admitted=prompt_admitted OR $1,
             archive_cursor=$2,blocker=CASE WHEN blocker='git_failed' THEN blocker ELSE $3 END,
             retry_after_ms=$4 WHERE command_id=$5 RETURNING blocker,retry_after_ms",
            params![
                admitted,
                cursor,
                blocker,
                retry_after_ms(blocker, crate::unix_ms()),
                id.to_string()
            ],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, u64>(1)?)),
        )?;
        let metadata_changed =
            previous_blocker != current_blocker || previous_retry != current_retry;
        // Also repairs pre-update commands with an already-recorded blocker,
        // within the retry's write transaction, never in the UI read path.
        integration_observed(&db, &project, id)?;
        super::sync_targets::delay_changed(
            &db,
            project.parse().map_err(|_| StoreError::Internal)?,
            id,
            metadata_changed,
        )?;
        db.commit()?;
        Ok(())
    }

    pub fn factory_merger_prompt_attempt(&self, id: CommandId) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        db.execute(
            "UPDATE factory_merger_executions SET prompt_attempted=true WHERE command_id=$1",
            [id.to_string()],
        )?;
        Ok(())
    }

    pub fn factory_merger_progress(
        &self,
        id: CommandId,
        phase: AgentPhase,
        summary: &str,
    ) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let mut command = super::command_storage::load(&db, id)?;
        if command.runner_id != actor() || command.state != CommandState::Accepted {
            return Err(StoreError::WorkConflict);
        }
        let next = AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(id),
            phase,
            summary: summary.into(),
        };
        if command.agent_progress.as_ref() != Some(&next) {
            command.agent_progress = Some(next);
            super::work::save_command(&db, &command, "accepted")?;
            let mut owner = super::work::stream(&db, command.stream_id)?;
            let status = match phase {
                AgentPhase::WaitingInput => StreamState::WaitingInput,
                AgentPhase::Unknown => StreamState::Blocked,
                _ => StreamState::Running,
            };
            if owner.status != status {
                super::work::save_stream(&db, &mut owner, status)?;
            }
        }
        db.commit()?;
        Ok(())
    }

    pub fn factory_merger_finished(
        &self,
        id: CommandId,
        output: CommandOutput,
        result_oid: Option<&str>,
    ) -> Result<()> {
        self.finish_merger(id, output, result_oid, false)
    }

    pub fn factory_merger_git_failure(&self, id: CommandId, agent: AgentProgress) -> Result<()> {
        self.finish_merger(id, CommandOutput::Agent { agent }, None, true)
    }

    fn finish_merger(
        &self,
        id: CommandId,
        output: CommandOutput,
        result_oid: Option<&str>,
        git_failure: bool,
    ) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let mut command = super::command_storage::load(&db, id)?;
        if command.runner_id != actor() || command.state != CommandState::Accepted {
            return Err(StoreError::WorkConflict);
        }
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM session_interrupts WHERE command_id=$1 AND NOT settled)",
            [id.to_string()],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(StoreError::WorkConflict);
        }
        if let Some(oid) = result_oid {
            if !valid_git_oid(oid) {
                return Err(StoreError::Invalid("Invalid Merger result"));
            }
            let project = super::work::stream(&db, command.stream_id)?.project_id;
            let sequence = if let Some((sequence, base, source)) = personal_merger(&command) {
                let (status, owner) = db.query_row(
                    "SELECT status,merger_command FROM project_integrations
                    WHERE project_id=$1 AND sequence=$2 FOR UPDATE",
                    params![project.to_string(), sequence],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
                )?;
                if !personal_result_needs_publication(&status, owner.as_deref(), &id.to_string())? {
                    0
                } else {
                    if db.execute("UPDATE project_integrations i SET status='proposed',resolution_oid=$1
                        WHERE i.project_id=$2 AND i.sequence=$3 AND i.base_oid=$4 AND COALESCE(i.resolution_oid,i.oid)=$5
                          AND (i.status='conflict' OR (i.status='proposed' AND EXISTS(
                              SELECT 1 FROM project_validation_runs v
                               JOIN project_integration_check_runs owned ON owned.id=v.id
                               WHERE owned.owner_integration=i.sequence
                                   AND v.repair_command=$6 AND v.state IN ('failed','script_error','interrupted'))))
                          AND i.merger_command=$6",
                        params![oid,project.to_string(),sequence,base,source,id.to_string()])?!=1 {
                        return Err(StoreError::WorkConflict);
                    }
                    db.execute("UPDATE project_validation_runs SET repair_applied=true
                        WHERE repair_command=$1 AND id IN (
                            SELECT id FROM project_integration_check_runs WHERE owner_integration=$2)",
                        params![id.to_string(),sequence])?;
                    super::project_checks::queue(&db, sequence, oid)?;
                    sequence
                }
            } else if project_merger_base(&command) == Some(oid) {
                // A diagnosis without changes must not add a redundant integration.
                0
            } else {
                let source = format!("merger/{id}");
                db.execute(
                    "INSERT INTO project_integrations(project_id,source,command_id,oid)
                    VALUES($1,$2,$3,$4) ON CONFLICT(project_id,source,oid) DO NOTHING",
                    params![project.to_string(), source, id.to_string(), oid],
                )?;
                db.query_row(
                    "SELECT sequence FROM project_integrations WHERE command_id=$1",
                    [id.to_string()],
                    |r| r.get(0),
                )?
            };
            if sequence != 0 {
                super::git_journal::milestone(
                    &db,
                    project,
                    sequence,
                    factory_protocol::project_sync::MergerIntegrationStep::Handoff,
                    oid,
                    None,
                    None,
                )?;
                super::sync_targets::changed(&db, project)?;
            }
        }
        let succeeded = matches!(&output, CommandOutput::Workspace { .. })
            || matches!(&output,CommandOutput::Agent {agent} if agent.phase==AgentPhase::Succeeded);
        command.state = if succeeded {
            CommandState::Succeeded
        } else {
            CommandState::Failed
        };
        command.agent_progress = match &output {
            CommandOutput::Agent { agent } => Some(agent.clone()),
            _ => None,
        };
        command.result = Some(output);
        super::work::save_command(
            &db,
            &command,
            if succeeded { "succeeded" } else { "failed" },
        )?;
        let mut owner = super::work::stream(&db, command.stream_id)?;
        super::work::save_stream(
            &db,
            &mut owner,
            if succeeded {
                StreamState::Completed
            } else {
                StreamState::Blocked
            },
        )?;
        // Final archival traverses every message again, including revisions of
        // assistant steps that were first observed while still streaming.
        let blocker = if git_failure && repeated_git_failure(&db, &command)? {
            Some("git_failed")
        } else {
            None
        };
        db.execute("UPDATE factory_merger_executions SET blocker=$2,retry_after_ms=0,archive_cursor=NULL WHERE command_id=$1",
            params![id.to_string(),blocker])?;
        let project = owner.project_id.to_string();
        integration_observed(&db, &project, id)?;
        if super::factory_engineer::is_factory(&command) {
            super::directs::completed(&db, &command)?;
        }
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub fn factory_merger_latest_prompt(&self, command: CommandId) -> Result<Option<RequestId>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        db.query_row(
            "SELECT request_id FROM project_merger_prompts
            WHERE command_id=$1 AND native_queued ORDER BY sequence DESC LIMIT 1",
            [command.to_string()],
            |r| {
                r.get::<_, String>(0)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)
            },
        )
        .optional()
        .map_err(Into::into)
    }
}

fn accept_merger(command: &mut RunnerCommand) -> Result<()> {
    if command.runner_id != actor()
        || !matches!(
            command.state,
            CommandState::Pending | CommandState::Accepted
        )
    {
        return Err(StoreError::WorkConflict);
    }
    command.state = CommandState::Accepted;
    Ok(())
}
