//! Native conversational execution on the Factory's existing OpenCode service.
//! Engineer and Integrator have independent workers and role-specific completion:
//! Engineer answers never depend on Git capture, integration or publication.
//! No device credential, runner registration, journal DB or child worker exists.
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{queued_prompt_message_id, AnswerDelivery, QuestionSnapshot, ReportArchive};
use factoryd::store::{factory_merger::Execution, Store};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
mod project_git;
mod project_lfs;

fn store_error(error: impl std::fmt::Debug) -> anyhow::Error {
    anyhow::anyhow!("{error:?}")
}

fn merger_permissions(commits: &[&str]) -> Result<serde_json::Value> {
    let mut rules = vec![serde_json::json!({"action":"*","resource":"*","effect":"deny"})];
    for action in [
        "read",
        "grep",
        "glob",
        "edit",
        "write",
        "patch",
        "apply_patch",
    ] {
        rules.push(serde_json::json!({"action":action,"resource":"*","effect":"allow"}));
    }
    // No shell prefix grants: even Git can launch arbitrary programs via options.
    for resource in [
        "git status --short",
        "git ls-files -u",
        "git rev-parse HEAD",
        "git diff --stat",
        "git diff --cached --stat",
        "git diff --cached --check",
        "git add -u",
        "git commit --no-edit",
        "git commit -m Factory-integration",
    ] {
        rules.push(serde_json::json!({"action":"shell","resource":resource,"effect":"allow"}));
    }
    for oid in commits {
        ensure!(valid_git_oid(oid), "Invalid Merger input commit");
        rules.push(serde_json::json!({"action":"shell","resource":format!("git merge --no-edit {oid}"),"effect":"allow"}));
    }
    Ok(serde_json::Value::Array(rules))
}

fn may_send_initial(admitted: bool, active: bool) -> bool {
    // Called only after BOTH native projections were read successfully and
    // contain no matching message. Reuse the durable message ID, never a new
    // turn ID. An HTTP attempt alone does not prove native admission.
    !admitted && !active
}

fn advance_maintenance_base(
    directory: &Path,
    branch: &str,
    base: &str,
    mut git: impl FnMut(&Path, &[&str]) -> Result<String>,
) -> Result<()> {
    ensure!(
        git(directory, &["symbolic-ref", "--short", "HEAD"])? == branch,
        "Merger workspace branch differs; no reset applied"
    );
    // Never reset, stash or overwrite an earlier repair. Divergence and local
    // changes belong to the agent; only a clean ancestor can advance directly.
    if git(
        directory,
        &["status", "--porcelain=v1", "--untracked-files=all"],
    )?
    .is_empty()
        && git(directory, &["merge-base", "--is-ancestor", "HEAD", base]).is_ok()
    {
        git(directory, &["merge", "--ff-only", base])?;
    }
    Ok(())
}

async fn execution_archive_page(
    client: &OpenCodeClient,
    session: &str,
    cursor: Option<&str>,
    complete: bool,
) -> Result<(Vec<serde_json::Value>, Option<String>)> {
    if complete {
        client.archive_page(session, cursor).await
    } else {
        // A pagination cursor advances over identities, not message revisions.
        // Re-read the live tail so text, tool states and completion metadata
        // already seen on an earlier page continue to update.
        Ok((client.live_archive_page(session).await?, None))
    }
}

async fn archive_execution(
    store: &Store,
    client: &OpenCodeClient,
    execution: &Execution,
    complete: bool,
    blocker: Option<&str>,
) -> Result<()> {
    if execution.archive_complete {
        return Ok(());
    }
    let command = &execution.command;
    let session = command.session_id();
    let (mut messages, next) = execution_archive_page(
        client,
        &session,
        execution.archive_cursor.as_deref(),
        complete,
    )
    .await?;
    if !complete {
        include_live_prompt(
            client,
            &session,
            &agent_message_id(command.id),
            &mut messages,
        )
        .await?;
    }
    let captured = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    for batch in archive_batches(
        &session,
        execution.archive_revision,
        captured,
        messages,
        complete && next.is_none(),
        8 * 1024 * 1024,
    )? {
        store
            .report_archive(
                command.runner_id,
                command.id,
                ReportArchive {
                    ownership_epoch: command.ownership_epoch,
                    batch,
                },
            )
            .map_err(store_error)?;
    }
    // Advance the native cursor only after every chunk was accepted. On a
    // partial failure the next pass reloads the durable archive revision and
    // replays this page; unchanged messages are deduplicated by the Store.
    store
        .factory_merger_receipt(command.id, true, next.as_deref(), blocker)
        .map_err(store_error)?;
    Ok(())
}

