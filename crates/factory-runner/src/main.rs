// Preserve native stdout/stderr while capturing timestamped, masked diagnostics.
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        crate::runner_diagnostics::record(text.clone());
        std::eprintln!("{}", text);
    }};
}
macro_rules! println {
    ($($arg:tt)*) => {{
        let text = format!($($arg)*);
        crate::runner_diagnostics::record(text.clone());
        std::println!("{}", text);
    }};
}
use anyhow::{Context, Result};
use clap::{Parser, ValueEnum};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{
    client::{ClientError, FactoryClient},
    *,
};
use std::{path::PathBuf, time::Duration};
mod agent;
mod input_files;
mod input_purges;
mod agent_session_cleanup;
mod archive;
mod conversation_archive;
mod draft_reset;
mod direct_cleanup;
mod subagent_files;
mod statistics_source;
mod archive_blobs;
mod archive_files;
mod attach;
mod checkpoint;
mod compaction;
mod containment;
mod control;
mod hosting;
mod journal;
mod managed;
mod managed_opencode;
mod local_mcp;
mod repo_skills;
mod factory_skills;
mod heartbeat;
mod connected_sync;
mod claude_usage;
mod file_preview;
mod runner_diagnostics;
mod health;
mod presence;
mod publication;
mod project_sync;
mod questions;
mod recovery;
mod opencode_supervisor;
mod runtime;
mod lifecycle;
mod releases;
mod project_checks;
mod setup;
mod startup;
mod dispatch;
mod termination;
mod target_git;
mod workspace;
#[cfg(test)]
mod session_loss_tests;
use journal::{Journal, Record};

#[cfg(all(test, unix))]
use std::os::unix::fs::symlink as test_symlink_file;
#[cfg(all(test, windows))]
use std::os::windows::fs::symlink_file as test_symlink_file;

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Location {
    Local,
    Server,
}

impl Args {
    fn allows_local_models(&self) -> bool {
        matches!(self.location, Location::Local) && self.containment.is_none()
    }
}
#[derive(Clone, Parser)]
#[command(
    version,
    about = "Factory runner: durable commands, isolated Git worktrees and OpenCode checks"
)]
struct Args {
    /// Locally installed Docker image used for isolated project review tests (never auto-pulled).
    #[arg(long)]
    review_image: Option<String>,
    #[arg(long, default_value = "/var/run/docker.sock")]
    review_docker_socket: PathBuf,
    /// JSON binding to one dedicated Linux Docker runtime/stream (cgroup v2).
    #[arg(long, requires = "opencode_registration")]
    containment: Option<PathBuf>,
    #[arg(long, default_value = "http://127.0.0.1:7432")]
    server: String,
    #[arg(long)]
    id: RunnerId,
    /// GUI-selected startup identity used to confirm this exact replacement.
    #[arg(long)]
    instance_id: Option<InstanceId>,
    #[arg(long)]
    name: String,
    #[arg(long, value_enum, default_value = "local")]
    location: Location,
    /// Keep Chats available, but decline new Factory Intent/review/integration/release assignments.
    #[arg(long)]
    no_intents: bool,
    /// Explicit native OpenCode service registration. Re-read on every heartbeat.
    #[arg(long)]
    opencode_registration: Option<PathBuf>,
    /// Factory-owned OpenCode v2.4.1 runtime; JSON with binary, port, and optional config.
    #[arg(long, conflicts_with = "opencode_registration")]
    managed_opencode: Option<PathBuf>,
    /// Replace a verified orphan instead of adopting it during an explicit restart.
    #[arg(long, requires = "managed_opencode")]
    replace_managed_opencode: bool,
    #[arg(long)]
    journal: Option<PathBuf>,
    /// Private loopback control descriptor for a desktop-managed runner.
    #[arg(long, requires = "journal")]
    control_file: Option<PathBuf>,
    /// JSON object mapping Factory project IDs to existing local Git repositories.
    #[arg(long)]
    repositories: Option<PathBuf>,
    /// Managed worktrees; defaults to a runner-specific directory beside the journal.
    #[arg(long)]
    workspace_root: Option<PathBuf>,
    /// Additional explicit runner-local roots allowed for archived file attachments.
    #[arg(long)]
    archive_source_root: Vec<PathBuf>,
    /// Revisit immutable archived file references after restoring surviving source files (runner stopped).
    #[arg(long, conflicts_with_all = ["watch_publications","publish_review","publish_result","open_session","fetch_repository"])]
    rescan_archive_files: Option<CommandId>,
    /// Repair publication of an already successful task (requires an operator Factory token).
    #[arg(long)]
    publish_result: Option<CommandId>,
    /// Record an already integrated, manually reviewed Factory snapshot; do not write Git.
    #[arg(long, requires = "publish_result")]
    record_integrated_snapshot: Option<String>,
    /// Open the recorded OpenCode session without registering another runner or requiring a Factory token.
    #[arg(long, conflicts_with = "publish_result")]
    open_session: Option<CommandId>,
    /// Fetch only origin remote-tracking refs in a journal-confirmed prepared workspace.
    #[arg(long, conflicts_with = "open_session")]
    fetch_repository: Option<CommandId>,
    /// Print recorded session readiness without starting a terminal (usable over SSH).
    #[arg(long, requires = "open_session")]
    session_readiness: bool,
    /// Explicit current project model for read-only readiness (provider/model technical IDs).
    #[arg(long, requires = "session_readiness")]
    inspect_model: Option<String>,
    /// Push a verified review candidate and create/reconcile its hosting pull request.
    #[arg(long, conflicts_with_all = ["open_session", "publish_result"], requires = "hosting_config")]
    publish_review: Option<CommandId>,
    /// Runner-local hosting destination and token-file configuration.
    #[arg(long)]
    hosting_config: Option<PathBuf>,
    /// Continuously publish successful reviews for exactly this project (separate helper process).
    #[arg(long, requires = "hosting_config", conflicts_with_all = ["publish_review", "open_session", "fetch_repository", "publish_result"])]
    watch_publications: Option<ProjectId>,
}

async fn report(
    client: &FactoryClient,
    journal: &Journal,
    registration: RegistrationId,
    record: Record,
    args: &Args,
) -> Result<()> {
    let id = record.command.id;
    report_inner(client, journal, registration, record, args).await
        .with_context(|| health::ResultDelivery(id))
}

async fn finish_chat(client: &FactoryClient, journal: &Journal, registration: RegistrationId,
    mut record: Record, args: &Args, progress: AgentProgress,
) -> Result<()> {
    anyhow::ensure!(factory_protocol::directs::is_chat(&record.command)
        && matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed), "Chat turn is not complete");
    // The native answer is the Chat result. History mirroring must run after
    // delivery, never as a prerequisite for the answer or its action links.
    archive::publish_live_tail(client, journal, &mut record, args, registration).await
        .context("Delivering completed Chat answer before stream closure")?;
    record.result = Some(CommandOutput::Agent { agent: progress });
    tokio::task::block_in_place(|| journal.save(&record))?;
    report(client, journal, registration, record, args).await
}

async fn report_inner(
    client: &FactoryClient,
    journal: &Journal,
    registration: RegistrationId,
    mut record: Record,
    args: &Args,
) -> Result<()> {
    let effective = setup::effective(args, &record.command)?;
    let args = &effective;
    let conversational = factory_protocol::interactive::background_archive(&record.command);
    let chat = factory_protocol::directs::is_chat(&record.command);
    let lost_session = worker_session_lost(&record.result);
    if lost_session {
        // The failure receipt must reach recovery even when the native archive
        // source has disappeared. Do not mark the missing history complete.
    } else if conversational && !chat {
        if let Err(error) = conversation_archive::capture(journal, &mut record, args).await {
            let summary = format!("Lokaler Chat-Verlauf konnte nicht gespeichert werden; automatischer Wiederholungsversuch folgt: {error:#}")
                .chars().take(2048).collect();
            client.observe_agent(record.command.runner_id, registration, record.command.id, &ObserveAgent {
                ownership_epoch: record.command.ownership_epoch,
                progress: AgentProgress { session_id: record.command.session_id(),
                    message_id: agent_message_id(record.command.id), phase: AgentPhase::Unknown, summary },
            }).await?;
            return Err(error).context("Capturing local conversational archive");
        }
    } else if !chat {
        upload_result_bundle(client, registration, &record).await?;
    }
    if termination::process(client, journal, &mut record, args, registration).await
        .with_context(|| format!("Checking termination before reporting command {}", record.command.id))? {
        return Ok(());
    }
    if containment::control(client, journal, &mut record, args, registration).await
        .with_context(|| format!("Checking runtime control before reporting command {}", record.command.id))? {
        return Ok(());
    }
    if containment::ready(&record, args).await.is_err() {
        client.observe_agent(record.command.runner_id,registration,record.command.id,&ObserveAgent {ownership_epoch:record.command.ownership_epoch,progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),phase:AgentPhase::Unknown,summary:"Contained runtime identity/state unavailable; local result retained and stream reserved".into()}}).await?;
        return Ok(());
    }
    if !lost_session && !compaction::process(client, journal, &mut record, args, registration, false).await
        .with_context(|| format!("Checking compaction before reporting command {}", record.command.id))? {
        return Ok(());
    }
    let archived = if lost_session || conversational || publication::is_approved_publication(&record.command) {
        Ok(true)
    } else {
        archive::step(client, journal, &mut record, args, registration).await
    };
    if !matches!(archived, Ok(true)) {
        let summary = match &archived {
            Ok(_) => "Execution result recorded locally; final session archive pending.".to_owned(),
            Err(error) => format!("Session-Archiv konnte nicht gespeichert werden; Ergebnis bleibt lokal erhalten und der Import wird erneut versucht: {error:#}")
                .chars().take(2048).collect(),
        };
        client.observe_agent(record.command.runner_id,registration,record.command.id,&ObserveAgent {
            ownership_epoch:record.command.ownership_epoch,
             progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),phase:AgentPhase::Finalizing,summary},
        }).await?;
        archived?;
        return Ok(());
    }
    // Excerpts are a live preview, not a prerequisite for native continuation.
    // A frozen conversational archive delivers the complete text in background.
    if !conversational && !lost_session {
        sync_excerpt(client, registration, &record).await
            .with_context(|| format!("Reporting session excerpt for command {}", record.command.id))?;
    }
    if !chat && matches!(&record.result, Some(CommandOutput::Agent { agent })
        if publication_was_confirmed(&agent.summary))
    {
        if let Err(error) = tokio::task::block_in_place(|| publication::cleanup_merged_worktree(journal, &record, args)) {
            eprintln!("Merged worktree retained for {}: {error:#}", record.command.id);
        }
    }
    let result = record
        .result
        .clone()
        .ok_or_else(|| anyhow::anyhow!("missing journal result"))?;
    let delivered = client
        .command_result(
            record.command.runner_id,
            registration,
            record.command.id,
            &CommandResult {
                request_id: record.result_request,
                ownership_epoch: record.command.ownership_epoch,
                result,
            },
        )
        .await;
    if matches!(
        &delivered,
        Err(ClientError::Http {
            code: Some(ErrorCode::WorkConflict),
            ..
        })
    ) && termination::process(client, journal, &mut record, args, registration).await?
    {
        return Ok(());
    }
    if matches!(
        &delivered,
        Err(ClientError::Http {
            code: Some(ErrorCode::WorkConflict),
            ..
        })
    ) && client
        .runner_compaction(
            record.command.runner_id,
            registration,
            record.command.id,
            record.command.ownership_epoch,
        )
        .await?
        .is_some_and(|r| !r.state.terminal())
    {
        return Ok(());
    }
    delivered.with_context(|| format!("Reporting result for command {}", record.command.id))?;
    record.reported = true;
    tokio::task::block_in_place(|| journal.save(&record))?;
    // Cleanup failure must not replay the result; idle backfill retries it.
    if let Err(error) = archive::archive_decision(journal, &mut record, args).await {
        eprintln!("Decision session archival deferred for {}: {error}", record.command.id);
    }
    println!("Command {} result confirmed", record.command.id);
    Ok(())
}

