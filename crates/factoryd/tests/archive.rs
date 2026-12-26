use factory_core::*;
use factory_protocol::*;
use factoryd::store::{Store, StoreError};
use serde_json::json;

fn finish_agent(store: &Store, c: &RunnerCommand, summary: String) {
    store
        .report_archive(
            c.runner_id,
            c.id,
            ReportArchive {
                ownership_epoch: c.ownership_epoch,
                batch: ArchiveBatch {
                    session_id: c.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
    store
        .complete(
            c.runner_id,
            c.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: c.ownership_epoch,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: c.session_id(),
                        message_id: agent_message_id(c.id),
                        phase: AgentPhase::Succeeded,
                        summary,
                    },
                },
            },
        )
        .unwrap();
}

fn command(store: &Store) -> RunnerCommand {
    let p = store
        .create_project(CreateProject {
            logo: None,
            runner_mapping: None,
            key: None,
            request_id: RequestId::new(),
            name: "archive".into(),
            repository: "/repo".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    store
        .update_profile(
            p.id,
            UpdateProfile {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                profile: ExecutionProfile {
                    provider_id: "openai".into(),
                    model_id: "gpt-6-astra".into(),
                    ..Default::default()
                },
            },
        )
        .unwrap();
    let runner = RunnerId::new();
    let s = store
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: p.id,
            runner_id: runner,
            goal: "archive".into(),
            ticket_ids: vec![],
        })
        .unwrap();
    let prep = store
        .enqueue(
            s.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: s.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
        )
        .unwrap();
    store
        .acknowledge(
            runner,
            prep.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
    store
        .complete(
            runner,
            prep.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Workspace {
                    workspace: Workspace {
                        path: "/prepared".into(),
                        branch: s.branch,
                        base_commit: "a".repeat(40),
                    },
                },
            },
        )
        .unwrap();
    let c = store
        .enqueue(
            s.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: store.snapshot().unwrap().streams[0].revision,
                kind: CommandKind::RunAgent,
                prompt: Some("Archive test".into()),
            },
        )
        .unwrap();
    store
        .acknowledge(
            runner,
            c.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap()
}

#[path = "archive/windows.rs"]
mod windows;
#[path = "archive/compatibility.rs"]
mod compatibility;
#[path = "archive/cleanup.rs"]
mod cleanup;
#[path = "archive/supervision.rs"]
mod supervision;
#[path = "archive/supervisor_fencing.rs"]
mod supervisor_fencing;
#[path = "archive/continuations.rs"]
mod continuations;
#[path = "archive/usage.rs"]
mod usage;
#[path = "archive/interrupts.rs"]
mod interrupts;
#[path = "archive/durability.rs"]
mod durability;
use cleanup::supervisor;
