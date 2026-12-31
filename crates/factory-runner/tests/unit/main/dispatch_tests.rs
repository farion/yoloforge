use super::*;

impl Args {
    pub(crate) fn for_test(runner: RunnerId, extra: &[&str]) -> Self {
        let id = runner.to_string();
        let base = ["factory-runner", "--id", &id, "--name", "test"];
        Self::try_parse_from(base.into_iter().chain(extra.iter().copied())).unwrap()
    }
}

pub(crate) fn agent_command(runner: RunnerId, state: CommandState) -> RunnerCommand {
    command(runner, CommandKind::RunAgent, state)
}

pub(crate) fn command(
    runner_id: RunnerId,
    kind: CommandKind,
    state: CommandState,
) -> RunnerCommand {
    RunnerCommand {
        id: CommandId::new(),
        intent_key: None,
        stream_id: StreamId::new(),
        runner_id,
        ownership_epoch: 1,
        kind,
        state,
        result: None,
        created_unix_ms: 1,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn journal_wakeups_preserve_delivery_backoff_without_delaying_new_results() {
    use axum::{http::StatusCode, routing::post, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/v1/runners/{runner}/commands/{command}/ack",
        post({
            let calls = calls.clone();
            move || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { StatusCode::SERVICE_UNAVAILABLE }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let runner = RunnerId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "delivery-test",
        "--server",
        &endpoint,
    ]);
    let temp = tempfile::tempdir().unwrap();
    let journal = Journal::open(&temp.path().join("journal"), &endpoint, runner).unwrap();
    let command = command(runner, CommandKind::CheckOpenCode, CommandState::Pending);
    let mut record = journal.receive(command.clone()).unwrap();
    record.result = Some(OpenCodeStatus::NotConfigured.into());
    journal.save(&record).unwrap();
    let client = FactoryClient::new(&endpoint, "test-result-delivery-token-at-least-32").unwrap();
    let registration = RegistrationId::new();
    let health = health::Health::default();
    let mut next = 0;
    let mut retries = std::collections::HashMap::new();
    let due = command_maintenance(
        &client,
        &journal,
        &args,
        registration,
        &mut next,
        &mut retries,
        &health,
    )
    .await
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(due.is_some_and(|due| due > std::time::Instant::now()));
    assert_eq!(
        command_maintenance(
            &client,
            &journal,
            &args,
            registration,
            &mut next,
            &mut retries,
            &health
        )
        .await
        .unwrap(),
        due
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "A local wakeup must not retry the same HTTP failure"
    );
    let mut newer = command;
    newer.id = CommandId::new();
    newer.stream_id = StreamId::new();
    let mut record = journal.receive(newer).unwrap();
    record.result = Some(OpenCodeStatus::NotConfigured.into());
    journal.save(&record).unwrap();
    command_maintenance(
        &client,
        &journal,
        &args,
        registration,
        &mut next,
        &mut retries,
        &health,
    )
    .await
    .unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "A new result must not inherit another result's retry deadline"
    );
    server.abort();
}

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
        let received =
            tokio::time::timeout_at(committed + Duration::from_millis(50), inbox.recv()).await;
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
    }))
    .unwrap()
}

#[test]
fn every_new_agent_session_continues_immediately_and_only_once() {
    let mut command = direct();
    let mut progress = AgentProgress {
        session_id: command.session_id(),
        message_id: agent_message_id(command.id),
        phase: AgentPhase::Starting,
        summary: agent::SESSION_CREATED_WITHOUT_PROMPT.into(),
    };
    for role in [
        factory_protocol::directs::ROLE,
        "implementer",
        "orchestrator",
        "reviewer",
        factory_protocol::releases::AGENT_ROLE,
        "",
    ] {
        command.agent_spec.as_mut().unwrap().role = role.into();
        assert!(continue_agent_start(&command, &progress, false), "{role}");
        assert!(!continue_agent_start(&command, &progress, true), "{role}");
    }
    progress.summary = "Wartet auf MCP".into();
    assert!(!continue_agent_start(&command, &progress, false));
    for summary in [
        factory_protocol::directs::PROMPT_DELIVERY_WAIT,
        factory_protocol::directs::PROMPT_QUEUED_WAIT,
        factory_protocol::directs::PROMPT_HISTORY_WAIT,
    ] {
        progress.summary = summary.into();
        assert!(!continue_agent_start(&command, &progress, false));
    }
    progress.summary = agent::SESSION_CREATED_WITHOUT_PROMPT.into();
    for phase in [
        AgentPhase::Running,
        AgentPhase::WaitingInput,
        AgentPhase::Failed,
        AgentPhase::Succeeded,
    ] {
        progress.phase = phase;
        assert!(!continue_agent_start(&command, &progress, false));
    }
    progress.phase = AgentPhase::Starting;
    command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: CommandId::new(),
        previous_command_id: CommandId::new(),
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
        root_command_id: first.id,
        previous_command_id: first.id,
    });
    assert!(!independent_sessions(&first, &second));
    assert!(paths_overlap(Path::new("repo"), Path::new("repo/worktree")));
    assert!(!paths_overlap(
        Path::new("repo/first"),
        Path::new("repo/second")
    ));
}
