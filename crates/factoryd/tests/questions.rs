use factory_core::*;
use factory_protocol::*;
use factoryd::store::{Store, StoreError};
use serde_json::json;
use std::sync::{Arc, Barrier};
#[path = "cases/termination.rs"]
mod termination_cases;

fn setup(store: &Store) -> (RunnerId, RunnerCommand) {
    let p = store
        .create_project(CreateProject {
            logo: None,
            runner_mapping: None,
            key: None,
            request_id: RequestId::new(),
            name: "questions".into(),
            repository: "/repo".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    store
        .update_profile(
            p.id,
            UpdateProfile {
                request_id: RequestId::new(),
                expected_revision: Revision(1),
                profile: ExecutionProfile {
                    provider_id: "openai".into(),
                    model_id: "test".into(),
                    ..Default::default()
                },
            },
        )
        .unwrap();
    let runner = RunnerId::new();
    let stream = store
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: p.id,
            goal: "ask".into(),
            runner_id: runner,
            ticket_ids: vec![],
        })
        .unwrap();
    let prep = store
        .enqueue(
            stream.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: Revision(1),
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
                        path: "/workspace".into(),
                        branch: stream.branch,
                        base_commit: "a".repeat(40),
                    },
                },
            },
        )
        .unwrap();
    let cmd = store
        .enqueue(
            stream.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: store.snapshot().unwrap().streams[0].revision,
                kind: CommandKind::RunAgent,
                prompt: Some("Ask me".into()),
            },
        )
        .unwrap();
    store
        .acknowledge(
            runner,
            cmd.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
    (runner, cmd)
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
                family:false,
                ownership_epoch: 1,
                questions,
            },
        )
        .unwrap()
}

#[path = "questions/excerpts.rs"]
mod excerpts;
#[path = "questions/freezer.rs"]
mod freezer;
#[path = "questions/control_recovery.rs"]
mod control_recovery;
#[path = "questions/answers.rs"]
mod answers;