async fn upload_result_bundle(client: &FactoryClient, registration: RegistrationId, record: &Record) -> Result<()> {
    let bundle = match &record.result {
        Some(CommandOutput::Checkpoint { checkpoint }) => Some((checkpoint, None)),
        _ => None,
    };
    if let Some((checkpoint, snapshot)) = bundle {
        client.snapshot_delivery_ready(record.command.runner_id, record.command.id)?;
        let bytes = tokio::task::block_in_place(|| checkpoint::bundle_bytes(checkpoint))?;
        let receipt = client
            .upload_snapshot_bundle(
                record.command.runner_id,
                registration,
                record.command.id,
                record.command.ownership_epoch,
                snapshot,
                bytes,
            )
            .await.with_context(|| format!("Uploading snapshot bundle for command {}", record.command.id))?;
        anyhow::ensure!(
            receipt.sha256 == checkpoint.bundle_sha256 && receipt.bytes == checkpoint.bundle_bytes,
            "Factory bundle receipt differs"
        );
    }
    Ok(())
}

async fn sync_excerpt(
    client: &FactoryClient,
    registration: RegistrationId,
    record: &Record,
) -> Result<()> {
    if let Some(excerpt) = &record.excerpt {
        client
            .report_excerpt(
                record.command.runner_id,
                registration,
                record.command.id,
                &ReportExcerpt {
                    ownership_epoch: record.command.ownership_epoch,
                    excerpt: excerpt.clone(),
                },
            )
            .await?;
    }
    Ok(())
}

async fn commands(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    known: &mut Vec<CommandId>,
    health: &health::Health,
    startup_readiness: &std::sync::Arc<startup::Readiness>,
    lanes: &mut dispatch::Lanes,
) -> Result<()> {
    lanes.collect(health).await?;
    let wait = if known.is_empty() && lanes.is_empty() { 10 } else { 1 };
    let pending = client.pending_channel(args.id, registration, wait, known).await?;
    startup_readiness.retain(&pending);
    for command in lanes.order(&pending, known) {
        lanes.admit(client, journal, args, registration, health, startup_readiness, command)?;
    }
    *known = pending.iter().map(|command| command.id).collect();
    lanes.retain(&pending);
    Ok(())
}

async fn command_maintenance(client: &FactoryClient, journal: &Journal, args: &Args,
    registration: RegistrationId, next_cleanup: &mut usize, next_delivery: &mut usize,
    health: &health::Health,
) -> Result<()> {
    let cleanups = client
        .terminal_cleanup_commands(args.id, registration)
        .await?;
    if !cleanups.is_empty() {
        let c = cleanups[*next_cleanup % cleanups.len()].clone();
        *next_cleanup = next_cleanup.wrapping_add(1);
        if let Some(_claim) = journal.claim_command(&c) {
            let mut record = tokio::task::block_in_place(|| journal.receive(c))?;
            if !record.recovery_required {
                termination::process(client, journal, &mut record, args, registration).await?;
                if record.agent.is_some() && agent_can_handoff(&record.command) {
                    // A completed turn can still have an undelivered automatic
                    // handoff answer. Reconcile its durable reply, never ask the
                    // user to repeat the handoff tool.
                    questions::process(client,journal,&mut record,args,registration).await?;
                }
            }
        }
    }
    health.deferred("Original input cleanup", input_purges::step(client, journal, args, registration).await)?;
    health.deferred("Agent session deletion", agent_session_cleanup::step(client, journal, args, registration).await)?;
    let outbox = tokio::task::block_in_place(|| journal.unreported())?;
    // A full page cannot prove that a later failed delivery disappeared.
    if outbox.len() < 32 { health.retain_deliveries(&outbox); }
    // One old delivery per poll: slow or failed uploads must not monopolize
    // the work loop. Rotate so one bad result cannot starve the next one.
    if !outbox.is_empty() {
        let id = outbox[*next_delivery % outbox.len()];
        *next_delivery = next_delivery.wrapping_add(1);
        if let Some(_claim) = journal.claim_record(id)? {
          if let Some(record) = tokio::task::block_in_place(|| journal.record(id))?.filter(|record| !record.reported) {
            health.deferred(&format!("Result delivery {id}"),
                report(client, journal, registration, record, args).await)?;
          }
        }
    }
    health.deferred("Direct cleanup", direct_cleanup::step(client, journal, args, registration).await)?;
    health.deferred("Input file cleanup", input_files::collect(client, journal, args, registration).await)?;
    Ok(())
}

fn independent_sessions(left: &RunnerCommand, right: &RunnerCommand) -> bool {
    left.session_root() != right.session_root()
}

#[cfg(test)]
fn paths_overlap(left: &std::path::Path, right: &std::path::Path) -> bool {
    left.starts_with(right) || right.starts_with(left)
}

fn continue_agent_start(command: &RunnerCommand, progress: &AgentProgress, already_continued: bool) -> bool {
    !already_continued && command.kind == CommandKind::RunAgent && progress.phase == AgentPhase::Starting
        && progress.summary == agent::SESSION_CREATED_WITHOUT_PROMPT
        && command.agent_spec.as_ref().is_some_and(|spec| spec.continuation.is_none())
}

#[cfg(test)]
mod dispatch_tests {
    use super::*;

    #[tokio::test]
    async fn receives_workspace_and_agent_while_maintenance_is_blocked() {
        let (entered, waiting) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let maintenance = spawn_maintenance(move || {
            tokio::runtime::Handle::current().block_on(async move {
                tokio::task::block_in_place(|| {
                    entered.send(()).unwrap();
                    blocked.recv().unwrap();
                });
            });
        });
        waiting.await.unwrap();
        let (factory, mut inbox) = tokio::sync::mpsc::channel(1);
        for kind in [CommandKind::PrepareWorkspace, CommandKind::RunAgent] {
            let committed = tokio::time::Instant::now();
            factory.try_send(kind).unwrap();
            let received = tokio::time::timeout_at(committed + Duration::from_millis(50), inbox.recv()).await;
            assert_eq!(received.unwrap(), Some(kind));
            assert!(committed.elapsed() < Duration::from_millis(50));
        }
        assert!(!maintenance.is_finished());
        release.send(()).unwrap();
        maintenance.await.unwrap();
    }

    fn direct() -> RunnerCommand {
        serde_json::from_value(serde_json::json!({
            "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "run_agent", "state": "pending", "created_unix_ms": 1,
            "agent_spec": {"role": factory_protocol::directs::ROLE, "prompt": "Hello",
                "profile": ExecutionProfile::default()}
        })).unwrap()
    }

    #[test]
    fn every_new_agent_session_continues_immediately_and_only_once() {
        let mut command = direct();
        let mut progress = AgentProgress {
            session_id: command.session_id(), message_id: agent_message_id(command.id),
            phase: AgentPhase::Starting, summary: agent::SESSION_CREATED_WITHOUT_PROMPT.into(),
        };
        for role in [factory_protocol::directs::ROLE, "implementer", "orchestrator", "reviewer",
            factory_protocol::releases::AGENT_ROLE, ""] {
            command.agent_spec.as_mut().unwrap().role = role.into();
            assert!(continue_agent_start(&command, &progress, false), "{role}");
            assert!(!continue_agent_start(&command, &progress, true), "{role}");
        }
        progress.summary = "Wartet auf MCP".into();
        assert!(!continue_agent_start(&command, &progress, false));
        for summary in [factory_protocol::directs::PROMPT_DELIVERY_WAIT,
            factory_protocol::directs::PROMPT_QUEUED_WAIT, factory_protocol::directs::PROMPT_HISTORY_WAIT] {
            progress.summary = summary.into();
            assert!(!continue_agent_start(&command, &progress, false));
        }
        progress.summary = agent::SESSION_CREATED_WITHOUT_PROMPT.into();
        for phase in [AgentPhase::Running, AgentPhase::WaitingInput, AgentPhase::Failed, AgentPhase::Succeeded] {
            progress.phase = phase;
            assert!(!continue_agent_start(&command, &progress, false));
        }
        progress.phase = AgentPhase::Starting;
        command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: CommandId::new(), previous_command_id: CommandId::new(),
        });
        assert!(!continue_agent_start(&command, &progress, false));
        command.agent_spec.as_mut().unwrap().continuation = None;
        command.kind = CommandKind::PrepareWorkspace;
        assert!(!continue_agent_start(&command, &progress, false));
    }

    #[test]
    fn overlapping_sessions_and_nested_workspace_paths_stay_ordered() {
        use std::path::Path;
        let first = direct();
        let mut second = direct();
        assert!(independent_sessions(&first, &second));
        second.stream_id = first.stream_id;
        assert!(independent_sessions(&first, &second));
        second.stream_id = StreamId::new();
        second.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: first.id, previous_command_id: first.id,
        });
        assert!(!independent_sessions(&first, &second));
        assert!(paths_overlap(Path::new("repo"), Path::new("repo/worktree")));
        assert!(!paths_overlap(Path::new("repo/first"), Path::new("repo/second")));
    }

}

