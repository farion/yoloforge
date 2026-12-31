use super::*;

#[tokio::test]
async fn silent_prompt_recovery_wakes_only_the_due_command_without_revision_change() {
    let mut worker = scope(ProjectId::new(), "worktrees/silent");
    worker.command.state = CommandState::Accepted;
    let command = worker.command.clone();
    let mut other = command.clone();
    other.id = CommandId::new();
    let mut lanes = Lanes::default();
    let pending = vec![command.clone(), other.clone()];
    lanes.received(pending.clone(), Some(7), None);
    for item in &pending {
        lanes.observed.insert(item.id, (item.clone(), None));
    }
    let mut execution: agent::Execution = serde_json::from_value(serde_json::json!({
        "workspace":{"path":"worktrees/silent","branch":"test","base_commit":"a".repeat(40)},
        "endpoint":"http://localhost","session_attempted":true,"prompt_attempted":true
    }))
    .unwrap();
    execution.recovery = Some(factory_protocol::AgentRecoveryAction::DeliverPrompt);
    assert!(matches!(
        PassState::after_observation(AgentPhase::Unknown, Some(&execution)),
        PassState::RecheckAt(_)
    ));
    execution.recovery = Some(factory_protocol::AgentRecoveryAction::WaitForPromptReceipt);
    execution.idle_without_result_since_ms = Some(startup::unix_ms() - 4_000);
    let now = std::time::Instant::now();
    let pass = PassState::after_observation(AgentPhase::Starting, Some(&execution));
    let PassState::RecheckAt(due) = pass else {
        panic!("missing prompt recovery deadline")
    };
    assert!((5_000..=6_100).contains(&due.duration_since(now).as_millis()));
    lanes.start(worker, move |_| (Ok(pass), Output::new()));
    tokio::time::timeout(Duration::from_secs(2), lanes.changed.notified())
        .await
        .unwrap();
    lanes.collect(&health::Health::default()).await.unwrap();
    lanes.received(pending, Some(7), None);
    assert_eq!(lanes.retry_deadline(), Some(due));
    lanes.expire_rechecks(due - Duration::from_millis(1));
    assert!(lanes.unchanged(&command));
    lanes.expire_rechecks(due);
    assert!(!lanes.unchanged(&command));
    assert!(lanes.unchanged(&other));
    assert_eq!(lanes.retry_deadline(), None);
    execution.recovery = None;
    execution.idle_without_result_since_ms = None;
    for phase in [AgentPhase::Running, AgentPhase::WaitingInput] {
        assert_eq!(
            PassState::after_observation(phase, Some(&execution)),
            PassState::Waiting
        );
    }
}
#[test]
fn streaming_bursts_have_one_fixed_deadline_and_never_delay_stop_or_completion() {
    let mut lanes = Lanes::default();
    let id = CommandId::new();
    let now = std::time::Instant::now();
    assert!(!lanes.defer_output(id, true, now));
    lanes.last_output.insert(id, now);
    for ms in 1..1000 {
        assert!(lanes.defer_output(id, true, now + Duration::from_millis(ms)));
        assert_eq!(lanes.retry_deadline(), Some(now + Duration::from_secs(1)));
    }
    assert!(!lanes.defer_output(id, true, now + Duration::from_secs(1)));
    assert_eq!(lanes.retry_deadline(), None);
    lanes.last_output.insert(id, now + Duration::from_secs(1));
    assert!(lanes.defer_output(id, true, now + Duration::from_millis(1001)));
    assert!(!lanes.defer_output(id, false, now + Duration::from_millis(1002)));
    assert_eq!(lanes.retry_deadline(), None);
}
#[test]
fn text_only_delivery_never_consumes_a_command_input_or_native_transition() {
    let mut command = scope(ProjectId::new(), "worktrees/live").command;
    command.state = CommandState::Accepted;
    let mut lanes = Lanes::default();
    lanes.received(vec![command.clone()], Some(2), None);
    lanes
        .observed
        .insert(command.id, (command.clone(), Some((10, 3))));
    assert!(lanes.output_only(&command, Some((105, 3))));
    assert!(!lanes.output_only(&command, Some((106, 4))));
    let mut changed = command.clone();
    changed.ownership_epoch += 1;
    assert!(!lanes.output_only(&changed, Some((105, 3))));
    lanes.received(vec![command.clone()], Some(3), Some(vec![CommandId::new()]));
    assert!(lanes.output_only(&command, Some((105, 3))));
    lanes.received(vec![command.clone()], Some(4), Some(vec![command.id]));
    assert!(!lanes.output_only(&command, Some((105, 3))));
}
#[test]
fn factory_revision_changes_preserve_concrete_publication_retry_deadlines() {
    let command = scope(ProjectId::new(), "worktrees/retry").command;
    let mut lanes = Lanes::default();
    lanes.received(vec![command.clone()], Some(1), None);
    let due = std::time::Instant::now() + Duration::from_secs(15);
    lanes.publication_retry_after.insert(command.id, due);
    for revision in 2..100 {
        lanes.received(vec![command.clone()], Some(revision), None);
    }
    assert_eq!(lanes.publication_retry_after.get(&command.id), Some(&due));
    lanes.received(vec![command.clone()], None, None);
    assert_eq!(lanes.publication_retry_after.get(&command.id), Some(&due));
}

