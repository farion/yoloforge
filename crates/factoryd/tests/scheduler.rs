use factory_core::*;
use factory_protocol::*;
use factoryd::store::Store;

fn status(s: &Store, id: TicketId, status: TicketState) {
    let t = s
        .snapshot()
        .unwrap()
        .tickets
        .into_iter()
        .find(|t| t.id == id)
        .unwrap();
    assert_eq!(status, TicketState::Ready);
    s.run_intent_action(
        id,
        RunIntentAction {
            request_id: RequestId::new(),
            expected_revision: t.revision,
            action: IntentAction::Requeue,
        },
        None,
    )
    .unwrap();
}
#[test]
fn concurrent_ticks_respect_parallelism_and_resume_without_a_legacy_start_budget() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Scheduled".into(),
            repository: "/repo".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    s.update_profile(
        p.id,
        UpdateProfile {
            request_id: RequestId::new(),
            expected_revision: p.revision,
            profile: ExecutionProfile {
                provider_id: "openai".into(),
                model_id: "test".into(),
                ..Default::default()
            },
        },
    )
    .unwrap();
    let tickets = (0..3)
        .map(|n| {
            s.create_ticket(CreateTicket {
                request_id: RequestId::new(),
                project_id: p.id,
                title: format!("Task {n}"),
                description: "implement".into(),
                acceptance_criteria: "tests".into(),
                priority: n,
            })
            .unwrap()
        })
        .collect::<Vec<_>>();
    s.set_dependencies(
        tickets[2].id,
        SetDependencies {
            request_id: RequestId::new(),
            expected_revision: tickets[2].revision,
            depends_on: vec![tickets[0].id],
        },
    )
    .unwrap();
    assert!(s
        .set_dependencies(
            tickets[0].id,
            SetDependencies {
                request_id: RequestId::new(),
                expected_revision: tickets[0].revision,
                depends_on: vec![tickets[2].id]
            }
        )
        .is_err());
    for t in &tickets {
        status(&s, t.id, TicketState::Ready);
    }
    let runners = vec![RunnerId::new(), RunnerId::new()];
    s.set_scheduler(
        p.id,
        SetScheduler {
            request_id: RequestId::new(),
            expected_revision: Revision(0),
            enabled: true,
            runner_ids: runners,
            max_parallel: 2,
        },
    )
    .unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
    let threads = (0..2)
        .map(|_| {
            let path = path.clone();
            let b = barrier.clone();
            std::thread::spawn(move || {
                let s = Store::open_test(&path).unwrap();
                b.wait();
                s.scheduler_tick().unwrap();
            })
        })
        .collect::<Vec<_>>();
    barrier.wait();
    for t in threads {
        t.join().unwrap();
    }
    let snap = s.snapshot().unwrap();
    assert_eq!(snap.streams.len(), 2);
    assert_eq!(snap.commands.len(), 2);
    assert_ne!(snap.streams[0].runner_id, snap.streams[1].runner_id);
    assert!(!snap
        .streams
        .iter()
        .any(|s| s.ticket_ids.contains(&tickets[2].id)));
    assert_eq!(
        s.scheduler_policy(p.id).unwrap().unwrap().revision,
        Revision(1)
    );
    for c in snap.commands {
        s.acknowledge(
            c.runner_id,
            c.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
        s.complete(
            c.runner_id,
            c.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Workspace {
                    workspace: Workspace {
                        path: format!("/work/{}", c.stream_id),
                        branch: c.workspace_spec.unwrap().branch,
                        base_commit: "a".repeat(40),
                    },
                },
            },
        )
        .unwrap();
    }
    drop(s);
    {
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        let revision: u64 = db
            .query_row(
                "SELECT revision FROM scheduler_policies WHERE project_id=$1",
                [p.id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            revision, 1,
            "Reopening must preserve the relational configuration"
        );
    }
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    assert_eq!(
        s.snapshot()
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.kind == CommandKind::RunAgent)
            .count(),
        2
    );
    let snap = s.snapshot().unwrap();
    let finished = snap
        .streams
        .iter()
        .find(|w| w.ticket_ids.contains(&tickets[0].id))
        .unwrap();
    let agent = snap
        .commands
        .iter()
        .find(|c| c.stream_id == finished.id && c.kind == CommandKind::RunAgent)
        .unwrap();
    s.acknowledge(
        agent.runner_id,
        agent.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: agent.ownership_epoch,
        },
    )
    .unwrap();
    s.complete(
        agent.runner_id,
        agent.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: agent.ownership_epoch,
            result: CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: agent.session_id(),
                    message_id: agent_message_id(agent.id),
                    phase: AgentPhase::Succeeded,
                    summary: "Task complete".into(),
                },
            },
        },
    )
    .unwrap();
    s.scheduler_tick().unwrap();
    let review_pending = s.snapshot().unwrap();
    assert_eq!(
        review_pending
            .tickets
            .iter()
            .find(|t| t.id == tickets[0].id)
            .unwrap()
            .status,
        TicketState::ValidationQueued
    );
    assert!(review_pending
        .tickets
        .iter()
        .find(|t| t.id == tickets[2].id)
        .unwrap()
        .execution_command
        .is_none());
    let workspace = review_pending
        .commands
        .iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace && c.state == CommandState::Pending)
        .unwrap();
    let finish = |c: &RunnerCommand, result| {
        s.acknowledge(
            c.runner_id,
            c.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: c.ownership_epoch,
            },
        )
        .unwrap();
        s.complete(
            c.runner_id,
            c.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: c.ownership_epoch,
                result,
            },
        )
        .unwrap();
    };
    finish(
        workspace,
        CommandOutput::Workspace {
            workspace: Workspace {
                path: "/work/reviewer".into(),
                branch: workspace.workspace_spec.as_ref().unwrap().branch.clone(),
                base_commit: "a".repeat(40),
            },
        },
    );
    s.scheduler_tick().unwrap();
    let reviewer = s
        .snapshot()
        .unwrap()
        .commands
        .into_iter()
        .find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer"))
        .unwrap();
    finish(
        &reviewer,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: reviewer.session_id(),
                message_id: agent_message_id(reviewer.id),
                phase: AgentPhase::Succeeded,
                summary: r#"{"action":"approve"}"#.into(),
            },
        },
    );
    s.scheduler_tick().unwrap();
    assert!(
        s.task_payload(tickets[2].id)
            .unwrap()
            .execution_command
            .is_none(),
        "Reviewer approval is not a target-main receipt for the dependency"
    );
    let independent = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: p.id,
            title: "Next independent intent".into(),
            description: "Continue scheduling".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    s.scheduler_tick().unwrap();
    assert_eq!(
        s.snapshot()
            .unwrap()
            .streams
            .iter()
            .filter(|w| !w.ticket_ids.is_empty())
            .count(),
        3
    );
    assert_eq!(
        s.snapshot()
            .unwrap()
            .tickets
            .iter()
            .find(|t| t.id == independent.id)
            .unwrap()
            .status,
        TicketState::ImplementationPreparing
    );
    assert_eq!(
        s.scheduler_policy(p.id).unwrap().unwrap().revision,
        Revision(1)
    );
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    let absent: bool = db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM information_schema.columns WHERE table_schema=current_schema()
            AND table_name='scheduler_policies' AND column_name IN ('data','remaining_starts'))", [],
        |row| row.get(0),
    ).unwrap();
    assert!(absent);
}
