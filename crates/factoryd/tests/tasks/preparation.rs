#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn skills_reach_the_implementer_and_are_pinned_before_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Skills".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&store);
    let package = store
        .import_factory_skill(factory_protocol::skills::ImportFactorySkill {
            request_id: RequestId::new(),
            id: "checklist".into(),
            name: "Checklist".into(),
            description: "Review checklist".into(),
            current_version: 0,
            files: [("SKILL.md".into(), "Review carefully".into())].into(),
        })
        .unwrap();
    let change = |revision, id: &str| {
        store
            .set_project_skills(
                project.id,
                SetProjectSkills {
                    request_id: RequestId::new(),
                    expected_revision: Revision(revision),
                    repo_skills: vec![id.into()],
                    factory_skills: if revision == 0 {
                        vec![package.reference.clone()]
                    } else {
                        vec![]
                    },
                },
            )
            .unwrap()
    };
    change(0, "review");
    let task = |requested_session| SaveTask {
        request_id: RequestId::new(),
        id: None,
        expected_revision: Revision(0),
        project_id: project.id,
        prompt: "Work".into(),
        images: vec![],
        requested_session,
    };
    let ticket = store.submit_task(task_submission(task(None))).unwrap();
    change(1, "docs");
    let runner = RunnerId::new();
    store.autostart_runner(runner).unwrap();
    route_new(&store, ticket.id);
    prepare(&store, &store.pending(runner).unwrap()[0]);
    store.scheduler_tick().unwrap();
    let implementer = store.pending(runner).unwrap().pop().unwrap();
    assert!(!implementer.agent_spec.as_ref().unwrap().read_only);
    assert_eq!(
        implementer
            .agent_spec
            .as_ref()
            .unwrap()
            .repo_skills
            .as_deref(),
        Some(&["review".into()][..])
    );
    assert_eq!(
        implementer.agent_spec.as_ref().unwrap().factory_skills,
        [package.reference.clone()]
    );
    assert!(store
        .require_repo_skill_support(runner, implementer.id, implementer.ownership_epoch, false)
        .is_err());
    store
        .require_repo_skill_support(runner, implementer.id, implementer.ownership_epoch, true)
        .unwrap();
    assert!(store
        .snapshot()
        .unwrap()
        .tickets
        .iter()
        .any(|t| { t.id == ticket.id && t.execution_command == Some(implementer.id) }));
    let fresh = store
        .submit_task(task_submission(task(Some(implementer.id))))
        .unwrap();
    assert!(
        fresh.requested_session.is_none(),
        "A new intent must not reuse a session with older skills"
    );
    assert!(store
        .factory_skill_for_command(runner, implementer.id, package.reference.clone())
        .is_err());
    store
        .acknowledge(
            runner,
            implementer.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: implementer.ownership_epoch,
            },
        )
        .unwrap();
    assert!(store
        .factory_skill_for_command(RunnerId::new(), implementer.id, package.reference.clone())
        .is_err());
    let bundle = store
        .factory_skill_for_command(runner, implementer.id, package.reference)
        .unwrap();
    assert_eq!(bundle.files["SKILL.md"], "Review carefully");
}

#[test]
pub(super) fn orchestrator_retries_failed_preparation_after_cooldown_and_restart() {
    check_preparation_retry("OpenCode unavailable", false);
}

#[test]
pub(super) fn inaccessible_project_path_waits_on_its_assigned_runner_and_recovers() {
    check_preparation_retry(
        "Cannot create project parent folder on the runner: Permission denied (os error 13); path: /opt/repos",
        true,
    );
}