#[test]
fn empty_native_session_resumes_delivery_at_original_deadline_without_an_event() {
    let mut command = scope(ProjectId::new(), "worktrees/delivery").command;
    command.state = CommandState::Accepted;
    let mut lanes = Lanes::default();
    let now = std::time::Instant::now();
    assert_eq!(
        PassState::idle_recheck(
            AgentPhase::Starting,
            Some(AgentRecoveryAction::DeliverPrompt),
            None,
            9000,
            now
        ),
        PassState::RecheckAt(now + Duration::from_secs(3))
    );
    let PassState::RecheckAt(due) =
        PassState::idle_recheck(AgentPhase::Starting, None, Some(1000), 9000, now)
    else {
        panic!("missing delivery deadline")
    };
    assert_eq!(due, now + Duration::from_secs(2));
    lanes.recheck_due.insert(command.id, due);
    lanes.observed.insert(command.id, (command.clone(), None));
    assert_eq!(lanes.retry_deadline(), Some(due));
    lanes.expire_rechecks(now);
    assert!(lanes.unchanged(&command));
    lanes.expire_rechecks(due);
    assert!(!lanes.unchanged(&command));
    assert_eq!(lanes.retry_deadline(), None);
    for phase in [
        AgentPhase::WaitingInput,
        AgentPhase::Running,
        AgentPhase::Succeeded,
    ] {
        assert_eq!(
            PassState::idle_recheck(phase, None, Some(1000), 9000, now),
            PassState::Waiting
        );
    }
}

#[test]
fn completed_workspace_does_not_repeat_admission_from_an_inflight_inbox() {
    let mut local = scope(ProjectId::new(), "worktrees/completed").command;
    local.kind = CommandKind::PrepareWorkspace;
    local.state = CommandState::Succeeded;
    let mut inbox = local.clone();
    for state in [CommandState::Pending, CommandState::Accepted] {
        inbox.state = state;
        assert!(confirmed_assignment(&inbox, &local, true));
        assert!(
            !confirmed_assignment(&inbox, &local, false),
            "Unsent results must still be delivered"
        );
    }
    inbox.ownership_epoch += 1;
    assert!(!confirmed_assignment(&inbox, &local, true));
}

#[test]
fn unchanged_accepted_commands_sleep_until_a_factory_input_or_command_change() {
    let mut command = scope(ProjectId::new(), "worktrees/paused").command;
    command.state = CommandState::Accepted;
    let mut lanes = Lanes::default();
    lanes.received(vec![command.clone()], Some(7), None);
    lanes.observed.insert(command.id, (command.clone(), None));
    for _ in 0..100 {
        assert!(lanes.unchanged(&command));
    }
    // A transport timeout re-reading the same revision is not new work.
    lanes.received(vec![command.clone()], Some(7), None);
    assert!(lanes.unchanged(&command));
    // A resume/answer can change an input without changing RunnerCommand.
    lanes.received(vec![command.clone()], Some(8), None);
    assert!(!lanes.unchanged(&command));
    lanes.observed.insert(command.id, (command.clone(), None));
    let mut reassigned = command.clone();
    reassigned.ownership_epoch += 1;
    assert!(!lanes.unchanged(&reassigned));
    lanes.received(vec![command.clone()], None, None);
    assert!(
        !lanes.unchanged(&command),
        "Older servers keep their reconciliation semantics"
    );
}

