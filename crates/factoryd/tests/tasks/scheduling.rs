#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn independent_title_replies_cannot_wait_discard_or_reassign_an_intent() {
    for answer in [
        r#"{"action":"wait","reason":"Need a related result"}"#,
        r#"{"action":"wait","reason":"Start source missing","question":"Start main or a session?"}"#,
        r#"{"action":"defer","reason":"Unsupported target operation"}"#,
        r#"{"action":"discard","reason":"Repeated text without an intent"}"#,
        r#"{"action":"session","session_id":"00000000-0000-0000-0000-000000000000","reason":"invalid candidate"}"#,
        "not JSON",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let p = s
            .create_project(CreateProject {
                logo: None,
                key: None,
                request_id: RequestId::new(),
                name: "Waiting".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        let runner = RunnerId::new();
        configure_models(&s);
        s.autostart_runner(runner).unwrap();
        let t = s
            .submit_task(task_submission(SaveTask {
                request_id: RequestId::new(),
                id: None,
                expected_revision: Revision(0),
                project_id: p.id,
                prompt: "Follow up".into(),
                images: vec![],
                requested_session: None,
            }))
            .unwrap();
        configure_models(&s);
        s.autostart_runner(runner).unwrap();
        let c = title_request(&s, runner);
        decide(&s, &c, answer);
        s.scheduler_tick().unwrap();
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        assert_waiting_for_title(&s, t.id);
        db.execute(
            "UPDATE task_title_runs SET after_ms=0 WHERE ticket_id=$1",
            [t.id.to_string()],
        )
        .unwrap();
        drop(s);
        let s = Store::open_test(&path).unwrap();
        s.scheduler_tick().unwrap();
        let retry = s
            .pending(runner)
            .unwrap()
            .into_iter()
            .find(|run| {
                run.agent_spec
                    .as_ref()
                    .is_some_and(|spec| spec.role == "orchestrator" && spec.read_only)
            })
            .unwrap();
        assert_ne!(retry.id, c.id);
        decide(&s, &retry, r#"{"intent_title":"Follow up"}"#);
        s.scheduler_tick().unwrap();
        let titled = s.task_payload(t.id).unwrap();
        assert_eq!(titled.intent_title.as_deref(), Some("Follow up"));
        assert_eq!(titled.status, TicketState::ImplementationPreparing);
        assert_eq!(titled.prompt, t.prompt);
        assert!(s.snapshot().unwrap().questions.is_empty());
    }
}

#[test]
pub(super) fn legacy_missing_folder_failure_gets_one_fenced_replacement_and_scheduler_continues() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Legacy".into(),
            repository: "/new/project".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    s.create_ticket(CreateTicket {
        request_id: RequestId::new(),
        project_id: p.id,
        title: "Build it".into(),
        description: "Legacy task".into(),
        acceptance_criteria: String::new(),
        priority: 1,
    })
    .unwrap();
    let runner = RunnerId::new();
    configure_models(&s);
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    let old = s.snapshot().unwrap().commands[0].clone();
    s.acknowledge(
        runner,
        old.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(runner,old.id,CommandResult{request_id:RequestId::new(),ownership_epoch:1,result:CommandOutput::WorkspaceError{workspace_error:"Repository import failed; check runner Git access. Retry preparation after fixing access; no files deleted".into()}}).unwrap();
    drop(s);
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    // The standalone import supplies the recovery marker for legacy commands.
    db.execute(
        "INSERT INTO local_project_recovery(command_id) VALUES($1)",
        [old.id.to_string()],
    )
    .unwrap();
    drop(db);
    let s = Store::open_test(&path).unwrap();
    s.recover_local_projects(RunnerId::new()).unwrap();
    assert_eq!(s.snapshot().unwrap().commands.len(), 1);
    let p = s.snapshot().unwrap().projects[0].clone();
    let p = s
        .pause_project(
            p.id,
            PauseProject {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                paused: true,
            },
        )
        .unwrap();
    s.recover_local_projects(runner).unwrap();
    assert_eq!(s.snapshot().unwrap().commands.len(), 1);
    s.pause_project(
        p.id,
        PauseProject {
            request_id: RequestId::new(),
            expected_revision: p.revision,
            paused: false,
        },
    )
    .unwrap();
    s.recover_local_projects(runner).unwrap();
    s.recover_local_projects(runner).unwrap();
    let commands = s.snapshot().unwrap().commands;
    assert_eq!(commands.len(), 2);
    let new = commands.iter().find(|c| c.id != old.id).unwrap();
    assert_eq!(new.workspace_spec, old.workspace_spec);
    s.acknowledge(
        runner,
        new.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(
        runner,
        new.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: 1,
            result: CommandOutput::Workspace {
                workspace: Workspace {
                    path: "/work/recovered".into(),
                    branch: new.workspace_spec.as_ref().unwrap().branch.clone(),
                    base_commit: "a".repeat(40),
                },
            },
        },
    )
    .unwrap();
    drop(s);
    let s = Store::open_test(&path).unwrap();
    s.recover_local_projects(runner).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let commands = s.snapshot().unwrap().commands;
    assert_eq!(commands.len(), 3);
    assert_eq!(
        commands
            .iter()
            .filter(|c| c.kind == CommandKind::RunAgent)
            .count(),
        1
    );
    let agent = commands
        .iter()
        .find(|c| c.kind == CommandKind::RunAgent)
        .unwrap();
    s.acknowledge(
        runner,
        agent.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(
        runner,
        agent.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: 1,
            result: CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: agent_session_id(agent.id),
                    message_id: agent_message_id(agent.id),
                    phase: AgentPhase::Succeeded,
                    summary: "Done".into(),
                },
            },
        },
    )
    .unwrap();
    let next = s
        .submit_task(task_submission(SaveTask {
            requested_session: None,
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: p.id,
            prompt: "Follow-up".into(),
            images: vec![],
        }))
        .unwrap();
    s.scheduler_tick().unwrap();
    route_new(&s, next.id);
    assert!(s
        .snapshot()
        .unwrap()
        .streams
        .iter()
        .any(|s| s.ticket_ids.contains(&next.id)));
}