fn archive_batches(
    session: &str,
    previous_revision: u64,
    captured: u64,
    messages: Vec<serde_json::Value>,
    complete: bool,
    max_bytes: usize,
) -> Result<Vec<ArchiveBatch>> {
    let mut batches = vec![];
    let mut batch = ArchiveBatch {
        session_id: session.into(),
        revision: previous_revision
            .checked_add(1)
            .context("Archive revision overflow")?,
        captured_unix_ms: captured,
        messages: vec![],
        final_scan_complete: false,
    };
    let mut bytes = serde_json::to_vec(&batch)?.len();
    ensure!(
        bytes <= max_bytes,
        "Archive envelope exceeds batch byte limit"
    );
    for message in messages {
        let size = serde_json::to_vec(&message)?.len();
        let comma = usize::from(!batch.messages.is_empty());
        if !batch.messages.is_empty()
            && (batch.messages.len() == 16 || bytes + comma + size > max_bytes)
        {
            let revision = batch
                .revision
                .checked_add(1)
                .context("Archive revision overflow")?;
            batches.push(batch);
            batch = ArchiveBatch {
                session_id: session.into(),
                revision,
                captured_unix_ms: captured,
                messages: vec![],
                final_scan_complete: false,
            };
            bytes = serde_json::to_vec(&batch)?.len();
        }
        let comma = usize::from(!batch.messages.is_empty());
        ensure!(
            bytes + comma + size <= max_bytes,
            "Single native message exceeds archive batch byte limit"
        );
        ensure!(
            batch.revision <= i64::MAX as u64,
            "Archive revision exceeds database range"
        );
        bytes += comma + size;
        batch.messages.push(message);
    }
    ensure!(
        batch.revision <= i64::MAX as u64,
        "Archive revision exceeds database range"
    );
    batch.final_scan_complete = complete;
    batches.push(batch);
    Ok(batches)
}

async fn include_live_prompt(
    client: &OpenCodeClient,
    session: &str,
    prompt: &str,
    messages: &mut Vec<serde_json::Value>,
) -> Result<()> {
    if messages.iter().any(|message| message["id"] == prompt) {
        return Ok(());
    }
    // A long turn can put its prompt outside the bounded live tail.
    // Publish its real native row too, never an invented GUI message.
    if let Some(message) = client.message(session, prompt).await? {
        ensure!(
            message["type"] == "user" && message["id"] == prompt,
            "Native prompt identity differs"
        );
        messages.insert(0, message);
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/factory_sessions/support/deliver_missing.rs"
));

async fn deliver_missing_input(
    client: &OpenCodeClient,
    session: &str,
    message: &str,
    prompt: &str,
    queue: bool,
    images: &[PromptImage],
    files: &[PromptFile],
) -> Result<bool> {
    client
        .reconcile_interactive_prompt(session, message, prompt, images, files, queue, false)
        .await
}

fn validate_input(
    value: &serde_json::Value,
    prompt: &str,
    images: &[PromptImage],
    files: &[PromptFile],
) -> Result<()> {
    factory_opencode::validate_prompt_input(value, prompt, images, files)
}

