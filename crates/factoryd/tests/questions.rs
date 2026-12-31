use factory_core::*;
use factory_protocol::*;
use factoryd::store::{Store, StoreError};
use serde_json::json;
use std::sync::{Arc, Barrier};
#[path = "support/agent.rs"]
mod agent_fixture;
#[path = "support/project.rs"]
mod project_fixture;
#[path = "support/stream.rs"]
mod stream_fixture;
#[path = "cases/termination.rs"]
mod termination_cases;

fn setup(store: &Store) -> (RunnerId, RunnerCommand) {
    let project = project_fixture::create_project(store, "questions", "/repo");
    agent_fixture::configure_openai(store, &project, "test");
    let runner = RunnerId::new();
    let stream = store
        .create_stream(stream_fixture::stream_request(
            project.id,
            runner,
            "ask",
            vec![],
        ))
        .unwrap();
    let command = agent_fixture::start_agent(store, &stream, "/workspace", "Ask me");
    (runner, command)
}
fn external(command: CommandId) -> ExternalQuestion {
    ExternalQuestion {
        external_id: "form_factory_test".into(),
        kind: QuestionKind::Form,
        payload: json!({"id":"form_factory_test","sessionID":agent_session_id(command),"title":"Choose","fields":[{"key":"choice","type":"string","required":true}]}),
    }
}

fn uncertain_thaw(store: &Store) -> (RunnerId, RunnerCommand, StreamControl) {
    let (runner, cmd) = setup(store);
    let pause = store
        .set_control(
            cmd.stream_id,
            SetControl {
                request_id: RequestId::new(),
                expected_revision: store.snapshot().unwrap().streams[0].revision,
                action: ControlAction::Pause,
            },
        )
        .unwrap();
    store
        .report_control(
            runner,
            cmd.id,
            ReportControl {
                native_session_present: None,
                control_request: pause.request_id,
                ownership_epoch: 1,
                state: PauseState::Frozen,
                summary: "frozen".into(),
                proof: Some(ContainmentProof {
                    container_id: "a".repeat(64),
                    started_at: "2026-11-21T10:00:00Z".into(),
                    frozen: true,
                    observed_unix_ms: 1000,
                }),
            },
        )
        .unwrap();
    let resume = store
        .set_control(
            cmd.stream_id,
            SetControl {
                request_id: RequestId::new(),
                expected_revision: store.snapshot().unwrap().streams[0].revision,
                action: ControlAction::Resume,
            },
        )
        .unwrap();
    let unknown = store
        .report_control(
            runner,
            cmd.id,
            ReportControl {
                native_session_present: None,
                control_request: resume.request_id,
                ownership_epoch: 1,
                state: PauseState::InterruptUnverified,
                summary: "thaw uncertain".into(),
                proof: None,
            },
        )
        .unwrap();
    (runner, cmd, unknown)
}
fn retry_body(store: &Store, unknown: &StreamControl) -> RetryControl {
    RetryControl {
        request_id: RequestId::new(),
        expected_revision: store.snapshot().unwrap().streams[0].revision,
        previous_request: unknown.request_id,
        expected_proof: unknown.proof.clone().unwrap(),
        reason: "Operator checked the dedicated runtime; retry the original thaw".into(),
    }
}

fn sync(
    store: &Store,
    runner: RunnerId,
    cmd: CommandId,
    questions: Vec<ExternalQuestion>,
) -> Vec<Question> {
    store
        .sync_questions(
            runner,
            cmd,
            QuestionSnapshot {
                family: false,
                ownership_epoch: 1,
                questions,
            },
        )
        .unwrap()
}

#[path = "questions/answers.rs"]
mod answers;
#[path = "questions/control_recovery.rs"]
mod control_recovery;
#[path = "questions/excerpts.rs"]
mod excerpts;
#[path = "questions/freezer.rs"]
mod freezer;