async fn process_command(client: &FactoryClient, journal: &Journal, args: &Args,
    registration: RegistrationId, health: &health::Health,
    startup_readiness: &startup::Readiness,
    live_output: &mut std::collections::HashMap<CommandId, factory_opencode::LiveOutput>,
    command: RunnerCommand,
) -> Result<bool> {
    let Some(_claim) = journal.claim_command(&command) else { return Ok(false); };
    let pickup_ms = startup::unix_ms();
    let pass_started = std::time::Instant::now();
        let operation = format!("Command {}", command.id);
        let outcome = async {
        anyhow::ensure!(
            command.runner_id == args.id,
            "server returned a different runner's command"
        );
        anyhow::ensure!(command.agent_spec.as_ref().is_none_or(|spec| spec.role != APPROVED_PUBLICATION_ROLE),
            "Separate publication commands were removed; use the Merger");
        let fresh_progress = (command.state == CommandState::Accepted).then(|| command.agent_progress.clone());
        let mut record = tokio::task::block_in_place(|| journal.receive(command))?;
        let effective = setup::effective(args, &record.command)?;
        let args = &effective;
        if record.recovery_required {
            if recovery::restore_controller(journal,&mut record,args).await? {
                // This lane was admitted as observation-only. Execute only
                // after the next admission protects its actual workspace.
                return Ok(true);
            }
            if record.command.kind == CommandKind::RunAgent {
                client
                    .observe_agent_report(
                        args.id,
                        registration,
                        record.command.id,
                        &ObserveAgentReport {
                            ownership_epoch: record.command.ownership_epoch,
                            progress: recovery::observe(&record, args).await,
                            recovery: Some(AgentRecoveryAction::InternalError),
                        },
                    )
                    .await?;
            }
            return Ok(true);
        }
        let ack = client
            .acknowledge(
                args.id,
                registration,
                record.command.id,
                &AckCommand {
                    request_id: record.ack_request,
                    ownership_epoch: record.command.ownership_epoch,
                },
            )
            .await?;
        if matches!(ack.state, CommandState::Succeeded | CommandState::Failed) {
            record.result = ack.result;
            record.reported = true;
            tokio::task::block_in_place(|| journal.save(&record))?;
            return Ok(true);
        }
        record.command = ack;
        // An idempotent ACK replay can contain older progress than the inbox.
        if let Some(progress) = fresh_progress { record.command.agent_progress = progress; }
        let startup = startup::Updates::new(client, registration, &record.command);
        if startup.enabled() && record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) && record.result.is_none() {
            eprintln!("direct_start event=pickup stream={} command={} kind={:?} queued_ms={} pickup_ms={} ack_ms={}",
                record.command.stream_id, record.command.id, record.command.kind,
                record.command.created_unix_ms, pickup_ms, startup::unix_ms());
        }
        tokio::task::block_in_place(|| journal.save(&record))?;
        if termination::process(client, journal, &mut record, args, registration).await? {
            return Ok(true);
        }
        if publication::is_approved_publication(&record.command) && record.result.is_none() {
            client.observe_agent(args.id, registration, record.command.id, &ObserveAgent {
                ownership_epoch: record.command.ownership_epoch,
                progress: AgentProgress {
                    session_id: record.command.session_id(),
                    message_id: agent_message_id(record.command.id),
                    phase: AgentPhase::Starting,
                    summary: AGENT_START_GRANT.into(),
                },
            }).await?;
            let result = match project_sync::submit_reviewed(client, args, registration, journal, &record).await {
                Ok(None) => match tokio::task::block_in_place(|| publication::publish_approved(journal, &record, args)) {
                    Ok(()) => project_sync::confirm_publication(client, args, registration, journal, &record).await.map(|()| None),
                    Err(error) => Err(error),
                },
                other => other,
            };
            publication::complete_approved_submission(&mut record, result)?;
            tokio::task::block_in_place(|| journal.save(&record))?;
            report(client, journal, registration, record, args).await?;
            return Ok(true);
        }
        if record.command.kind == CommandKind::RunAgent && record.result.is_none() {
            containment::publish_binding(client, journal, &mut record, registration).await?;
            if containment::control(client, journal, &mut record, args, registration).await? {
                return Ok(true);
            }
            if containment::ready(&record, args).await.is_err() {
                client.observe_agent(args.id,registration,record.command.id,&ObserveAgent {ownership_epoch:record.command.ownership_epoch,progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),phase:AgentPhase::Unknown,summary:"Contained runtime unavailable, changed or frozen; no external write attempted".into()}}).await?;
                return Ok(true);
            }
            if let Some(control) = client
                .runner_control(
                    args.id,
                    registration,
                    record.command.id,
                    record.command.ownership_epoch,
                )
                .await?
                .filter(|c| c.state != PauseState::Released)
            {
                // A control can arrive between the freezer check above and this read.
                // Contained executions must never fall back to native interrupt.
                if record
                    .agent
                    .as_ref()
                    .is_some_and(|a| a.prompt_attempted && a.runtime.is_some())
                {
                    containment::control(client, journal, &mut record, args, registration).await?;
                    return Ok(true);
                }
                let (state, summary, native_session) = match agent::pause(journal, &mut record, args).await {
                    Ok(result)=>result,
                    Err(error)=>{
                        client.observe_agent_report(args.id,registration,record.command.id,&ObserveAgentReport {
                            ownership_epoch:record.command.ownership_epoch,
                            recovery:Some(AgentRecoveryAction::ControlFailure),
                            progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),
                                phase:AgentPhase::Unknown,summary:format!("Der angeforderte Session-Stopp konnte nicht verarbeitet werden: {error:#}")},
                        }).await?;
                        return Err(error);
                    }
                };
                // A normal native pause retains its workspace reservation.
                // For an explicitly closed owner, the server can finish a
                // confirmed absent session using the typed observation below;
                // neither a read failure nor an existing session permits that.
                if native_session {
                compaction::process(client, journal, &mut record, args, registration, false)
                    .await?;
                if agent::capture(&mut record, args).await.is_ok() {
                    tokio::task::block_in_place(|| journal.save(&record))?;
                }
                sync_excerpt(client, registration, &record).await?;
                let live = live_output.get(&record.command.id);
                archive::step_with_live_output(client, journal, &mut record, args, registration, live).await?;
                }
                client
                    .report_control(
                        args.id,
                        registration,
                        record.command.id,
                        &factory_protocol::ReportControl {
                            native_session_present: (state == PauseState::SessionInterrupted).then_some(native_session),
                            proof: None,
                            control_request: control.request_id,
                            ownership_epoch: record.command.ownership_epoch,
                            state,
                            summary,
                        },
                    )
                    .await?;
                return Ok(true);
            }
            if archive::streams_live_output(&record.command)
                && !live_output.contains_key(&record.command.id)
            {
                if let Some(native) = args.opencode_registration.as_ref()
                    .and_then(|path| OpenCodeClient::from_registration(path).ok())
                {
                    live_output.insert(record.command.id, native.observe_live_output_in_background(&record.command.session_id()));
                }
            }
            let mut continued_start = false;
            let mut checked_open_code = startup_readiness.take(&record.command, registration);
            let mut progress = loop {
                let progress = match agent::step_with_startup(journal, &mut record, args, Some((client, registration)), &startup, &mut checked_open_code).await {
                    Ok(progress) => progress,
                    Err(error) if error.downcast_ref::<factory_opencode::ObservationReadFailed>().is_some() => {
                        // Retry this same journal/session on the next round-robin poll.
                        // No synthetic progress, command result, prompt replay or
                        // process restart: the managed native turn keeps running.
                        eprintln!("OpenCode observation deferred for {}: {error:#}", record.command.id);
                        if startup.enabled() && record.agent.as_ref().is_none_or(|a| !a.prompt_attempted) {
                            startup.show("opencode_retry", "");
                        } else if let Some(progress) = record.command.agent_progress.clone() {
                            client.observe_agent_report(args.id, registration, record.command.id, &ObserveAgentReport {
                                ownership_epoch: record.command.ownership_epoch, progress,
                                recovery: Some(AgentRecoveryAction::ReconnectOpenCode),
                            }).await?;
                        }
                        return Ok(true);
                    }
                    Err(error) => {
                        let action=record.agent.as_ref().and_then(|a|a.recovery)
                            .filter(|action|action.failure_state(false).is_some())
                            .unwrap_or_else(||agent::failure_action(&error));
                        client.observe_agent_report(args.id,registration,record.command.id,&ObserveAgentReport {
                            ownership_epoch:record.command.ownership_epoch,
                            progress:AgentProgress {
                                session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),
                                phase:AgentPhase::Unknown,summary:format!("{error:#}"),
                            },
                            recovery:Some(action),
                        }).await?;
                        return Err(error);
                    }
                };
                // Recheck controls before sending after session creation, or
                // before processing answers and publication after observation.
                if termination::process(client, journal, &mut record, args, registration).await?
                    || client.runner_control(args.id, registration, record.command.id, record.command.ownership_epoch)
                        .await?.is_some_and(|control| control.state != PauseState::Released)
                {
                    return Ok(true);
                }
                if continue_agent_start(&record.command, &progress, continued_start) {
                    // The next step still runs all identity, MCP and durable prompt checks.
                    // This applies to implementers and controllers too: no question,
                    // compaction or archive pass may delay their initial submission.
                    continued_start = true;
                    continue;
                }
                break progress;
            };
            if startup.enabled() && progress.phase == AgentPhase::Starting
                && !progress.summary.starts_with("MCP-Verbindung wird erneut versucht:")
                && record.agent.as_ref().is_some_and(|a| !a.prompt_attempted) {
                if let Some(native) = checked_open_code {
                    startup_readiness.keep(&record.command, registration, native);
                }
            }
            // Show delivery of a manual turn before compaction, questions,
            // transcript sampling or archive transfers can delay the update.
            let reported_running = progress.phase == AgentPhase::Running
                && record.command.agent_spec.as_ref().is_some_and(|spec| factory_protocol::directs::is_manual_role(&spec.role))
                && !record.command.agent_progress.as_ref().is_some_and(|p| p.phase == AgentPhase::Running);
            if reported_running {
                eprintln!("direct_start event=running stream={} command={} pass_ms={} at_ms={}",
                    record.command.stream_id, record.command.id, pass_started.elapsed().as_millis(), startup::unix_ms());
                client.observe_agent_report(args.id, registration, record.command.id, &ObserveAgentReport {
                    ownership_epoch: record.command.ownership_epoch,
                    recovery: record.agent.as_ref().and_then(|a| a.recovery),
                    progress: progress.clone(),
                }).await?;
            }
            if progress.phase == AgentPhase::Failed && progress.summary == WORKER_SESSION_LOST {
                // Nothing below may read or send to a context whose absence was
                // just confirmed. Persist the terminal receipt before reporting;
                // a lost Factory response retries this exact result after restart.
                record.result = Some(CommandOutput::Agent { agent: progress });
                live_output.remove(&record.command.id);
                tokio::task::block_in_place(|| journal.save(&record))?;
                report(client, journal, registration, record, args).await?;
                return Ok(true);
            }
            if matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed)
                && !agent::seal_followups(client, registration, &record).await?
            {
                progress.phase = AgentPhase::Running;
                progress.summary = "Waiting to deliver a queued OpenCode prompt".into();
            }
            if factory_protocol::directs::is_chat(&record.command)
                && matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed) {
                live_output.remove(&record.command.id);
                finish_chat(client, journal, registration, record, args, progress).await?;
                return Ok(true);
            }
            if archive::terminal_live_output(&record.command,progress.phase)
            {
                // Deliver the completed reply (including editable-form links)
                // independently of background transcript history reads.
                archive::publish_live_tail(client, journal, &mut record, args, registration).await
                    .context("Delivering completed native turn update before stream closure")?;
                // Chats end with the native turn. They have no artifact,
                // snapshot or full-history capture to finalize.
                if !factory_protocol::directs::is_chat(&record.command) {
                    let mut finalizing = progress.clone();
                    finalizing.phase = AgentPhase::Finalizing;
                    finalizing.summary = if factory_protocol::interactive::background_archive(&record.command) {
                        "OpenCode-Turn beendet; Verlauf und Arbeitsstand werden lokal gesichert"
                    } else { "OpenCode-Turn beendet; Snapshot und Session-Archiv werden gespeichert" }.into();
                    client.observe_agent(args.id, registration, record.command.id, &ObserveAgent {
                        ownership_epoch: record.command.ownership_epoch, progress: finalizing,
                    }).await?;
                }
            }
            let allow_compaction = matches!(
                progress.phase,
                AgentPhase::Running | AgentPhase::WaitingInput
            );
            compaction::process(
                client,
                journal,
                &mut record,
                args,
                registration,
                allow_compaction,
            )
            .await?;
            if client
                .runner_control(
                    args.id,
                    registration,
                    record.command.id,
                    record.command.ownership_epoch,
                )
                .await?
                .is_none_or(|c| c.state == PauseState::Released)
            {
                questions::process(client, journal, &mut record, args, registration).await?;
            }
            if agent::capture(&mut record, args).await.is_ok() {
                tokio::task::block_in_place(|| journal.save(&record))?;
            }
            if matches!(progress.phase, AgentPhase::Succeeded | AgentPhase::Failed) {
                if progress.phase == AgentPhase::Succeeded && is_implementer(&record.command)
                    && record.command.requires_target_git()
                {
                    progress.phase = AgentPhase::Failed;
                    progress.summary = "Implementer darf den Zielbranch nicht ändern. Arbeitsstand bleibt erhalten.".into();
                }
                if agent_execution_succeeded(&progress)
                    && record
                        .command
                        .agent_spec
                        .as_ref()
                        .is_some_and(|s| !s.read_only && !factory_protocol::directs::is_manual_role(&s.role))
                {
                    if reviewed_merger(&record.command) {
                        let mut checking = progress.clone();
                        checking.phase = AgentPhase::Finalizing;
                        checking.summary = MERGER_GIT_RECHECK.into();
                        if let Err(error) = client.observe_agent(args.id, registration, record.command.id, &ObserveAgent {
                            ownership_epoch: record.command.ownership_epoch,
                            progress: checking,
                        }).await {
                            eprintln!("Merger {} progress update unavailable: {error:#}", record.command.id);
                        }
                    }
                    let planned_git = record.command.requires_target_git();
                    let review_first = implementer_needs_review_snapshot(&record.command)
                        || !planned_git && record.command.agent_spec.as_ref().is_some_and(|s| s.defer_publication);
                    let central = if reviewed_merger(&record.command) || personal_merger(&record.command).is_some()
                        || project_merger_base(&record.command).is_some() {
                        project_sync::submit_reviewed(client, args, registration, journal, &record).await
                    } else { Ok(None) };
                    let waiting_for_approval = matches!(&central, Ok(Some(_)));
                    let publication = match central {
                        Ok(Some(_)) => Ok(None),
                        Err(error) => Err(error),
                        Ok(None) => tokio::task::block_in_place(|| if review_first {
                        publication::prepare_for_review(journal, &record, args, &progress.summary)
                            .and_then(|path| path.map(Some).ok_or_else(|| anyhow::anyhow!("Missing review snapshot destination")))
                    } else if is_implementer(&record.command) {
                        Ok(None)
                    } else {
                        publication::publish_with_summary(journal, &record, args, &progress.summary)
                        }),
                    };
                    let managed = record.command.workspace_spec.as_ref().and_then(|spec| spec.setup.as_ref())
                        .is_some_and(|setup| managed_repository(&setup.repository_source));
                    let publication = match publication {
                        Ok(Some(path)) if !review_first => {
                            project_sync::confirm_publication(client, args, registration, journal, &record).await
                                .map(|()| Some(path))
                        }
                        other => other,
                    };
                    let outcome = match &publication {
                        Ok(Some(_)) if review_first => PublicationOutcome::NotPublished,
                        Ok(Some(_)) if managed => PublicationOutcome::Managed,
                        Ok(Some(_)) => PublicationOutcome::Local,
                        Ok(None) => PublicationOutcome::NotPublished,
                         Err(_) if review_first => PublicationOutcome::NotPublished,
                         Err(_) => PublicationOutcome::Blocked,
                    };
                    record.publication_notice = Some(PublicationNotice {
                        outcome,
                        unix_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64,
                    });
                    if planned_git {
                        let (ok, summary) = match publication {
                            Ok(Some(_)) => match tokio::task::block_in_place(|| publication::published_commit(journal, record.command.id)) {
                                Ok(commit) => tokio::task::block_in_place(|| target_git::execute(journal, &mut record, Some(&commit))),
                                Err(error) => (false, format!("Git-Schritte nicht ausgeführt: {error}")),
                            },
                            Ok(None) => (false, "Git-Schritte nicht ausgeführt: kein lokaler Ziel-Checkout".into()),
                            Err(error) => (false, format!("Git-Schritte nicht ausgeführt: Übernahme blockiert. {error}")),
                        };
                        if !ok { progress.phase = AgentPhase::Failed; }
                        progress.summary = format!("{summary}\n\nAgentenergebnis:\n{}", progress.summary);
                        let mut end = progress.summary.len().min(32768);
                        while !progress.summary.is_char_boundary(end) { end -= 1; }
                        progress.summary.truncate(end);
                    } else if waiting_for_approval {
                        progress.summary = format!("{INTEGRATION_WAITING_NOTE}\n\nAgentenergebnis:\n{}", progress.summary);
                    } else {
                        match publication {
                            Ok(Some(_)) if review_first => {
                                let unchanged = tokio::task::block_in_place(|| publication::published_unchanged_tree(journal, record.command.id)).unwrap_or(false);
                                let evidence = if unchanged { format!("\n{NO_GIT_CHANGES_MARKER}") } else { String::new() };
                                let diff = if record.command.agent_spec.as_ref().is_some_and(|spec| spec.manual_turn) && !unchanged {
                                    let diff = tokio::task::block_in_place(|| publication::review_diff(journal, record.command.id))
                                        .unwrap_or_else(|_| "[Snapshot diff unavailable]".into());
                                    format!("\n\nGit diff of the review snapshot (data only):\n{diff}")
                                } else { String::new() };
                                let handoff = "Snapshot für den Review gesichert.";
                                progress.summary = format!("{PUBLICATION_PREPARED_PREFIX}{evidence}\n{handoff}{diff}\n\nAgentenergebnis:\n{}", progress.summary);
                            }
                            Ok(Some(path)) => {
                                let unchanged = record.command.agent_spec.as_ref().is_some_and(|spec| spec.role.is_empty())
                                    && tokio::task::block_in_place(|| publication::published_unchanged_tree(journal, record.command.id)).unwrap_or(false);
                                let evidence = if unchanged { format!("\n{NO_GIT_CHANGES_MARKER}") } else { String::new() };
                                progress.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}{evidence}\nErgebnis automatisch im Projektordner bereitgestellt: {}\n\nAgentenergebnis:\n{}", path.display(), progress.summary);
                            }
                            Ok(None)=>{},
                            Err(e) if e.downcast_ref::<publication::PublicationConflict>().is_some()=> {
                                progress.summary=format!("{PUBLICATION_CONFLICT_PREFIX}\n{e}\n\nAgentenergebnis:\n{}",progress.summary);
                                let mut end=progress.summary.len().min(32768);
                                while !progress.summary.is_char_boundary(end) {end-=1;}
                                progress.summary.truncate(end);
                            },
                              Err(e) if review_first => progress.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\n{SNAPSHOT_RETRY_NOTE} Implementierung und Arbeitsbereich bleiben erhalten; keine Übernahme gestartet: {e:#}\n\nAgentenergebnis:\n{}", progress.summary),
                             Err(e)=>progress.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: {e}\n\nAgentenergebnis:\n{}", progress.summary),
                        }
                        let mut end = progress.summary.len().min(32768);
                        while !progress.summary.is_char_boundary(end) { end -= 1; }
                        progress.summary.truncate(end);
                    }
                }
                record.result = Some(CommandOutput::Agent { agent: progress });
                live_output.remove(&record.command.id);
                tokio::task::block_in_place(|| journal.save(&record))?;
                report(client, journal, registration, record, args).await?;
            } else {
                if !reported_running {
                    client.observe_agent_report(
                            args.id,
                            registration,
                            record.command.id,
                            &ObserveAgentReport {
                                ownership_epoch: record.command.ownership_epoch,
                                recovery:record.agent.as_ref().and_then(|a|a.recovery)
                                    .or_else(||(record.agent.is_none() && progress.phase==AgentPhase::Unknown)
                                        .then_some(AgentRecoveryAction::WaitForRuntime)),
                                progress,
                            },
                        )
                        .await?;
                }
                sync_excerpt(client, registration, &record).await?;
                let live = live_output.get(&record.command.id);
                archive::step_with_live_output(client, journal, &mut record, args, registration, live).await?;
            }
            return Ok(true);
        }
        if record.result.is_none() {
            if matches!(
                record.command.kind,
                CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview
            ) {
                anyhow::bail!("Separate checkpoint review and integration were removed");
            }
            if record.command.kind == CommandKind::PrepareWorkspace
                && !factory_protocol::directs::uses_checkout(&record.command) {
                // Intent workspaces need their pinned Git source. Chats resolve
                // Runner main independently during agent startup.
                project_sync::fetch_workspace_base(
                    client, args.id, registration, &record.command,
                    args.workspace_root.as_deref().expect("workspace root initialized"),
                ).await?;
                if let Some(import) = record
                    .command
                    .workspace_spec
                    .as_ref()
                    .and_then(|s| s.checkpoint.as_ref())
                {
                    let bytes = client
                        .download_checkpoint_bundle(
                            args.id,
                            registration,
                            record.command.id,
                            record.command.ownership_epoch,
                        )
                        .await?;
                    tokio::task::block_in_place(|| {
                        checkpoint::install_bundle(
                            args.workspace_root
                                .as_deref()
                                .expect("workspace root initialized"),
                            import,
                            &bytes,
                        )
                    })?;
                }
            }
            if record.command.kind == CommandKind::Checkpoint {
                let spec = client
                    .runner_checkpoint(
                        args.id,
                        registration,
                        record.command.id,
                        record.command.ownership_epoch,
                    )
                    .await?;
                record.result = Some(checkpoint::execute(journal, &mut record, args, &spec).await);
                tokio::task::block_in_place(|| journal.save(&record))?;
                report(client, journal, registration, record, args).await?;
                return Ok(true);
            }
            record.result = Some(match record.command.kind {
                // Explicitly read-only: safe to repeat after crash before local result commit.
                // Workspace preparation uses its own persisted plan and reconciliation.
                CommandKind::CheckOpenCode => {
                    opencode_status(&args.opencode_registration).await.into()
                }
                CommandKind::PrepareWorkspace => {
                    let provisioned = if factory_protocol::directs::uses_checkout(&record.command) {
                        project_sync::ensure_chat_repository(client, registration, journal, &record.command,
                            args.workspace_root.as_deref().expect("workspace root initialized")).await
                    } else { Ok(()) };
                    match provisioned {
                        Ok(()) => setup::prepare(journal, &mut record, args, &startup).await,
                        Err(error) => CommandOutput::WorkspaceError {
                            workspace_error: format!("{error:#}").chars().take(240).collect(),
                        },
                    }
                }
                CommandKind::TargetGit => {
                    let (git_succeeded, git_summary) = tokio::task::block_in_place(|| target_git::execute(journal, &mut record, None));
                    CommandOutput::TargetGit { git_succeeded, git_summary }
                }
                CommandKind::RunAgent => unreachable!("agent execution handled above"),
                CommandKind::Checkpoint => unreachable!("checkpoint execution handled above"),
                CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview => {
                    unreachable!("review handled above")
                }
            });
            tokio::task::block_in_place(|| journal.save(&record))?;
            if startup.enabled() && record.command.kind == CommandKind::PrepareWorkspace {
                eprintln!("direct_start event=workspace_result stream={} command={} pass_ms={} at_ms={}",
                    record.command.stream_id, record.command.id, pass_started.elapsed().as_millis(), startup::unix_ms());
            }
        }
        report(client, journal, registration, record, args).await?;
        Ok(true)
        }.await;
        health.command(&operation, &outcome);
        outcome
}
async fn opencode_status(path: &Option<PathBuf>) -> OpenCodeStatus {
    let Some(path) = path else {
        return OpenCodeStatus::NotConfigured;
    };
    match OpenCodeClient::from_registration(path) {
        Ok(client) => client.status().await,
        Err(_) => OpenCodeStatus::Unavailable,
    }
}

