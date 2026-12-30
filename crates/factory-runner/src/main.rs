mod main_execution;
use main_execution::*;
mod main_maintenance;
use main_maintenance::*;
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
mod paths;
#[cfg(windows)]
mod path_migration;
mod input_files;
mod input_purges;
mod agent_session_cleanup;
mod archive;
mod conversation_archive;
mod draft_reset;
mod direct_cleanup;
mod worktree_cleanup;
mod subagent_files;
mod statistics_source;
mod background_imports;
mod navigation_import;
mod maintenance_queues;
mod archive_blobs;
mod archive_files;
mod attach;
mod checkpoint;
mod compaction;
mod command_control;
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
mod checkout_repair;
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
#[path = "../tests/unit/session_loss_tests.rs"]
mod session_loss_tests;
use journal::{Journal, Record};

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/main/support/imports_79.rs"));
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/main/support/imports_81.rs"));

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
    /// Managed worktrees; defaults to short per-runner storage on Windows.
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

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/main/support/paths_overlap.rs"));

#[cfg(test)]
#[path = "../tests/unit/main/dispatch_tests.rs"]
mod dispatch_tests;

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
    capabilities.push(factory_protocol::project_sync::CHECKOUT_REPAIR_CAPABILITY.into());
    if no_intents { capabilities.push(factory_protocol::NO_INTENTS_CAPABILITY.into()); }
    capabilities
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/main/support/registration_feature_sets_fit_server_limit_and_keep_publication.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/main/support/no_intents_is_opt_in_and_does_not_remove_chat_tools.rs"));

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

async fn run(mut args: Args, departure: Departure, control:Option<&control::Control>) -> Result<()> {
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
        args.opencode_registration = Some(paths::runtime(&path, args.id)?.join("registration.json"));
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
    #[cfg(not(windows))]
    let journal = Journal::open(&path, &args.server, args.id)?;
    #[cfg(windows)]
    let journal = path_migration::open_journal(&path,&args).await?;
    #[cfg(windows)]
    let _layout_lock = path_migration::prepare(&journal, &mut args).await?;
    // A shared temp filesystem can reject writes despite free space on the
    // journal volume. Keep the runner's scratch files on the latter.
    let journal_path = path.canonicalize()?;
    let scratch_parent = args.workspace_root.as_deref().filter(|root| paths::compact(root))
        .unwrap_or_else(|| journal_path.parent().expect("journal has a parent"));
    let scratch = anyhow::Context::context(tempfile::Builder::new()
        .prefix("t-")
        .tempdir_in(scratch_parent),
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
    #[cfg(not(windows))]
    if args.workspace_root.is_none() {
        args.workspace_root = Some(managed_opencode::default_workspace(&path, args.id)?);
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
            let mut result = client.register_successor(&input, native_boot.as_ref(), workspace,
                journal.previous_registration()?).await;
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
            if let Some(control)=control {
                let status=match &result {
                    Err(ClientError::Http {code:Some(ErrorCode::RunnerConflict),..})=>None,
                    Err(error)=>Some(Err(format!("Factory-Anmeldung: {error}"))),
                    Ok(_)=>Some(Ok(())),
                };
                control.startup.send_replace(status);
            }
            result
        };
        let delay;
        match result {
            Ok(current) => {
                if registration.is_none() {
                    journal.remember_registration(current.registration_id)?;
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
                        args.workspace_root.as_deref().expect("resolved runner workspace"), args.no_intents,&health).await?;
                }
                let revoked = registration.as_ref().expect("active lease").revocation();
                let work = lifecycle::scope(async {
                    let (stop, cancelled) = tokio::sync::oneshot::channel::<()>();
                    let registration_id = current.registration_id;
                    let connection = registration.as_ref().expect("active lease").connection();
                    let catalog=registration.as_ref().expect("active lease").catalog();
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
                                     result = maintain(&client, &journal, &args, &health, registration_id, connection, catalog) => result,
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
                            let lease=registration.as_mut().expect("active lease");
                            lease.ready().await?;
                            if managed_server.as_ref().is_some_and(|server| !server.ready()) {
                                // Keep lanes, their session claims and live output.
                                // Recovery owns the process, never this dispatch loop.
                                lanes.collect(&health).await?;
                                tokio::time::sleep(Duration::from_millis(250)).await;
                                continue;
                            }
                            let result = tokio::select! {
                                biased;
                                _=lease.ended()=>continue,
                                result=commands(&client, &journal, &args, registration_id,
                                    &mut known, &health, &startup_readiness, &mut lanes)=>result,
                            };
                            health.command("Command receive", &result);
                            match result {
                                Ok(()) => (),
                                 Err(error) if matches!(error.downcast_ref::<ClientError>(), Some(ClientError::Http {
                                     code: Some(ErrorCode::WorkConflict), ..
                                 })) => (),
                                Err(error) if error.downcast_ref::<ClientError>().is_some_and(heartbeat::retryable) => {
                                    // Keep running lanes and native session claims across
                                    // network interruptions; only a lost identity renews them.
                                    lanes.collect(&health).await?;
                                    tokio::time::sleep(Duration::from_secs(3)).await;
                                },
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
                });
                let command_result = tokio::select! {
                    biased;
                    _ = revoked => anyhow::bail!("Factory revoked runner access"),
                    result = work => result,
                };
                if let Err(error) = command_result {
                    match error.downcast_ref::<ClientError>() {
                        Some(client_error) if heartbeat::access_revoked(client_error) => return Err(error),
                        Some(client_error) if heartbeat::registration_lost(client_error) => {
                            eprintln!("Factory command registration expired; renewing runner registration, journal retained: {error:#}");
                            clear_registration(&mut registration, &mut release_listener).await?;
                        }
                        Some(ClientError::Transport(_)) => {}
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
                eprintln!("Factory runner registration expired; renewing registration: {error}");
                clear_registration(&mut registration, &mut release_listener).await?;
                delay = Duration::from_secs(3);
            }
            Err(ClientError::Http { status, .. }) if status.is_server_error() => {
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
            Err(error @ (ClientError::RequestTimeout | ClientError::DesktopSnapshotTimeout)) => {
                eprintln!("{error}; retrying without starting work");
                delay = Duration::from_secs(3);
            }
            Err(error @ ClientError::Transport(_)) => {
                eprintln!("{error}; retrying without starting work");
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
        result = Box::pin(run(args, departure.clone(),control.as_ref())) => result,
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
#[path = "../tests/unit/main/chat_tests.rs"]
mod chat_tests;

#[cfg(test)]
#[path = "../tests/unit/main/startup_identity_tests.rs"]
mod startup_identity_tests;
#[cfg(test)]
#[path = "../tests/unit/native_git_fixture.rs"]
mod native_git_fixture;