pub(super) fn check_preparation_retry(error: &str, access_denied: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Recover".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let ticket = s
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: p.id,
            prompt: "Do work".into(),
            images: vec![],
            requested_session: None,
        }))
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    assert_waiting_for_title(&s, ticket.id);
    let first = s.pending(runner).unwrap().pop().unwrap();
    assert_eq!(first.kind, CommandKind::PrepareWorkspace);
    complete(
        &s,
        &first,
        CommandOutput::WorkspaceError {
            workspace_error: error.into(),
        },
    );
    s.scheduler_tick().unwrap();
    assert!(s
        .pending(runner)
        .unwrap()
        .iter()
        .all(|c| c.stream_id != first.stream_id));
    assert!(
        s.snapshot().unwrap().intent_problems.is_empty(),
        "Title preparation must not create an execution blocker"
    );
    let history = s.task_history(ticket.id, None).unwrap();
    if access_denied {
        assert_waiting_for_title(&s, ticket.id);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        db.execute(
            "UPDATE events SET created_unix_ms=$1 WHERE aggregate_id=$2 AND kind='command.updated'",
            factoryd::database::params![now - 5_000, first.id.to_string()],
        )
        .unwrap();
        drop(db);
        s.scheduler_tick().unwrap();
        assert!(
            s.pending(runner)
                .unwrap()
                .iter()
                .all(|c| c.stream_id != first.stream_id),
            "Do not retry before the short cooldown"
        );
    } else {
        assert!(matches!(s.command_payload(first.id).unwrap().result,
            Some(CommandOutput::WorkspaceError {workspace_error}) if workspace_error==error));
    }
    assert!(history
        .entries
        .iter()
        .any(|entry| entry.message == "Aufgabe eingereiht"));
    assert!(history
        .entries
        .windows(2)
        .all(|pair| pair[0].sequence > pair[1].sequence));
    drop(s);

    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute(
        "UPDATE events SET created_unix_ms=0 WHERE aggregate_id=$1 AND kind='command.updated'",
        [first.id.to_string()],
    )
    .unwrap();
    drop(db);
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let pending = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .filter(|c| c.stream_id == first.stream_id)
        .collect::<Vec<_>>();
    assert_eq!(pending.len(), 1);
    let retry = &pending[0];
    assert_eq!(retry.kind, CommandKind::PrepareWorkspace);
    assert_eq!(retry.stream_id, first.stream_id);
    assert_ne!(retry.id, first.id);
    prepare(&s, retry);
    s.scheduler_tick().unwrap();
    let decision = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.stream_id == first.stream_id)
        .unwrap();
    decide(&s, &decision, r#"{"intent_title":"Recovered"}"#);
    s.scheduler_tick().unwrap();
    assert!(s
        .snapshot()
        .unwrap()
        .streams
        .iter()
        .any(|w| w.ticket_ids == [ticket.id]));
    let history = s.task_history(ticket.id, None).unwrap();
    assert_eq!(
        s.task_payload(ticket.id).unwrap().status,
        TicketState::ImplementationPreparing
    );
    assert_eq!(
        s.task_payload(ticket.id).unwrap().intent_title.as_deref(),
        Some("Recovered")
    );
    assert!(
        history
            .entries
            .iter()
            .all(|entry| entry.command_id != Some(decision.id)),
        "Independent title jobs do not become intent execution history"
    );
}

#[test]
pub(super) fn automatic_setup_preserves_user_model_and_missing_model_blocks_agents() {
    for configured in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let p = s
            .create_project(CreateProject {
                logo: None,
                key: None,
                request_id: RequestId::new(),
                name: "Pinned".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        if configured {
            configure_models(&s);
        }
        let before = s.snapshot().unwrap().projects[0].profile.clone();
        s.create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: p.id,
            title: "Work".into(),
            description: "Work".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
        let runner = RunnerId::new();
        s.autostart_runner(runner).unwrap();
        assert_eq!(s.snapshot().unwrap().projects[0].profile, before);
        s.scheduler_tick().unwrap();
        for command in s.pending(runner).unwrap() {
            prepare(&s, &command);
        }
        s.scheduler_tick().unwrap();
        let snapshot = s.snapshot().unwrap();
        let agents: Vec<_> = snapshot
            .commands
            .iter()
            .filter(|c| c.kind == CommandKind::RunAgent)
            .collect();
        if configured {
            assert_eq!(agents.len(), 1);
            assert_eq!(agents[0].agent_spec.as_ref().unwrap().profile, before);
        } else {
            assert!(agents.is_empty());
        }
        drop(s);
        assert_eq!(
            Store::open_test(&path)
                .unwrap()
                .snapshot()
                .unwrap()
                .projects[0]
                .profile,
            before
        );
    }
}