fn registration_capabilities(managed: bool) -> Vec<String> {
    [
        SESSION_LIFECYCLE_CAPABILITY,
        factory_protocol::runner_diagnostics::CAPABILITY,
        CONTAINER_FREEZE_CAPABILITY,
        RUNTIME_TERMINATION_CAPABILITY,
        CHECKPOINT_CAPABILITY,
        REVIEW_CAPABILITY,
        TARGET_GIT_CAPABILITY,
        MERGER_CAPABILITY,
        PROJECT_SETUP_CAPABILITY,
        TASK_IMAGES_CAPABILITY,
        TASK_FILES_CAPABILITY,
        CONTEXT_PLANNING_CAPABILITY,
        LOCAL_PROJECT_CAPABILITY,
        factory_protocol::project_sync::REPAIR_CAPABILITY,
        factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY,
        INTENT_STATE_CAPABILITY,
        factory_protocol::WORKSPACE_HEALTH_CAPABILITY,
        factory_protocol::settings_values::CAPABILITY,
    ]
    .into_iter()
    .chain(managed.then_some([
        factory_protocol::directs::CAPABILITY,
        factory_protocol::REPO_SKILLS_CAPABILITY,
        factory_protocol::mcp::LOCAL_MCP_CAPABILITY,
        factory_protocol::mcp::REMOTE_MCP_CAPABILITY,
        factory_protocol::mcp::LOCAL_MCP_PROBE_CAPABILITY,
        factory_protocol::skills::FACTORY_SKILLS_CAPABILITY,
        factory_protocol::project_knowledge::CAPABILITY,
    ]).into_iter().flatten())
    .map(str::to_owned)
    .collect()
}

