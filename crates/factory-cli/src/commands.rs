use anyhow::Result;
use clap::Subcommand;
use factory_core::*;
use factory_protocol::{client::FactoryClient, *};
pub(crate) mod archive_files;
pub(crate) mod repository;

#[derive(Subcommand)]
pub enum Command {
    Scheduler {
        project: ProjectId,
    },
    SchedulerSet {
        project: ProjectId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        enabled: bool,
        #[arg(long, required = true)]
        runner: Vec<RunnerId>,
        #[arg(long, default_value = "1")]
        max_parallel: u8,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    Review {
        id: CommandId,
    },
    /// Inspect the pinned context and stopped-runtime evidence for a checkpoint command.
    Checkpoint {
        id: CommandId,
    },
    /// Remove a pinned dedicated runtime and fail its active command; volumes/worktree remain.
    Terminate {
        id: CommandId,
        #[arg(long)]
        expected_stream_revision: u64,
        #[arg(long)]
        container_id: String,
        #[arg(long)]
        started_at: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        previous_request: Option<RequestId>,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Inspect a runtime termination, its removal evidence and archive limitation.
    Termination {
        id: CommandId,
    },
    /// Read autonomous session supervisor policy and remaining evaluation budget.
    Supervisor {
        project: ProjectId,
    },
    /// Configure a dedicated supervisor stream (revision 0 creates the policy).
    SupervisorSet {
        project: ProjectId,
        #[arg(long)]
        stream: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long,action=clap::ArgAction::Set)]
        enabled: bool,
        #[arg(long, default_value_t = 10)]
        evaluation_budget: u32,
        #[arg(long, default_value_t = 60)]
        interval_seconds: u32,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Read the latest autonomous evaluations, reasons, source links and action outcomes.
    SupervisorHistory {
        project: ProjectId,
    },
    /// Retire future continuation of a successful archived session, preserving its history.
    CloseSession {
        id: CommandId,
        #[arg(long)]
        expected_stream_revision: u64,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Read the session closure record for any command in its lineage.
    SessionClosure {
        id: CommandId,
    },
    /// Request native compaction for an active agent session (admission is not completion).
    Compact {
        id: CommandId,
        #[arg(long)]
        expected_stream_revision: u64,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Read the latest compaction request and execution state.
    Compaction {
        id: CommandId,
    },
    /// Export persisted message versions as JSONL; creates a new private file.
    Archive {
        id: CommandId,
        #[arg(long)]
        output: std::path::PathBuf,
        /// Extract verified captured binary attachments into a new private directory.
        #[arg(long)]
        attachments: Option<std::path::PathBuf>,
    },
    /// Observed project tokens/cost by model and role; deduplicated archived messages.
    Usage {
        project: ProjectId,
    },
    /// Optional cumulative project token limits (input + output).
    TokenBudget {
        #[command(subcommand)]
        command: TokenBudgetCommand,
    },
    /// Project knowledge with provenance and bounded context selection.
    Knowledge {
        #[command(subcommand)]
        command: KnowledgeCommand,
    },
    /// Set up repositories on THIS machine for a runner.
    Repository {
        #[command(subcommand)]
        command: repository::RepositoryCommand,
    },
    Device {
        #[command(subcommand)]
        command: DeviceCommand,
    },
    Question {
        #[command(subcommand)]
        command: QuestionCommand,
    },
    /// Project metadata (does not clone repositories yet).
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    Ticket {
        #[command(subcommand)]
        command: TicketCommand,
    },
    Stream {
        #[command(subcommand)]
        command: StreamCommand,
    },
    /// Durable runner command history.
    Commands {
        #[arg(long)]
        stream: Option<StreamId>,
    },
    /// Read a page of durable events after a cursor.
    Events {
        #[arg(long, default_value_t = 0)]
        after: u64,
    },
}
#[derive(Subcommand)]
pub enum TokenBudgetCommand {
    Show {
        project: ProjectId,
    },
    Set {
        project: ProjectId,
        #[arg(long)]
        expected_revision: u64,
        /// Nonnegative integer or "unlimited". Zero blocks new starts.
        #[arg(long)]
        work: String,
        #[arg(long)]
        orchestration: String,
        #[arg(long)]
        memory: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
}
pub(crate) fn token_limit(value: &str) -> anyhow::Result<Option<u64>> {
    if value.trim() == "unlimited" {
        Ok(None)
    } else {
        Ok(Some(value.trim().parse()?))
    }
}
#[derive(Subcommand)]
pub enum KnowledgeCommand {
    /// Read a specific note, including retired content and supersession references.
    Show { id: KnowledgeId },
    Add {
        /// Restrict this note to an exact workstream branch (no inheritance).
        #[arg(long)]
        branch: Option<String>,
        /// Atomically retire and replace a note in the same project/ticket/branch scope.
        #[arg(long, requires = "supersedes_revision")]
        supersedes: Option<KnowledgeId>,
        #[arg(long, requires = "supersedes")]
        supersedes_revision: Option<u64>,
        #[arg(long)]
        project: ProjectId,
        #[arg(long)]
        ticket: Option<TicketId>,
        #[arg(long)]
        title: String,
        #[arg(long)]
        content: String,
        #[arg(long)]
        source: String,
        #[arg(long)]
        source_command: Option<CommandId>,
        #[arg(long, default_value_t = 5)]
        priority: u8,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    List {
        #[arg(long)]
        project: ProjectId,
    },
    Context {
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        project: ProjectId,
        #[arg(long)]
        ticket: Option<TicketId>,
        #[arg(long, default_value_t = 8192)]
        budget_bytes: usize,
    },
    Retire {
        id: KnowledgeId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
}
#[derive(Subcommand)]
pub enum DeviceCommand {
    List,
    Revoke {
        id: DeviceId,
    },
    /// Issue a device key directly to a NEW private file (admin only).
    Create {
        #[arg(long)]
        name: String,
        #[arg(long,value_parser=["admin","operator","runner"])]
        role: String,
        #[arg(long)]
        runner: Option<RunnerId>,
        #[arg(long)]
        output: std::path::PathBuf,
    },
}
fn private_file(path: &std::path::Path) -> Result<std::fs::File> {
    Ok(private_options().write(true).create_new(true).open(path)?)
}
fn private_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // Windows inherits the ACL of the operator-selected parent directory.
    options
}
#[derive(Subcommand)]
pub enum QuestionCommand {
    List {
        #[arg(long)]
        command: Option<CommandId>,
    },
    Answer {
        id: QuestionId,
        /// Form field answers as a JSON object.
        #[arg(
            long,
            conflicts_with = "decision",
            required_unless_present = "decision"
        )]
        answer_json: Option<String>,
        #[arg(long,value_parser=["once","always","reject"],required_unless_present="answer_json")]
        decision: Option<String>,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
}
#[derive(Subcommand)]
pub enum StreamCommand {
    Review {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        checkpoint: CommandId,
        #[arg(long)]
        expected_target_commit: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    Integrate {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        review: CommandId,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Transfer a checkpointed stream to a different runner with a new ownership epoch.
    Handoff {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        checkpoint: CommandId,
        #[arg(long)]
        runner: RunnerId,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Capture Git files and context after confirmed runtime removal (ignored files excluded).
    Checkpoint {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Continue the most recent successful, archived session on its owning runner.
    Continue {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        previous_command: CommandId,
        #[arg(long)]
        prompt: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Request a durable scheduling hold and best-effort interrupt.
    Pause {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Release a pre-execution hold or request thaw of a verified dedicated runtime.
    Resume {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Explicitly retry an uncertain container transition with its pinned evidence.
    RetryControl {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        previous_request: RequestId,
        /// JSON file containing the exact persisted proof from snapshot.controls.
        #[arg(long)]
        proof_file: std::path::PathBuf,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Start one OpenCode run in a prepared worktree.
    Run {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        prompt: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Prepare an isolated Git worktree on the owning runner.
    Prepare {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    List {
        #[arg(long)]
        project: Option<ProjectId>,
    },
    Create {
        #[arg(long)]
        project: ProjectId,
        #[arg(long)]
        goal: String,
        #[arg(long)]
        runner: RunnerId,
        #[arg(long)]
        ticket: Vec<TicketId>,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Queue a read-only readiness check, not an agent task.
    Check {
        id: StreamId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
}
#[derive(Subcommand)]
pub enum ProjectCommand {
    /// Edit metadata; repository/base branch are fixed once streams exist.
    Update {
        id: ProjectId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        repository: Option<String>,
        #[arg(long)]
        base_branch: Option<String>,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    /// Replace the project's versioned execution profile.
    Configure {
        id: ProjectId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long, default_value = "")]
        toolchain: String,
        #[arg(long, default_value = "")]
        start_command: String,
        #[arg(long, default_value = "")]
        test_command: String,
        #[arg(long)]
        provider: String,
        #[arg(long)]
        model: String,
        #[arg(long, value_parser = ["cl100k_base", "o200k_base", "p50k_base"], requires = "knowledge_tokens")]
        context_tokenizer: Option<String>,
        #[arg(long, requires = "context_tokenizer")]
        knowledge_tokens: Option<usize>,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    List,
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        repository: String,
        #[arg(long, default_value = "main")]
        base_branch: String,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
}
#[derive(Subcommand)]
pub enum TicketCommand {
    Dependencies {
        id: TicketId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        depends_on: Vec<TicketId>,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    List {
        #[arg(long)]
        project: Option<ProjectId>,
    },
    Create {
        #[arg(long)]
        project: ProjectId,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        acceptance_criteria: String,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(0..=3))]
        priority: u8,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
    Update {
        id: TicketId,
        #[arg(long)]
        expected_revision: u64,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        acceptance_criteria: Option<String>,
        #[arg(long, value_parser = clap::value_parser!(u8).range(0..=3))]
        priority: Option<u8>,
        #[arg(long, value_parser = status)]
        status: Option<TicketState>,
        #[arg(long)]
        request_id: Option<RequestId>,
    },
}
fn status(value: &str) -> Result<TicketState, String> {
    serde_json::from_value(serde_json::Value::String(value.into()))
        .map_err(|_| "Status: backlog, ready, in_progress, blocked, review, done, cancelled".into())
}
fn request(value: Option<RequestId>) -> RequestId {
    let id = value.unwrap_or_default();
    eprintln!("Request-ID: {id} (bei Wiederholung mit --request-id erneut verwenden)");
    id
}
fn print(value: &impl serde::Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

#[path = "commands/dispatch.rs"]
mod dispatch;
pub use dispatch::execute;