fn assistant_text(message: &serde_json::Value) -> Option<String> {
    if message["type"] != "assistant" {
        return None;
    }
    if let Some(text) = message["text"].as_str().filter(|text| !text.is_empty()) {
        return Some(text.into());
    }
    let text = message["content"]
        .as_array()?
        .iter()
        .filter(|part| part["type"] == "text")
        .filter_map(|part| part["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    (!text.is_empty()).then_some(text)
}

fn git(path: &Path, args: &[&str]) -> Result<String> {
    let (ok, text) = Store::factory_merger_git(path, args).map_err(store_error)?;
    if let ["merge-base", "--is-ancestor", required, head] = args {
        ensure!(
            ok,
            "Git konnte {required} nicht als Vorfahren von HEAD {head} bestätigen"
        );
    }
    ensure!(
        ok,
        "Factory Git command failed: {}",
        args.first().unwrap_or(&"git")
    );
    Ok(text)
}

fn prepare(store: &Store, execution: &Execution) -> Result<Workspace> {
    let spec = execution
        .command
        .workspace_spec
        .as_ref()
        .context("Merger workspace missing")?;
    let revision = spec
        .setup
        .as_ref()
        .and_then(|setup| setup.repository_source.strip_prefix(SYNC_REPOSITORY_PREFIX))
        .context("Merger base missing")?;
    project_lfs::prefetch(store, spec.project_id, &execution.repository, revision)?;
    store
        .capture_factory_merger_git(spec.project_id, &execution.command, || {
            prepare_with(spec, &execution.repository, &execution.directory, git)
        })
        .map_err(store_error)?
}

fn prepare_with(
    spec: &WorkspaceSpec,
    repository: &Path,
    directory: &Path,
    mut git: impl FnMut(&Path, &[&str]) -> Result<String>,
) -> Result<Workspace> {
    let source = spec
        .setup
        .as_ref()
        .context("Merger setup missing")?
        .repository_source
        .strip_prefix(SYNC_REPOSITORY_PREFIX)
        .context("Merger base missing")?
        .to_owned();
    let parent = directory
        .parent()
        .context("Merger workspace parent missing")?;
    let root = parent.parent().context("Merger workspace root missing")?;
    factory_platform::private_dir(root)?;
    factory_platform::private_dir(parent)?;
    if !directory.join(".git").exists() {
        ensure!(
            !directory.exists(),
            "Merger workspace occupied; preserve it before retrying"
        );
        project_git::configure(repository, &mut git)?;
        git(
            repository,
            &[
                "worktree",
                "add",
                "-b",
                &spec.branch,
                "--",
                directory.to_str().context("Git path encoding")?,
                &source,
            ],
        )?;
        factory_platform::sync_dir(parent)?;
    }
    project_git::ensure_shared(repository, directory, &spec.branch, &mut git)?;
    let branch = git(directory, &["symbolic-ref", "--short", "HEAD"])?;
    ensure!(
        branch == spec.branch,
        "Merger workspace branch differs; no reset applied"
    );
    let base = git(directory, &["rev-parse", "HEAD"])?;
    ensure!(
        base == source,
        "Prepared Merger base differs; preserve the workspace before retrying"
    );
    ensure!(
        git(
            directory,
            &["status", "--porcelain=v1", "--untracked-files=all"]
        )?
        .is_empty(),
        "Prepared Merger workspace has local changes; no reset applied"
    );
    Ok(Workspace {
        path: directory
            .to_str()
            .context("Workspace path encoding")?
            .into(),
        branch,
        base_commit: base,
    })
}

mod execution;
use execution::{interrupt_factory_session, run_command};

fn interactive_progress(
    turn: factory_opencode::InteractiveTurn,
    waiting: bool,
) -> (AgentPhase, &'static str) {
    use factory_opencode::InteractiveTurn;
    match turn {
        _ if waiting => (
            AgentPhase::WaitingInput,
            "OpenCode wartet auf eine Antwort.",
        ),
        InteractiveTurn::NeedsInput => (
            AgentPhase::WaitingInput,
            "OpenCode wartet auf eine Antwort.",
        ),
        InteractiveTurn::Working => (AgentPhase::Running, "Arbeitet"),
        InteractiveTurn::Delivering => (
            AgentPhase::Starting,
            factory_protocol::directs::PROMPT_QUEUED_WAIT,
        ),
        _ => (
            AgentPhase::Finalizing,
            "Die Factory gleicht das native Turn-Ergebnis automatisch ab.",
        ),
    }
}

fn execution_failure_blocker(
    error: &anyhow::Error,
    kind: CommandKind,
    claude_unconfigured: bool,
) -> &'static str {
    if claude_unconfigured {
        "claude_agent_unconfigured"
    } else if kind == CommandKind::PrepareWorkspace {
        "workspace_failed"
    } else if error
        .downcast_ref::<factory_opencode::ObservationReadFailed>()
        .is_some()
        || error.downcast_ref::<reqwest::Error>().is_some()
        || error
            .downcast_ref::<factory_opencode::RequestFailure>()
            .is_some_and(|failure| !failure.permanent())
    {
        "opencode_unavailable"
    } else {
        "internal_failure"
    }
}

pub async fn run(
    store: Store,
    client: OpenCodeClient,
    api: String,
    stopping: Arc<AtomicBool>,
    claude: Option<std::path::PathBuf>,
    gateway: factoryd::model_gateway::Gateway,
    mcp_gateway: factoryd::remote_mcp::Gateway,
    config_directory: std::path::PathBuf,
) {
    let interrupts = {
        let (store, client, stopping) = (store.clone(), client.clone(), stopping.clone());
        tokio::spawn(async move {
            let channel = store.session_interrupt_wakeup(factoryd::store::factory_merger::actor());
            while !stopping.load(Ordering::Relaxed) {
                let changed = channel.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                let pending = tokio::task::block_in_place(|| {
                    store.pending_session_interrupts(factoryd::store::factory_merger::actor())
                });
                let retry = pending.as_ref().map_or(true, |ids| !ids.is_empty());
                if let Ok(pending) = pending {
                    for id in pending {
                        let command = tokio::task::block_in_place(|| store.command_payload(id));
                        if let Ok(command) = command {
                            if let Err(error) =
                                interrupt_factory_session(&store, &client, &command).await
                            {
                                eprintln!(
                                    "Factory prompt cancellation {id} will be retried: {error:#}"
                                );
                            }
                        }
                    }
                }
                if retry {
                    let _ = tokio::time::timeout(Duration::from_millis(100), changed).await;
                } else {
                    changed.await;
                }
            }
        })
    };
    // A separate task, not join! within the Integrator task: block_in_place
    // during Git preparation must not suspend the control-plane worker.
    let orchestrator = {
        let (store, client, api, stopping, claude, gateway, mcp_gateway, config_directory) = (
            store.clone(),
            client.clone(),
            api.clone(),
            stopping.clone(),
            claude.clone(),
            gateway.clone(),
            mcp_gateway.clone(),
            config_directory.clone(),
        );
        tokio::spawn(async move {
            run_lane(
                &store,
                &client,
                &api,
                &stopping,
                claude.as_deref(),
                &gateway,
                &mcp_gateway,
                &config_directory,
                true,
            )
            .await;
        })
    };
    tokio::task::block_in_place(|| match store.idle_merger_directories() {
        Ok(rows) => {
            for (repo, dir, branch) in rows {
                if dir.join(".git").is_dir() {
                    if let Err(error) = project_git::ensure_shared(&repo, &dir, &branch, &mut git) {
                        eprintln!("Factory Git migration {}: {error:#}", dir.display());
                    }
                }
            }
        }
        Err(error) => eprintln!("Factory Git migration discovery: {error:?}"),
    });
    run_lane(
        &store,
        &client,
        &api,
        &stopping,
        claude.as_deref(),
        &gateway,
        &mcp_gateway,
        &config_directory,
        false,
    )
    .await;
    let _ = orchestrator.await;
    interrupts.abort();
}

async fn run_lane(
    store: &Store,
    client: &OpenCodeClient,
    api: &str,
    stopping: &AtomicBool,
    claude: Option<&Path>,
    gateway: &factoryd::model_gateway::Gateway,
    mcp_gateway: &factoryd::remote_mcp::Gateway,
    config_directory: &Path,
    orchestrator: bool,
) {
    let mut after = None;
    let work = store.factory_session_wakeup();
    let cleanup = store.factory_session_cleanup_wakeup();
    while !stopping.load(Ordering::Relaxed) {
        let command_changed = work.notified();
        let cleanup_changed = cleanup.notified();
        tokio::pin!(command_changed, cleanup_changed);
        command_changed.as_mut().enable();
        cleanup_changed.as_mut().enable();
        let changed = async {
            tokio::select! {
                _=&mut command_changed=>{},
                _=&mut cleanup_changed=>{},
            }
        };
        tokio::pin!(changed);
        let runner = factoryd::store::factory_merger::actor();
        let mut deletion_processed = false;
        if !orchestrator {
            let deletion =
                tokio::task::block_in_place(|| store.next_project_agent_session_deletion(runner));
            let deletion = match deletion {
                Ok(job) => job,
                Err(error) => {
                    eprintln!("Factory session cleanup queue unavailable: {error:?}; retrying the failed read");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
            };
            if let Some(job) = deletion {
                deletion_processed = true;
                let result = async {
                    if job.may_have_native_session {
                        if client.session(&agent_session_id(job.root)).await?.is_none() {
                            return Ok(());
                        }
                        let directory = tokio::task::block_in_place(|| {
                            store.factory_agent_session_directory(job.execution)
                        })
                        .map_err(store_error)?;
                        client
                            .delete_idle_factory_session(
                                &agent_session_id(job.root),
                                &job.root.to_string(),
                                |session| session["location"]["directory"] == directory,
                            )
                            .await?;
                    }
                    Ok::<_, anyhow::Error>(())
                }
                .await;
                let report = factory_protocol::project_agents::DeletionReport { error: result.err().map(|e| format!(
                "Session {}: Löschung wartet. {e:#}. OpenCode-Zugriff und ursprünglichen Arbeitsordner prüfen; laufende Turns und offene Eingaben abschließen. Factory versucht es automatisch erneut.",
                agent_session_id(job.root))) };
                if let Err(error) = tokio::task::block_in_place(|| {
                    store.report_project_agent_session_deletion(runner, job.root, report)
                }) {
                    eprintln!("Integrator session deletion deferred: {error:?}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
        let jobs = tokio::task::block_in_place(|| {
            store.factory_session_executions(after.clone(), orchestrator)
        });
        let Ok(jobs) = jobs else {
            eprintln!("Factory Merger queue unavailable; retrying the failed read");
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        };
        if jobs.is_empty() {
            if deletion_processed {
                continue;
            }
            if after.take().is_some() {
                continue;
            }
            if stopping.load(Ordering::Relaxed) {
                break;
            }
            match tokio::task::block_in_place(|| store.factory_session_deadline(orchestrator)) {
                Ok(deadline) => factoryd::background::wait_for_change(changed, deadline).await,
                Err(error) => {
                    eprintln!("Factory execution retry deadline unavailable: {error:?}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
            continue;
        }
        after = jobs.last().map(|e| (e.rowid, e.command.id.to_string()));
        for execution in jobs {
            if stopping.load(Ordering::Relaxed) {
                break;
            }
            if let Err(error) = run_command(
                store,
                client,
                &execution,
                api,
                claude,
                gateway,
                mcp_gateway,
                config_directory,
            )
            .await
            {
                eprintln!("Factory Merger {}: {error:#}", execution.command.id);
                if matches!(
                    execution.command.state,
                    CommandState::Succeeded | CommandState::Failed
                ) {
                    // Retry archival without relabeling or reopening a completed
                    // integration and without exposing an execution blocker.
                    continue;
                }
                let claude_unconfigured = error.downcast_ref::<ClaudeAgentUnavailable>().is_some()
                    || claude.is_none()
                        && execution.command.agent_spec.as_ref().is_some_and(|spec| {
                            spec.profile.provider_id
                                == factory_protocol::models::CLAUDE_AGENT_ACCESS
                        });
                let blocker =
                    execution_failure_blocker(&error, execution.command.kind, claude_unconfigured);
                let _ = store.factory_merger_receipt(
                    execution.command.id,
                    execution.prompt_admitted,
                    execution.archive_cursor.as_deref(),
                    Some(blocker),
                );
                let agent = if orchestrator {
                    "Factory-Orchestrator"
                } else {
                    "Factory-Merger"
                };
                let summary=format!("{agent}: {error:#}. Die Factory versucht den Zugriff auf dieselbe Ausführung automatisch erneut.");
                let _ = store.factory_merger_progress(
                    execution.command.id,
                    AgentPhase::Unknown,
                    &summary,
                );
            }
        }
        // Active executions still reconcile their native progress. Empty
        // executors above have no recurring timer or database transaction.
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

#[derive(Debug)]
struct ClaudeAgentUnavailable;
impl std::error::Error for ClaudeAgentUnavailable {}
impl std::fmt::Display for ClaudeAgentUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Claude Agent meldet das Merger-Modell nicht")
    }
}

/// Every successful connect adds a global OpenCode credential, so connect only while OpenCode
/// holds none. A fresh OpenCode answers 404 until the integration has loaded, and a new
/// directory lists the models several seconds after the credential exists.
/// The wait has one overall deadline because this blocks the only Merger loop.
async fn connect_claude_agent(
    client: &OpenCodeClient,
    directory: &str,
    model: &str,
    command: CommandId,
) -> Result<()> {
    let mut connected = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while tokio::time::Instant::now() < deadline {
        if client
            .claude_agent_models(Some(directory))
            .await
            .is_ok_and(|models| models.iter().any(|id| id == model))
        {
            return Ok(());
        }
        if !connected {
            // An unreadable integration list must not add another credential.
            let attempt = match client.claude_agent_connected(directory).await {
                Ok(present) => {
                    connected = present;
                    !present
                }
                Err(error) => {
                    eprintln!("Factory Merger {command}: {error:#}");
                    false
                }
            };
            if attempt {
                match client.connect_claude_agent(directory).await {
                    Ok(()) => connected = true,
                    Err(error) => eprintln!("Factory Merger {command}: {error:#}"),
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Err(ClaudeAgentUnavailable.into())
}

#[cfg(test)]
#[path = "../tests/unit/factory_sessions/tests.rs"]
mod tests;

#[path = "factory_sessions/configuration.rs"]
mod configuration;
#[path = "factory_sessions/orchestrator.rs"]
mod orchestrator;
use configuration::configure;
use configuration::configure_orchestrator;
#[cfg(test)]
use configuration::model_configuration;
#[cfg(test)]
use configuration::orchestrator_directories;
#[cfg(test)]
use configuration::write_location_config;
#[cfg(test)]
use orchestrator::orchestrator_result;
#[cfg(test)]
use orchestrator::orchestrator_turn;
use orchestrator::run_orchestrator;