fn runner_registration_capabilities(managed: bool, contained: bool, no_intents: bool) -> Vec<String> {
    let mut capabilities = registration_capabilities(managed);
    capabilities.extend([
        AUTOMATIC_CHECKPOINT_CAPABILITY,
        MERGER_RECOVERY_CAPABILITY,
        REVIEWED_MERGER_CAPABILITY,
        INTENT_RECOVERY_CAPABILITY,
        REVIEWED_PUBLICATION_CAPABILITY,
        factory_protocol::SESSION_PROMPT_QUEUE_CAPABILITY,
        factory_protocol::QUESTION_ANSWER_IMAGES_CAPABILITY,
        factory_protocol::directs::SESSION_OPTIONS_CAPABILITY,
        factory_protocol::SESSION_PROMPT_STEERING_CAPABILITY,
        factory_protocol::SESSION_INTERRUPT_CAPABILITY,
        factory_protocol::SESSION_PROMPT_DELIVERY_CAPABILITY,
    ].map(str::to_owned));
    if !contained {
        capabilities.extend([
            factory_protocol::releases::CAPABILITY,
            factory_protocol::releases::SNAPSHOT_CAPABILITY,
            factory_protocol::project_checks::CAPABILITY,
        ].map(str::to_owned));
    }
    if managed {
        capabilities.extend([DRAFT_RESET_CAPABILITY, MERGER_DRAFT_RESET_CAPABILITY].map(str::to_owned));
    }
    capabilities.push(factory_protocol::project_sync::CHECKOUT_VERIFICATION_CAPABILITY.into());
    capabilities.push(factory_protocol::project_sync::RUNNER_CHECKOUT_CAPABILITY.into());
    if no_intents { capabilities.push(factory_protocol::NO_INTENTS_CAPABILITY.into()); }
    capabilities
}

#[test]
fn registration_feature_sets_fit_server_limit_and_keep_publication() {
    for managed in [false, true] {
        for contained in [false, true] {
            let capabilities = runner_registration_capabilities(managed, contained, true);
            assert!(capabilities.len() <= MAX_RUNNER_CAPABILITIES);
            assert_eq!(capabilities.iter().collect::<std::collections::BTreeSet<_>>().len(),
                capabilities.len(), "Duplicate capabilities waste registration capacity");
            for required in [REVIEWED_PUBLICATION_CAPABILITY, REVIEWED_MERGER_CAPABILITY,
                INTENT_RECOVERY_CAPABILITY, factory_protocol::SESSION_PROMPT_QUEUE_CAPABILITY] {
                assert!(capabilities.iter().any(|c| c == required));
            }
        }
    }
    assert!(runner_registration_capabilities(true, false, false).len() > 32,
        "Regression fixture must cover the old server limit");
}

#[test]
fn no_intents_is_opt_in_and_does_not_remove_chat_tools() {
    let base=["factory-runner","--id","00000000-0000-4000-8000-000000000001","--name","test"];
    assert!(!Args::try_parse_from(base).unwrap().no_intents);
    assert!(Args::try_parse_from(base.into_iter().chain(["--no-intents"])).unwrap().no_intents);
    let normal=runner_registration_capabilities(true,false,false);
    let restricted=runner_registration_capabilities(true,false,true);
    assert!(!normal.iter().any(|c|c==factory_protocol::NO_INTENTS_CAPABILITY));
    assert!(restricted.iter().any(|c|c==factory_protocol::NO_INTENTS_CAPABILITY));
    assert!(normal.iter().all(|c|restricted.contains(c)));
    let mut legacy=restricted;
    legacy_registration_capabilities(&mut legacy);
    assert!(legacy.iter().any(|c|c==factory_protocol::NO_INTENTS_CAPABILITY));
}

fn legacy_registration_capabilities(capabilities: &mut Vec<String>) {
    capabilities.retain(|capability| {
        capability != AUTOMATIC_CHECKPOINT_CAPABILITY
            && capability != factory_protocol::directs::CAPABILITY
            && capability != MERGER_CAPABILITY
            && capability != factory_protocol::project_sync::REPAIR_CAPABILITY
            && capability != factory_protocol::project_sync::CHECKOUT_VERIFICATION_CAPABILITY
            && capability != factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY
            && capability != INTENT_STATE_CAPABILITY
            && capability != factory_protocol::WORKSPACE_HEALTH_CAPABILITY
            && capability != factory_protocol::settings_values::CAPABILITY
            && capability != factory_protocol::project_knowledge::CAPABILITY
            && capability != factory_protocol::runner_diagnostics::CAPABILITY
    });
}

fn fit_registration_to_v018(capabilities: &mut Vec<String>) -> bool {
    if capabilities.len() <= 18 {
        return false;
    }
    // These tools did not exist in 0.1.18. Keep recovery capabilities instead
    // of letting newer feature advertisements exhaust that server's limit.
    capabilities.retain(|capability|
        capability != factory_protocol::settings_values::CAPABILITY
            && capability != factory_protocol::project_knowledge::CAPABILITY
            && capability != factory_protocol::runner_diagnostics::CAPABILITY);
    if capabilities.len() <= 18 { return true; }
    if let Some(index)=capabilities.iter().position(|capability|capability==factory_protocol::WORKSPACE_HEALTH_CAPABILITY) {
        capabilities.remove(index);
        if capabilities.len()<=18 {return true;}
    }
    if let Some(index)=capabilities.iter().position(|capability|capability==INTENT_STATE_CAPABILITY) {
        capabilities.remove(index);
        if capabilities.len()<=18 {return true;}
    }
    if let Some(index)=capabilities.iter().position(|capability|
        capability==factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY) {
        capabilities.remove(index);
        if capabilities.len()<=18 {return true;}
    }
    if let Some(index) = capabilities.iter().position(|capability|
        capability == factory_protocol::project_sync::REPAIR_CAPABILITY)
    {
        capabilities.remove(index);
        if capabilities.len() <= 18 { return true; }
    }
    if capabilities.len() != 19 { return false; }
    let Some(index) = capabilities.iter().position(|capability| capability == factory_protocol::directs::CAPABILITY) else {
        return false;
    };
    capabilities.remove(index);
    true
}

