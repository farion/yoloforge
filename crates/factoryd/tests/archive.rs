use factory_core::*;
use factory_protocol::*;
use factoryd::store::{Store, StoreError};
use serde_json::json;
#[path = "support/agent.rs"]
mod agent_fixture;
#[path = "support/project.rs"]
mod project_fixture;
#[path = "support/stream.rs"]
mod stream_fixture;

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
    let project = project_fixture::create_project(store, "archive", "/repo");
    agent_fixture::configure_openai(store, &project, "gpt-6-astra");
    let stream = store
        .create_stream(stream_fixture::stream_request(
            project.id,
            RunnerId::new(),
            "archive",
            vec![],
        ))
        .unwrap();
    agent_fixture::start_agent(store, &stream, "/prepared", "Archive test")
}

#[path = "archive/cleanup.rs"]
mod cleanup;
#[path = "archive/compatibility.rs"]
mod compatibility;
#[path = "archive/continuations.rs"]
mod continuations;
#[path = "archive/durability.rs"]
mod durability;
#[path = "archive/interrupts.rs"]
mod interrupts;
#[path = "archive/supervision.rs"]
mod supervision;
#[path = "archive/supervisor_fencing.rs"]
mod supervisor_fencing;
#[path = "archive/usage.rs"]
mod usage;
#[path = "archive/windows.rs"]
mod windows;
use cleanup::supervisor;