#[tokio::test]
async fn command_receive_preserves_the_existing_wakeup_and_optional_revision_headers() {
    use axum::{routing::get, Json, Router};
    let router = Router::new().route(
        "/v1/runners/{runner}/commands",
        get(|| async {
            (
                [
                    ("x-factory-command-wakeup", "1"),
                    ("x-factory-command-revision", "42"),
                ],
                Json(Vec::<RunnerCommand>::new()),
            )
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = FactoryClient::new(
        &format!("http://{address}"),
        "test-command-wakeup-token-at-least-32",
    )
    .unwrap();
    let (commands, revision) = client
        .pending_channel_update(RunnerId::new(), RegistrationId::new(), 0, &[])
        .await
        .unwrap();
    assert!(commands.is_empty());
    assert_eq!(revision, Some(42));
    server.abort();
}

#[tokio::test]
async fn native_wakeups_do_not_cancel_and_recreate_the_factory_long_poll() {
    use axum::{
        response::sse::{Event, Sse},
        routing::get,
        Router,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let router = Router::new().route(
        "/v1/runners/{runner}/commands",
        get({
            let (calls, entered, release) = (calls.clone(), entered.clone(), release.clone());
            move || {
                let (calls, entered, release) = (calls.clone(), entered.clone(), release.clone());
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    entered.notify_one();
                    release.notified().await;
                    Sse::new(futures_util::stream::once(async {
                        Ok::<_, std::convert::Infallible>(
                            Event::default()
                                .event("commands")
                                .json_data((Vec::<RunnerCommand>::new(), 2_u64))
                                .unwrap(),
                        )
                    }))
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = FactoryClient::new(
        &format!("http://{address}"),
        "test-command-wakeup-token-at-least-32",
    )
    .unwrap();
    let (runner, registration) = (RunnerId::new(), RegistrationId::new());
    let mut lanes = Lanes::default();
    tokio::select! {
        _=lanes.receive(&client,runner,registration,&[])=>panic!("Receive returned before release"),
        _=entered.notified()=>{},
    }
    for _ in 0..3 {
        let wakeup = lanes.wakeup();
        wakeup.notify_one();
        tokio::select! {
            _=lanes.receive(&client,runner,registration,&[])=>panic!("Native wakeup ended the HTTP request"),
            _=wakeup.notified()=>{},
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    release.notify_one();
    let (_, revision, scope) = lanes
        .receive(&client, runner, registration, &[])
        .await
        .unwrap();
    assert!(scope.is_none());
    assert_eq!(revision, Some(2));
    server.abort();
}

#[test]
fn permanent_conflicts_wait_for_changed_state_without_reserving_other_work() {
    let mut command = scope(ProjectId::new(), "worktrees/rejected").command;
    let other = scope(ProjectId::new(), "worktrees/other");
    let mut lanes = Lanes::default();
    lanes.rejected_state.insert(
        command.id,
        (
            command.state,
            command.ownership_epoch,
            command.agent_progress.clone(),
        ),
    );
    for _ in 0..100 {
        assert!(lanes.awaits_reconciliation(&command));
    }
    assert!(lanes.is_empty());
    assert!(lanes.blocker(&other).is_none());
    command.ownership_epoch += 1;
    assert!(!lanes.awaits_reconciliation(&command));
    assert!(lanes.rejected_state.is_empty());
}

#[test]
fn publication_backoff_never_reserves_an_execution_lane_or_worktree() {
    let project = ProjectId::new();
    let upload = scope(project, "worktrees/upload");
    let next = scope(project, "worktrees/next");
    let mut lanes = Lanes::default();
    lanes.publication_retry_after.insert(
        upload.command.id,
        std::time::Instant::now() + Duration::from_secs(15),
    );
    assert!(lanes.is_empty());
    assert!(lanes.blocker(&next).is_none());
    lanes.retain(&[upload.command], &health::Health::default());
    assert_eq!(lanes.publication_retry_after.len(), 1);
    lanes.retain(&[], &health::Health::default());
    assert!(lanes.publication_retry_after.is_empty());
}

#[test]
fn wait_reports_keep_native_identity_and_distinguish_turn_and_workspace_dependencies() {
    let scope = scope(ProjectId::new(), "worktrees/intent");
    for reason in [
        policy::Blocker::Session,
        policy::Blocker::Preparation,
        policy::Blocker::Worktree,
        policy::Blocker::Git,
    ] {
        let report = wait_report(&scope.command, reason);
        assert_eq!(report.ownership_epoch, scope.command.ownership_epoch);
        assert_eq!(report.progress.session_id, scope.command.session_id());
        assert_eq!(
            report.progress.message_id,
            agent_message_id(scope.command.id)
        );
        assert_eq!(report.progress.phase, AgentPhase::Unknown);
        assert!(report.progress.summary.contains(reason.detail()));
        let action = report.recovery.unwrap();
        assert!(action.failure_state(false).is_none());
        assert_eq!(action.wait_state(false).unwrap().pill_status(), "technical");
        assert_eq!(
            action.wait_state(true).unwrap().overview(),
            TicketState::Validating.overview()
        );
        assert_eq!(
            action == AgentRecoveryAction::WaitForTurn,
            reason == policy::Blocker::Session
        );
    }
}

fn scope(project: ProjectId, path: &str) -> Scope {
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
        "ownership_epoch": 1, "kind": "run_agent", "state": "pending", "created_unix_ms": 1,
        "workspace_spec": {"project_id": project, "branch": path, "base_branch": "main"},
        "agent_spec": {"role": "implementer", "prompt": "Hello", "profile": ExecutionProfile::default()}
    })).unwrap();
    let plan = workspace::Plan {
        spec: command.workspace_spec.clone().unwrap(),
        repository: "repo".into(),
        common_dir: "repo/.git".into(),
        path: path.into(),
        commit: "head".into(),
        ready: true,
    };
    Scope {
        command,
        plan: Some(plan),
        observation_only: false,
    }
}

fn checkout_chat(project: ProjectId) -> Scope {
    let mut chat = scope(project, "unused-factory-plan");
    let spec = chat.command.workspace_spec.as_mut().unwrap();
    spec.branch = factory_protocol::directs::CHECKOUT_WORKSPACE.into();
    spec.setup = Some(ProjectSetup {
        runner_id: chat.command.runner_id,
        repository_source: String::new(),
        repository_path: "/personal/project".into(),
        service_registration: String::new(),
        harness: None,
    });
    chat.plan = None;
    chat.command.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
    chat
}

#[test]
fn existing_checkout_chats_do_not_require_or_reserve_factory_worktrees() {
    let project = ProjectId::new();
    let mut chat = checkout_chat(project);
    let mut factory = scope(project, "worktrees/intent");
    factory.command.agent_spec.as_mut().unwrap().role = "implementer".into();
    let plan = factory.plan.clone();
    for kind in [
        CommandKind::RunAgent,
        CommandKind::PrepareWorkspace,
        CommandKind::TargetGit,
    ] {
        factory.command.kind = kind;
        for known_plan in [true, false] {
            factory.plan = if known_plan { plan.clone() } else { None };
            assert_eq!(
                chat.blocker(&factory),
                None,
                "Chat cannot need a Factory plan: {kind:?}"
            );
            assert_eq!(
                factory.blocker(&chat),
                None,
                "Chat cannot reserve Factory Git access: {kind:?}"
            );
        }
    }
    assert_eq!(chat.blocker(&checkout_chat(project)), None);
    chat.command.kind = CommandKind::PrepareWorkspace;
    chat.command.agent_spec = None;
    assert_eq!(
        chat.blocker(&factory),
        None,
        "Directory binding also needs no Git lane"
    );
    assert_eq!(factory.blocker(&chat), None);

    factory.command.stream_id = chat.command.stream_id;
    assert_eq!(
        chat.blocker(&factory),
        None,
        "Chats have no Factory admission, even for the same stream"
    );
    assert_eq!(factory.blocker(&chat), None);
    factory.command.stream_id = StreamId::new();
    chat.command.kind = CommandKind::RunAgent;
    factory.command.kind = CommandKind::RunAgent;
    factory.command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: chat.command.id,
        previous_command_id: chat.command.id,
    });
    assert_eq!(chat.blocker(&factory), None);
    assert_eq!(factory.blocker(&chat), None);
}

#[tokio::test]
async fn slow_command_does_not_block_new_chat_in_same_project() {
    let project = ProjectId::new();
    let mut slow = scope(project, "worktrees/slow");
    slow.command.agent_spec.as_mut().unwrap().role = "implementer".into();
    let mut lanes = Lanes::default();
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel();
    lanes.start(slow, move |_| {
        entered.send(()).unwrap();
        blocked.recv().unwrap();
        (Ok(PassState::Waiting), Output::new())
    });
    waiting.await.unwrap();
    let chat = checkout_chat(project);
    assert!(lanes.blocker(&chat).is_none());
    let mut preparation = checkout_chat(project);
    preparation.command.kind = CommandKind::PrepareWorkspace;
    preparation.command.agent_spec = None;
    preparation.plan = None;
    assert!(lanes.blocker(&preparation).is_none());
    let (started, received) = tokio::sync::oneshot::channel();
    lanes.start(chat, move |_| {
        started.send(()).unwrap();
        (Ok(PassState::Waiting), Output::new())
    });
    let started = tokio::time::timeout(Duration::from_secs(2), received).await;
    // Release even when the assertion fails: never strand a blocking worker.
    release.send(()).unwrap();
    started.unwrap().unwrap();
    for (_, lane) in lanes.active.drain() {
        lane.task.await.unwrap().0.unwrap();
    }
}

#[test]
fn missing_execution_observation_does_not_reserve_unrelated_worktrees() {
    let project = ProjectId::new();
    let mut recovery = scope(project, "lost");
    recovery.plan = None;
    recovery.observation_only = true;
    let mut review = scope(project, "review");
    review.command.agent_spec.as_mut().unwrap().role = "reviewer".into();
    assert!(recovery.blocker(&review).is_none());
    assert!(review.blocker(&recovery).is_none());
    review.command.stream_id = recovery.command.stream_id;
    assert!(review.blocker(&recovery).is_some());
    review.command.stream_id = StreamId::new();
    review.command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: recovery.command.id,
        previous_command_id: recovery.command.id,
    });
    assert!(review.blocker(&recovery).is_some());
    review.command.agent_spec.as_mut().unwrap().continuation = None;
    recovery.observation_only = false;
    assert!(
        review.blocker(&recovery).is_some(),
        "Actual Git access still needs its workspace binding"
    );
}

#[test]
fn same_session_overlapping_paths_and_target_git_keep_their_locks() {
    let project = ProjectId::new();
    let chat = scope(project, "worktrees/chat");
    let mut other = scope(project, "worktrees/other");
    assert!(chat.blocker(&other).is_none()); // shared common Git directory is OK for isolated agents
    other.command.stream_id = chat.command.stream_id;
    assert_eq!(chat.blocker(&other), Some(policy::Blocker::Worktree));
    other.command.stream_id = StreamId::new();
    other.command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: chat.command.id,
        previous_command_id: chat.command.id,
    });
    assert_eq!(chat.blocker(&other), Some(policy::Blocker::Session));
    other.command.agent_spec.as_mut().unwrap().continuation = None;
    other.plan.as_mut().unwrap().path = "worktrees/chat/nested".into();
    assert!(chat.blocker(&other).is_some());
    other.plan.as_mut().unwrap().path = "worktrees/other".into();
    other.command.kind = CommandKind::TargetGit;
    assert_eq!(chat.blocker(&other), Some(policy::Blocker::Git));
    other.plan.as_mut().unwrap().common_dir = "another/.git".into();
    assert!(chat.blocker(&other).is_none());
    other.plan = None;
    assert!(chat.blocker(&other).is_some());
}

#[test]
fn preparations_and_unknown_bindings_stay_serialized() {
    let project = ProjectId::new();
    let mut first = scope(project, "first");
    let mut second = scope(project, "second");
    for scope in [&mut first, &mut second] {
        scope.command.kind = CommandKind::PrepareWorkspace;
        scope.plan = None;
    }
    assert!(first.blocker(&second).is_some());
    second.command.kind = CommandKind::RunAgent;
    assert!(first.blocker(&second).is_some());
}

#[tokio::test]
async fn factory_workspace_wait_clears_after_preparation_and_next_poll_can_start_agent() {
    let project = ProjectId::new();
    let chat = scope(project, "worktrees/chat");
    let mut preparation = scope(project, "worktrees/chat");
    preparation.command.stream_id = chat.command.stream_id;
    preparation.command.kind = CommandKind::PrepareWorkspace;
    preparation.plan = None;
    let mut lanes = Lanes::default();
    let (release, blocked) = std::sync::mpsc::channel();
    lanes.start(preparation, move |_| {
        blocked.recv().unwrap();
        (Ok(PassState::Waiting), Output::new())
    });
    assert_eq!(lanes.blocker(&chat), Some(policy::Blocker::Preparation));
    release.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while lanes.active.values().any(|lane| !lane.task.is_finished()) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    lanes.collect(&health::Health::default()).await.unwrap();
    assert!(lanes.blocker(&chat).is_none());
    lanes.start(chat, |_| (Ok(PassState::Waiting), Output::new()));
    for (_, lane) in lanes.active.drain() {
        lane.task.await.unwrap().0.unwrap();
    }
}

#[test]
fn read_only_agents_keep_their_independent_lane() {
    let mut first = scope(ProjectId::new(), "first");
    let mut second = scope(ProjectId::new(), "second");
    for scope in [&mut first, &mut second] {
        let agent = scope.command.agent_spec.as_mut().unwrap();
        agent.role = "orchestrator".into();
        agent.read_only = true;
    }
    assert!(first.blocker(&second).is_none());
}

#[test]
fn project_automation_and_its_preparation_never_queue_behind_isolated_intents() {
    let project = ProjectId::new();
    let mut intent = scope(project, "worktrees/intent");
    intent.command.agent_spec.as_mut().unwrap().role.clear();
    for role in [
        "orchestrator",
        "orchestrator-question",
        "supervisor",
        "memorizer",
        "release-agent",
        "merger",
    ] {
        let mut automation = scope(project, "worktrees/automation");
        automation.command.agent_spec.as_mut().unwrap().role = role.into();
        assert!(automation.blocker(&intent).is_none(), "{role}");
        assert!(intent.blocker(&automation).is_none(), "{role}");
        automation.command.kind = CommandKind::PrepareWorkspace;
        automation.command.agent_spec = None;
        automation.plan = None;
        assert!(automation.blocker(&intent).is_none(), "prepare {role}");
        assert!(intent.blocker(&automation).is_none(), "prepare {role}");
        automation.plan = Some(intent.plan.as_ref().unwrap().clone());
        assert!(
            automation.blocker(&intent).is_some(),
            "overlapping prepare {role}"
        );
        automation.plan = None;
        automation.command.stream_id = intent.command.stream_id;
        assert!(automation.blocker(&intent).is_some(), "same stream {role}");
    }
}

#[test]
fn new_commands_get_priority_and_serial_retries_rotate() {
    let project = ProjectId::new();
    let first = scope(project, "first").command;
    let second = scope(project, "second").command;
    let pending = [first, second];
    let mut lanes = Lanes::default();
    assert_eq!(lanes.order(&pending, &[pending[0].id])[0].id, pending[1].id);
    let known: Vec<_> = pending.iter().map(|c| c.id).collect();
    let first_turn = lanes.order(&pending, &known)[0].id;
    let second_turn = lanes.order(&pending, &known)[0].id;
    assert_ne!(first_turn, second_turn);
}