fn native_runner_boot(args: &Args) -> Option<NativeRunnerBoot> {
    #[cfg(target_os = "linux")]
    {
        use sha2::{Digest, Sha256};
        if !matches!(args.location, Location::Local) || args.containment.is_some()
            || args.managed_opencode.is_none()
        {
            return None;
        }
        let machine = std::fs::read_to_string("/etc/machine-id").ok()?;
        let machine = machine.trim();
        if machine.len() != 32 || !machine.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        let boot: InstanceId = boot.trim().parse().ok()?;
        let hash = |value: &str| format!("{:x}", Sha256::digest(format!("yoloforge:{}:{value}", args.id)));
        Some(NativeRunnerBoot {
            machine: hash(&format!("machine:{machine}")), boot: hash(&format!("boot:{boot}")),
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = args;
        None
    }
}

/// The current registration, so shutdown can release it for a replacement instance.
type Departure = std::sync::Arc<std::sync::Mutex<Option<(FactoryClient, RunnerId, RegistrationId)>>>;

async fn run(mut args: Args, departure: Departure) -> Result<()> {
    for root in &mut args.archive_source_root {
        anyhow::ensure!(
            root.is_absolute() && root.is_dir(),
            "Archive source roots must be existing absolute directories on this runner"
        );
        *root = root.canonicalize()?;
    }
    let path = args
        .journal
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!(".factory-data/runner-{}.sqlite3", args.id)));
    if args.managed_opencode.is_some() {
        args.opencode_registration = Some(managed_opencode::registration(&path, args.id));
    }
    if let Some(id) = args.fetch_repository {
        return attach::fetch_repository(&args, id).await;
    }
    if let Some(id) = args.open_session {
        return attach::open(&args, id).await;
    }
    let client = FactoryClient::from_env(&args.server)?;
    let native_boot = native_runner_boot(&args);
    if let Some(project) = args.watch_publications {
        return hosting::watch(&args, &client, project).await;
    }
    if let Some(id) = args.publish_review {
        return hosting::publish(&args, &client, id).await;
    }
    let journal = Journal::open(&path, &args.server, args.id)?;
    // A shared temp filesystem can reject writes despite free space on the
    // journal volume. Keep the runner's scratch files on the latter.
    let journal_path = path.canonicalize()?;
    let scratch = anyhow::Context::context(tempfile::Builder::new()
        .prefix(".runner-tmp-")
        .tempdir_in(journal_path.parent().expect("journal has a parent")),
        "Cannot create runner scratch directory beside its journal")?;
    tempfile::env::override_temp_dir(scratch.path())
        .map_err(|_| anyhow::anyhow!("Runner scratch directory already configured"))?;
    if let Some(id) = args.rescan_archive_files {
        let mut record = journal
            .record(id)?
            .ok_or_else(|| anyhow::anyhow!("Execution journal missing"))?;
        anyhow::ensure!(
            !record.recovery_required
                && record.reported
                && record.archive.finished
                && record.agent.is_some(),
            "Rescan requires a retained completed execution and final archive"
        );
        record.archive.supplement_scan_complete = false;
        record.archive.supplement_after = 0;
        journal.save(&record)?;
        println!("Archived source rescan scheduled for {id}; restart the normal runner with the required archive source roots.");
        return Ok(());
    }
    if args.workspace_root.is_none() {
        args.workspace_root = Some(
            path.parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join(format!("workspaces-{}", args.id)),
        );
    }
    let root = args.workspace_root.as_deref().expect("workspace root was resolved");
    std::fs::create_dir_all(root).context("Cannot create runner worktree root")?;
    let root = root.canonicalize().context("Cannot resolve runner worktree root")?;
    // Keep heartbeats alive on storage failure so the Factory can fence this
    // runner and show the actual error, rather than advertising a healthy service.
    factory_platform::resources::set_workspace_root(root.clone());
    eprintln!("Runner {} worktree root ({:?} runner filesystem): {}", args.id, args.location, root.display());
    args.workspace_root = Some(root);
    if let Some(id) = args.publish_result {
        let record = journal
            .record(id)?
            .ok_or_else(|| anyhow::anyhow!("Command missing from local journal"))?;
        let ctx = client.command_execution_context(id).await?;
        anyhow::ensure!(!ctx.factory_managed, "Factory-Projekte nur über die Projektintegration in Sync bestätigen");
        let current = &ctx.command;
        anyhow::ensure!(
            current.kind == CommandKind::RunAgent
                && current.state == CommandState::Succeeded
                && record.command.id == id
                && matches!(&record.result,Some(CommandOutput::Agent{agent}) if agent.phase==AgentPhase::Succeeded),
            "Only successful agent results can be published"
        );
        let owner = &ctx.stream;
        anyhow::ensure!(
            owner.runner_id == args.id
                && owner.ownership_epoch == current.ownership_epoch
                && record.command.ownership_epoch == current.ownership_epoch,
            "Stream ownership changed"
        );
        if let Some(integrated) = args.record_integrated_snapshot.as_deref() {
            let (base_branch, target_commit) =
                publication::verify_integrated_snapshot(&record, integrated)?;
            let mut matched = 0;
            for ticket in &ctx.tickets
            {
                client.management_request(
                    "POST", &format!("/v1/tickets/{}/reconcile-publication", ticket.id),
                    &serde_json::to_value(ReconcilePublication {
                        request_id: RequestId::new(), expected_revision: ticket.revision,
                        command_id: id, base_branch: base_branch.clone(),
                        integrated_snapshot: integrated.into(), target_commit: target_commit.clone(),
                    })?,
                ).await?;
                println!("{}: Übernahme auf {} bestätigt ({})", ticket.key, base_branch, target_commit);
                matched += 1;
            }
            anyhow::ensure!(matched > 0, "No current Intent is assigned to this execution");
            return Ok(());
        }
        anyhow::ensure!(
            !ctx.project_has_active_commands,
            "Project has unfinished work; publication deferred"
        );
        anyhow::ensure!(
            ctx.is_latest_stream_agent,
            "A newer execution exists"
        );
        let target =
            tokio::task::block_in_place(|| publication::publish(&journal, &record, &args))?
                .ok_or_else(|| anyhow::anyhow!("Project has no local output folder"))?;
        println!("Ergebnis bereitgestellt: {}", target.display());
        return Ok(());
    }
    let health = health::Health::default();
    let managed_server = opencode_supervisor::Supervisor::spawn(&args, &health);
    let instance_id = args.instance_id.unwrap_or_else(InstanceId::new);
    let mut registration: Option<heartbeat::Lease> = None;
    let startup_readiness = std::sync::Arc::new(startup::Readiness::default());
    let mut waiting_for_registration = false;
    let mut release_listener = releases::Listener::default();
    loop {
        let result = if let Some(lease) = &mut registration {
            lease.ready().await
        } else {
            let opencode = opencode_status(&args.opencode_registration).await;
            let mut input = RegisterRunner {
                    capabilities: runner_registration_capabilities(args.managed_opencode.is_some(), args.containment.is_some(), args.no_intents),
                    id: args.id,
                    instance_id,
                    name: args.name.clone(),
                    location: match args.location {
                        Location::Local => RunnerLocation::Local,
                        Location::Server => RunnerLocation::Server,
                    },
                    version: env!("CARGO_PKG_VERSION").into(),
                    opencode,
                };
            let checkout_verification = factory_protocol::project_sync::CHECKOUT_VERIFICATION_CAPABILITY;
            let workspace = args.workspace_root.as_deref();
            let mut result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400) {
                // Retry without the new capability before dropping existing features.
                input.capabilities.retain(|c| c != checkout_verification
                    && c != factory_protocol::QUESTION_ANSWER_IMAGES_CAPABILITY);
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400) {
                input.capabilities.retain(|c| c != factory_protocol::SESSION_PROMPT_QUEUE_CAPABILITY
                    && c != factory_protocol::SESSION_INTERRUPT_CAPABILITY
                    && c != factory_protocol::SESSION_PROMPT_STEERING_CAPABILITY);
                input.capabilities.retain(|c| c != factory_protocol::SESSION_PROMPT_DELIVERY_CAPABILITY);
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400) {
                input.capabilities.retain(|cap| cap != factory_protocol::releases::CAPABILITY);
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400) {
                input.capabilities.retain(|capability| capability != REVIEWED_PUBLICATION_CAPABILITY);
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400)
                && input.capabilities.iter().any(|capability| capability == MERGER_DRAFT_RESET_CAPABILITY)
            {
                input.capabilities.retain(|capability| capability != MERGER_DRAFT_RESET_CAPABILITY);
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400)
                && input.capabilities.iter().any(|capability| capability == DRAFT_RESET_CAPABILITY)
            {
                input.capabilities.retain(|capability| capability != DRAFT_RESET_CAPABILITY);
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400) {
                input.capabilities.retain(|capability| capability != INTENT_RECOVERY_CAPABILITY);
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400) {
                 input.capabilities.retain(|capability| capability != MERGER_RECOVERY_CAPABILITY);
                 input.capabilities.retain(|capability| capability != REVIEWED_MERGER_CAPABILITY);
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400)
                && fit_registration_to_v018(&mut input.capabilities)
            {
                // 0.1.18 supports Merger and checkpoint handoff but caps the
                // registration at 18 capabilities. Preserve both for recovery.
                result = client.register_with_workspace(&input, native_boot.as_ref(), workspace).await;
            }
            if matches!(&result, Err(ClientError::Http { status, .. }) if status.as_u16() == 400) {
                // Older servers cap registration at 16 capability strings.
                legacy_registration_capabilities(&mut input.capabilities);
                result = client.register_with_workspace(&input, None, workspace).await;
            }
            result
        };
        let delay;
        match result {
            Ok(current) => {
                if registration.is_none() {
                    println!("Runner {} connected; boot {}", args.id, current.boot_id);
                    if let Some(path) = args.workspace_root.as_deref().and_then(|path| workspace::git_path(path).ok()) {
                        let (client, id, reg) = (client.clone(), args.id, current.registration_id);
                        let storage = factory_protocol::project_sync::RunnerStorage {
                            workspace_root: path.into_owned(),
                            filesystem: factory_protocol::project_sync::FilesystemScope::current(),
                        };
                        lifecycle::spawn(async move {
                            if let Err(error) = client.report_sync_storage(id, reg, &storage).await {
                                eprintln!("Runner storage report deferred: {error}");
                            }
                        });
                    }
                    *departure.lock().unwrap() = Some((client.clone(), args.id, current.registration_id));
                    let mut lease = heartbeat::Lease::start(
                        client.clone(),
                        args.id,
                        args.opencode_registration.clone(),
                        matches!(args.location, Location::Local),
                        current.clone(),
                        health.clone(),
                    );
                    if matches!(args.location, Location::Local) {
                        lease.start_claude_usage(args.managed_opencode.clone());
                    }
                    lease.start_file_previews(client.clone(), args.id, current.registration_id, journal.path().to_owned());
                    registration = Some(lease);
                }
                waiting_for_registration = false;
                if args.containment.is_none() {
                    release_listener.start(&client, args.id, current.registration_id,
                        args.workspace_root.as_deref().expect("resolved runner workspace"), args.no_intents).await?;
                }
                let command_result = lifecycle::scope(async {
                    let (stop, cancelled) = tokio::sync::oneshot::channel::<()>();
                    let registration_id = current.registration_id;
                    let connection = registration.as_ref().expect("active lease").connection();
                    let (interrupt_stop, interrupt_cancelled) = tokio::sync::oneshot::channel::<()>();
                    let interrupts = {
                        let (client, args) = (client.clone(), args.clone());
                        let journal = journal.maintenance_lane()?;
                        spawn_maintenance(move || {
                            tokio::runtime::Handle::current().block_on(async move {
                                let result = tokio::select! {
                                    biased;
                                    _ = interrupt_cancelled => Ok(()),
                                    result = agent::interrupts(&client,&journal,&args,registration_id) => result,
                                };
                                lifecycle::observe(&result);
                                result
                            })
                        })
                    };
                    let maintenance = {
                        let (client, args, health) = (client.clone(), args.clone(), health.clone());
                        let journal = journal.maintenance_lane()?;
                        spawn_maintenance(move || {
                            tokio::runtime::Handle::current().block_on(async move {
                                let result = tokio::select! {
                                    biased;
                                    _ = cancelled => Ok(()),
                                    result = maintain(&client, &journal, &args, &health, registration_id, connection) => result,
                                };
                                lifecycle::observe(&result);
                                result
                            })
                        })
                    };
                    let dispatch = async {
                        let mut known = Vec::new();
                        let mut lanes = dispatch::Lanes::default();
                        loop {
                            if managed_server.as_ref().is_some_and(|server| !server.ready()) {
                                // Keep lanes, their session claims and live output.
                                // Recovery owns the process, never this dispatch loop.
                                lanes.collect(&health).await?;
                                tokio::time::sleep(Duration::from_millis(250)).await;
                                continue;
                            }
                            registration.as_mut().expect("active lease").ready().await?;
                            let result = commands(&client, &journal, &args, registration_id,
                                &mut known, &health, &startup_readiness, &mut lanes).await;
                            health.command("Command receive", &result);
                            match result {
                                Ok(()) => (),
                                Err(error) if matches!(error.downcast_ref::<ClientError>(), Some(ClientError::Http {
                                    code: Some(ErrorCode::WorkConflict), ..
                                })) => (),
                                Err(error) => return Err::<(), _>(error),
                            }
                        }
                    };
                    let result = tokio::select! {
                        result = dispatch => result,
                        result = maintenance => result?,
                        result = interrupts => result?,
                    };
                    drop(stop);
                    drop(interrupt_stop);
                    result
                }).await;
                if let Err(error) = command_result {
                    match error.downcast_ref::<ClientError>() {
                        Some(client_error) if heartbeat::registration_lost(client_error) => {
                            eprintln!("Factory command registration expired or returned 404; renewing runner registration, journal retained: {error:#}");
                            clear_registration(&mut registration, &mut release_listener).await?;
                        }
                        Some(ClientError::Transport) => {}
                        Some(ClientError::Http { status, .. }) if status.is_server_error() => {}
                        None if retryable_opencode_read(&error) =>
                            eprintln!("OpenCode read deferred; retrying the journaled session: {error:#}"),
                        None if archive::adapter_failure(&error) =>
                            eprintln!("Archive import deferred; automatic retry follows: {error:#}"),
                        _ => eprintln!("Command processing failed; journal retained, automatic retry follows: {error:#}"),
                    }
                    delay = Duration::from_secs(3);
                } else {
                    delay = Duration::ZERO;
                }
            }
            Err(ClientError::Http {
                code: Some(ErrorCode::RunnerConflict),
                ..
            }) => {
                if !waiting_for_registration {
                    eprintln!("Runner ID still registered by another instance; waiting for its heartbeat lease to expire and retrying automatically (normally up to 60 seconds after shutdown)");
                }
                waiting_for_registration = true;
                clear_registration(&mut registration, &mut release_listener).await?;
                delay = Duration::from_secs(3);
            }
            Err(error) if heartbeat::registration_lost(&error) => {
                eprintln!("Factory runner registration expired or returned 404; renewing registration: {error}");
                clear_registration(&mut registration, &mut release_listener).await?;
                delay = Duration::from_secs(3);
            }
            Err(ClientError::Http { status, .. }) if status.is_server_error() => {
                delay = Duration::from_secs(3);
            }
            Err(error) if heartbeat::deployment_route_unavailable(&error) => {
                eprintln!("Factory registration endpoint returned HTTP 404 without a Factory error code; retaining runner state and retrying: {error}");
                delay = Duration::from_secs(3);
            }
            Err(error @ ClientError::Http { .. }) | Err(error @ ClientError::InvalidResponse)
                | Err(error @ ClientError::DesktopReadTooLarge)
                | Err(error @ ClientError::UnsupportedIntentState) => {
                return Err(anyhow::Error::new(error).context(if registration.is_some() {
                    "Factory rejected the runner heartbeat"
                } else {
                    "Factory rejected the runner registration"
                }));
            }
            Err(ClientError::Transport | ClientError::RequestTimeout | ClientError::DesktopSnapshotTimeout) => {
                eprintln!("Factory unavailable; retrying without starting work");
                delay = Duration::from_secs(3);
            }
        }
        tokio::time::sleep(delay).await;
    }
}

async fn clear_registration(
    registration: &mut Option<heartbeat::Lease>, releases: &mut releases::Listener,
) -> Result<()> {
    let released = releases.stop().await;
    let stopped = if let Some(mut lease) = registration.take() { lease.shutdown().await } else { Ok(()) };
    released.and(stopped)
}

fn spawn_maintenance<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> lifecycle::Task<T> {
    // A separate thread also isolates synchronous Git, filesystem and SQLite work.
    lifecycle::spawn_blocking(job)
}

async fn maintain(client: &FactoryClient, journal: &Journal, args: &Args, health: &health::Health,
    registration: RegistrationId,
    connection: tokio::sync::watch::Receiver<Option<Registration>>,
) -> Result<()> {
    let mut next_delivery = 0;
    let mut next_cleanup = 0;
    let mut next_publication_recovery = 0usize;
    let mut next_publication_check = std::time::Instant::now();
    let mut next_presence = std::time::Instant::now();
    let mut mcp_probe: Option<lifecycle::Task<()>> = None;
    let mut next_model_catalog = std::time::Instant::now() + Duration::from_secs(30);
    let _project_sync = connected_sync::spawn(connection, {
        let (client, args, journal) = (client.clone(), args.clone(), journal.path().to_owned());
        move || {
            let (client, args, journal) = (client.clone(), args.clone(), journal.clone());
            async move {
                project_sync::maintain(&client, &args, registration, &journal).await;
            }
        }
    });
                      loop {
                         if let Err(error)=statistics_source::step(client,journal,args,registration).await {
                             eprintln!("Statistics source import deferred: {error:#}");
                         }
                        if let Err(error) = health.deferred("Session archive import",
                            archive::backfill(client, journal, args, registration).await) {
                            return Err(error);
                        }
                        let result = command_maintenance(client, journal, args, registration,
                            &mut next_cleanup, &mut next_delivery, health).await;
                        health.deferred("Runner maintenance", result)?;
                 if std::time::Instant::now() >= next_presence {
                     if args.managed_opencode.is_some() && mcp_probe.as_ref().is_none_or(|task| task.is_finished()) {
                         let client = client.clone();
                         let probe_args = args.clone();
                          mcp_probe = Some(lifecycle::spawn(async move {
                             local_mcp::test_next(&client, &probe_args, registration).await;
                         }));
                     }
                    // Observation must not block command processing indefinitely or turn a
                    // missing optional endpoint on an older server into a runner failure.
                    let _ = tokio::time::timeout(
                        Duration::from_secs(8),
                        presence::sync(client, journal, args, registration),
                    )
                    .await;
                    next_presence = std::time::Instant::now() + Duration::from_secs(10);
                }
                let check_publication = std::time::Instant::now() >= next_publication_check;
                if check_publication {
                     next_publication_check = std::time::Instant::now() + Duration::from_millis(SNAPSHOT_RETRY_INTERVAL_MS);
                    let pending = tokio::time::timeout(Duration::from_secs(8),
                        client.pending_review_snapshot_recoveries(args.id, registration)).await;
                    let candidates = match pending {
                        Ok(Ok(ids)) => ids,
                        // Rolling upgrades may temporarily run this runner against an older server.
                        Ok(Err(ClientError::Http { status: reqwest::StatusCode::NOT_FOUND, .. })) =>
                            tokio::task::block_in_place(|| publication::review_snapshot_candidate(&journal, next_publication_recovery))?
                                .into_iter().collect(),
                        Ok(Err(error)) => {
                            eprintln!("Review snapshot queue unavailable: {error}");
                            Vec::new()
                        }
                        Err(_) => {
                            eprintln!("Review snapshot queue timed out");
                            Vec::new()
                        }
                    };
                    for candidate in candidates {
                        let Some(_claim) = journal.claim_record(candidate)? else { continue; };
                        let grant = RequestId::new();
                        let recovery = async {
                            if !client.review_snapshot_recovery(args.id, registration, candidate, grant).await? {
                                return Ok::<_, anyhow::Error>(false);
                            }
                            let proof = tokio::task::block_in_place(||
                                publication::recover_review_snapshot(&journal, candidate, grant, &args))?;
                            client.report_recovered_review_snapshot(args.id, registration, candidate, &proof).await?;
                            tokio::task::block_in_place(|| publication::acknowledge_recovery(&journal, candidate))?;
                            Ok(true)
                        };
                         match tokio::time::timeout(Duration::from_secs(SNAPSHOT_RECOVERY_BUDGET_SECS), recovery).await {
                            Ok(Ok(true)) => eprintln!("Review snapshot recovery confirmed for {candidate}"),
                            Ok(Ok(false)) => {}
                            outcome => {
                                let error = match outcome {
                                    Ok(Err(error)) => format!("Review-Snapshot fehlgeschlagen; automatischer Wiederholungsversuch folgt: {error:#}"),
                                    Err(_) => "Review-Snapshot: Wiederherstellung hat das Zeitlimit überschritten; automatischer Wiederholungsversuch folgt".into(),
                                    _ => unreachable!(),
                                };
                                eprintln!("Review snapshot recovery deferred for {candidate}: {error}");
                                let _ = tokio::time::timeout(Duration::from_secs(4),
                                    client.release_failed_publication_recovery(args.id, registration, candidate, grant,
                                        Some(error.chars().take(2048).collect()))).await;
                            }
                        }
                    }
                }
                if check_publication {
                    if args.managed_opencode.is_some() {
                        if let Ok(Err(error)) = tokio::time::timeout(Duration::from_secs(8),
                            draft_reset::step(client, journal, args, registration)).await
                        {
                            eprintln!("Draft reset deferred: {error}");
                        }
                    }
                    let position = next_publication_recovery;
                    next_publication_recovery = next_publication_recovery.wrapping_add(1);
                    let pending = tokio::time::timeout(Duration::from_secs(8),
                        client.pending_publication_recoveries(args.id, registration)).await;
                    let candidates = match pending {
                        Ok(Ok(ids)) => ids,
                        Ok(Err(ClientError::Http { status: reqwest::StatusCode::NOT_FOUND, .. })) =>
                            tokio::task::block_in_place(|| publication::recovery_candidate(&journal, position))?
                                .into_iter().collect(),
                        Ok(Err(error)) => {
                            eprintln!("Publication recovery queue unavailable: {error}");
                            Vec::new()
                        }
                        Err(_) => Vec::new(),
                    };
                    for candidate in candidates {
                        let Some(_claim) = journal.claim_record(candidate)? else { continue; };
                        let grant = RequestId::new();
                        let recovery = async {
                            if !client.publication_recovery(args.id, registration, candidate, grant).await? {
                                return Ok::<_, anyhow::Error>(true);
                            }
                            if let Some(proof) = tokio::task::block_in_place(|| publication::recover_prepared(&journal, candidate, grant))? {
                                client.report_recovered_publication(args.id, registration, candidate, &proof).await?;
                                tokio::task::block_in_place(|| publication::acknowledge_recovery(&journal, candidate))?;
                                return Ok(true);
                            }
                            Ok(false)
                        };
                        let outcome = tokio::time::timeout(Duration::from_secs(8), recovery).await;
                        if !matches!(outcome, Ok(Ok(true))) {
                            if let Ok(Err(error)) = outcome {
                                eprintln!("Publication recovery deferred for {candidate}: {error:#}");
                            }
                            let _ = tokio::time::timeout(Duration::from_secs(4),
                                client.release_publication_recovery(args.id, registration, candidate, grant)).await;
                        }
                    }
                }
                        if std::time::Instant::now() >= next_model_catalog {
                            if let Some(settings) = args.managed_opencode.as_deref() {
                                let path = args.opencode_registration.as_deref().expect("managed registration");
                                if managed_opencode::refresh(settings, path, &args.server, args.allows_local_models(), args.no_intents).await.is_err() {
                                    eprintln!("Factory-Modellkatalog nicht aktualisiert; kein lokaler Modell-Fallback");
                                }
                            }
                            next_model_catalog = std::time::Instant::now() + Duration::from_secs(30);
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

fn retryable_opencode_read(error: &anyhow::Error) -> bool {
    error.downcast_ref::<factory_opencode::ObservationReadFailed>().is_some()
}

fn main() -> Result<()> {
    let args = Args::parse();
    runtime::run(move || serve(args))
}

async fn serve(args: Args) -> Result<()> {
    let (gui_closed, gui_shutdown) = tokio::sync::oneshot::channel();
    factory_platform::watch_gui_lifetime(move || { let _ = gui_closed.send(()); })?;
    let control = control::listen(&args).await?;
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let terminate = async {
        #[cfg(unix)]
        terminate.recv().await;
        #[cfg(windows)]
        std::future::pending::<()>().await;
    };
    let departure = Departure::default();
    let (control_done, control_result) = tokio::sync::oneshot::channel();
    let work = lifecycle::scope(async { tokio::select! {
        result = Box::pin(run(args, departure.clone())) => result,
        _ = tokio::signal::ctrl_c() => Ok(()),
        _ = terminate => Ok(()),
        Ok(()) = gui_shutdown => Ok(()),
        result = control_result => result.unwrap_or_else(|_| Err(anyhow::anyhow!("Runner control channel closed"))),
    } });
    tokio::pin!(work);
    // Pings continue during draining, not just while run is being polled.
    // A control error requests shutdown; it must not drop the draining scope.
    let result = tokio::select! {
        result = &mut work => result,
        result = control::serve(&control) => {
            let _ = control_done.send(result);
            work.await
        }
    };
    // All work, including blocking jobs, has stopped before releasing registration.
    // Keep answering pings during the departure request.
    let departed = departure.lock().unwrap().take();
    if let Some((client, id, registration)) = departed {
        let released = tokio::select! {
            released = client.depart(id, registration) => released,
            _ = control::serve(&control) => Ok(()),
        };
        if let Err(error) = released {
            eprintln!("Runner registration not released; a restart waits for its lease to expire: {error}");
        }
    }
    result
}

#[cfg(test)]
mod chat_tests {
    use super::*;
    use axum::{routing::{get, post, put}, Json, Router};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[tokio::test(flavor = "multi_thread")]
    async fn chat_reports_native_completion_without_git_bundle_or_full_history_capture() {
        let dir = tempfile::tempdir().unwrap();
        let runner = RunnerId::new();
        let journal = Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
        let mut record = journal.receive(serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"Write a brief","profile":ExecutionProfile::default()}
        })).unwrap()).unwrap();
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":dir.path(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,"base_commit":""},
            "endpoint":"http://127.0.0.1:1","session_attempted":true,"prompt_attempted":true
        })).unwrap());
        let summary = "Brief.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)";
        let progress = AgentProgress {
            session_id:record.command.session_id(), message_id:agent_message_id(record.command.id),
            phase:AgentPhase::Succeeded, summary:summary.into(),
        };
        let id = record.command.id;
        let mut receipt = record.command.clone();
        receipt.state = CommandState::Succeeded;
        receipt.result = Some(CommandOutput::Agent { agent: progress.clone() });
        let received = Arc::new(Mutex::new(Vec::new()));
        let seen = received.clone();
        let archives = Arc::new(Mutex::new(Vec::<ReportArchive>::new()));
        let archived = archives.clone();
        let order = Arc::new(Mutex::new(Vec::new()));
        let result_order = order.clone();
        let archive_order = order.clone();
        let answer = json!({"id":"reply","type":"assistant","finish":"stop",
            "time":{"created":1,"completed":2},
            "content":[{"type":"text","text":summary}]});
        let native_answer = answer.clone();
        let unexpected = Arc::new(Mutex::new(Vec::new()));
        let extra = unexpected.clone();
        let directory = record.agent.as_ref().unwrap().workspace.path.clone();
        let router = Router::new()
            .route("/api/session/{sid}", get(move |axum::extract::Path(sid): axum::extract::Path<String>| {
                let directory = directory.clone();
                async move { Json(json!({"data":{"id":sid,"metadata":{"factory_command":id},
                    "location":{"directory":directory}}})) }
            }))
            .route("/api/session/{sid}/message", get(move |axum::extract::Query(query): axum::extract::Query<std::collections::BTreeMap<String,String>>| {
                assert_eq!(query.get("order").map(String::as_str), Some("desc"),
                    "Completion reads only the native tail, never the full history");
                let answer = native_answer.clone();
                assert_eq!(query.get("factory_archive").map(String::as_str), Some("1"));
                async move { Json(json!({"data":[answer],"positions":{"reply":49},"cursor":{"next":"older-history"}})) }
            }))
            .route("/v1/runners/{runner}/commands/{id}/archive", put(move |Json(body): Json<ReportArchive>| {
                let mut archives = archived.lock().unwrap();
                archives.push(body.clone());
                archive_order.lock().unwrap().push("archive");
                let first = archives.len() == 1;
                async move {
                    use axum::response::IntoResponse;
                    if first { return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response(); }
                    Json(ArchiveStatus { session_id:body.batch.session_id, revision:body.batch.revision,
                        captured_unix_ms:body.batch.captured_unix_ms,
                        final_scan_complete:body.batch.final_scan_complete }).into_response()
                }
            }))
            .route("/v1/runners/{runner}/commands/{id}/termination", get(|| async { Json(json!(null)) }))
            .route("/v1/runners/{runner}/commands/{id}/compaction", get(|| async { Json(json!(null)) }))
            .route("/v1/runners/{runner}/commands/{id}/result", post(move |Json(body): Json<CommandResult>| {
                let receipt = receipt.clone();
                seen.lock().unwrap().push(body);
                result_order.lock().unwrap().push("result");
                async move { Json(receipt) }
            }))
            .fallback(move |uri: axum::http::Uri| {
                extra.lock().unwrap().push(uri.to_string());
                async { axum::http::StatusCode::INTERNAL_SERVER_ERROR }
            });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let client = FactoryClient::new(&endpoint, "test-chat-token-0123456789abcdef01").unwrap();
        let service = dir.path().join("service.json");
        std::fs::write(&service, json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let args = Args::try_parse_from(["factory-runner","--id",&runner.to_string(),"--name","test",
            "--opencode-registration",service.to_str().unwrap()]).unwrap();
        record.agent.as_mut().unwrap().endpoint = endpoint;
        record.archive.pending = Some(ArchiveBatch {
            session_id:record.command.session_id(), revision:1, captured_unix_ms:1,
            final_scan_complete:false, messages:vec![json!({"id":"reply","type":"assistant",
                "content":[{"type":"text","text":"Br"}]})],
        });
        journal.save(&record).unwrap();
        assert!(finish_chat(&client, &journal, RegistrationId::new(), record, &args, progress.clone()).await.is_err());
        assert!(received.lock().unwrap().is_empty(), "A failed tail delivery must not close the turn");
        let record = journal.record(id).unwrap().unwrap();
        assert!(record.result.is_none(), "Retry must still deliver the native tail");
        finish_chat(&client, &journal, RegistrationId::new(), record, &args, progress).await.unwrap();
        let stored = journal.record(id).unwrap().unwrap();
        assert!(stored.reported);
        assert!(!stored.archive.finished, "History mirroring is not a completion prerequisite");
        assert!(!journal.has_conversation_archive(id), "No frozen full-history export at Chat completion");
        assert!(stored.checkpoint.is_none());
        assert!(stored.publication_notice.is_none());
        let received = received.lock().unwrap();
        assert_eq!(received.len(), 1);
        assert!(matches!(&received[0].result, CommandOutput::Agent { agent }
            if agent.summary == summary && agent.phase == AgentPhase::Succeeded));
        let archives = archives.lock().unwrap();
        assert_eq!(archives.len(), 3);
        assert_eq!(archives[0].batch, archives[1].batch, "Replay the durable partial batch");
        let mut delivered = archives[2].batch.messages.clone();
        assert_eq!(factory_core::conversation_order::unwrap(&mut delivered[0]), Ok(Some(49)),
            "Preserve native order when delivering the completed answer");
        assert_eq!(delivered, vec![answer], "Deliver the complete reply with its Intent link");
        assert!(!archives[2].batch.final_scan_complete, "Full history remains background work");
        assert_eq!(*order.lock().unwrap(), vec!["archive","archive","archive","result"]);
        assert!(unexpected.lock().unwrap().is_empty(), "No full history, snapshot, excerpt or bundle endpoint");
        server.abort();
    }
}

#[cfg(test)]
mod startup_identity_tests {
    use super::*;

    #[test]
    fn opencode_read_failures_are_retried_without_restarting_the_runner() {
        let error = anyhow::Error::new(factory_opencode::ObservationReadFailed(
            "OpenCode read transport unavailable".into(),
        )).context("Reading an existing session outside agent::step");
        assert!(retryable_opencode_read(&error));
        assert!(!retryable_opencode_read(&anyhow::anyhow!("OpenCode write failed")));
        assert!(!retryable_opencode_read(&anyhow::Error::new(ClientError::Transport)));
    }

    #[test]
    fn managed_runner_registration_fits_server_limit_without_losing_git_recovery() {
        for managed in [false, true] {
            let mut capabilities = registration_capabilities(managed);
            assert!(capabilities.len() <= 32);
            assert!(capabilities.iter().any(|cap|cap==factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY));
            assert!(capabilities.iter().any(|cap|cap==INTENT_STATE_CAPABILITY));
            assert!(capabilities.iter().any(|cap| cap == factory_protocol::project_sync::REPAIR_CAPABILITY));
            assert!(capabilities.iter().any(|cap| cap == TARGET_GIT_CAPABILITY));
            assert!(capabilities.iter().any(|cap| cap == MERGER_CAPABILITY));
            assert!(capabilities.iter().any(|cap| cap == factory_protocol::settings_values::CAPABILITY));
            assert_eq!(capabilities.iter().any(|cap| cap == factory_protocol::project_knowledge::CAPABILITY), managed);
            capabilities.push(AUTOMATIC_CHECKPOINT_CAPABILITY.into());
            legacy_registration_capabilities(&mut capabilities);
            assert!(capabilities.len() <= 16);
            assert!(capabilities.iter().any(|cap| cap == TARGET_GIT_CAPABILITY));
            assert!(capabilities.iter().any(|cap| cap == CHECKPOINT_CAPABILITY));
            assert!(!capabilities.iter().any(|cap| cap == MERGER_CAPABILITY));
            assert!(!capabilities.iter().any(|cap| cap == factory_protocol::directs::CAPABILITY));
            assert!(!capabilities.iter().any(|cap| cap == AUTOMATIC_CHECKPOINT_CAPABILITY));
            assert!(!capabilities.iter().any(|cap|cap==factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY));
            assert!(!capabilities.iter().any(|cap|cap==INTENT_STATE_CAPABILITY));
            for unsupported in [factory_protocol::settings_values::CAPABILITY,
                factory_protocol::project_knowledge::CAPABILITY,
                factory_protocol::runner_diagnostics::CAPABILITY] {
                assert!(!capabilities.iter().any(|cap| cap == unsupported));
            }
        }
    }

    #[test]
    fn v018_registration_keeps_merger_and_checkpoint_handoff() {
        let mut capabilities = registration_capabilities(true);
        capabilities.push(AUTOMATIC_CHECKPOINT_CAPABILITY.into());
        assert!(fit_registration_to_v018(&mut capabilities));
        assert_eq!(capabilities.len(), 18);
        assert!(capabilities.iter().any(|c| c == MERGER_CAPABILITY));
        assert!(capabilities.iter().any(|c| c == AUTOMATIC_CHECKPOINT_CAPABILITY));
        for unsupported in [factory_protocol::settings_values::CAPABILITY,
            factory_protocol::project_knowledge::CAPABILITY,
            factory_protocol::runner_diagnostics::CAPABILITY] {
            assert!(!capabilities.iter().any(|cap| cap == unsupported));
        }
        assert!(!fit_registration_to_v018(&mut capabilities));
    }

    #[test]
    fn desktop_can_select_the_exact_startup_instance_without_changing_runner_identity() {
        let runner = RunnerId::new();
        let instance = InstanceId::new();
        let args = Args::try_parse_from([
            "factory-runner", "--id", &runner.to_string(), "--name", "Local",
            "--instance-id", &instance.to_string(),
        ]).unwrap();
        assert_eq!(args.id, runner);
        assert_eq!(args.instance_id, Some(instance));
        let args = Args::try_parse_from([
            "factory-runner", "--id", &runner.to_string(), "--name", "Local",
        ]).unwrap();
        assert!(args.instance_id.is_none(), "Existing runner launch commands stay compatible");
        assert!(!args.replace_managed_opencode, "normal recovery must preserve adopted sessions");
    }

    #[test]
    fn desktop_restart_can_replace_an_orphan_only_with_a_managed_runtime() {
        let runner = RunnerId::new().to_string();
        let args = ["factory-runner", "--id", &runner, "--name", "Local",
            "--replace-managed-opencode"];
        assert!(Args::try_parse_from(args).is_err());
        let args = Args::try_parse_from(args.into_iter().chain(["--managed-opencode", "/managed.json"])).unwrap();
        assert!(args.replace_managed_opencode);
    }
}
