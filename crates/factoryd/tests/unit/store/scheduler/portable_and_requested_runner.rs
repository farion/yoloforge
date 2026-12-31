#[test]
fn managed_results_never_bypass_factory_integration_via_legacy_checkpoint_returns() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let source = RunnerId::new();
    let first = RunnerId::new();
    let second = RunnerId::new();
    let setup = store
        .setup_project(SetupProject {
            key: None,
            request_id: RequestId::new(),
            project_id: None,
            expected_revision: Revision(0),
            name: "Managed mirrors".into(),
            repository: String::new(),
            base_branch: "main".into(),
            profile: ExecutionProfile::default(),
            setup: ProjectSetup {
                repository_source: String::new(),
                runner_id: source,
                repository_path: String::new(),
                service_registration: String::new(),
                harness: None,
            },
        })
        .unwrap();
    let ack = |command: &RunnerCommand| AckCommand {
        request_id: RequestId::new(),
        ownership_epoch: command.ownership_epoch,
    };
    store
        .acknowledge(source, setup.command.id, ack(&setup.command))
        .unwrap();
    store
        .complete(
            source,
            setup.command.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: setup.command.ownership_epoch,
                result: CommandOutput::Workspace {
                    workspace: Workspace {
                        path: "/source/worktree".into(),
                        branch: setup
                            .command
                            .workspace_spec
                            .as_ref()
                            .unwrap()
                            .branch
                            .clone(),
                        base_commit: "a".repeat(40),
                    },
                },
            },
        )
        .unwrap();
    let project = store
        .update_project(
            setup.project.id,
            UpdateProject {
                cross_project_logs: None,
                logo: None,
                key: None,
                request_id: RequestId::new(),
                expected_revision: setup.project.revision,
                name: None,
                repository: None,
                base_branch: None,
            },
        )
        .unwrap();
    store
        .set_scheduler(
            project.id,
            SetScheduler {
                request_id: RequestId::new(),
                expected_revision: Revision(0),
                enabled: true,
                runner_ids: vec![source],
                max_parallel: 1,
            },
        )
        .unwrap();
    let project = store
        .snapshot()
        .unwrap()
        .projects
        .into_iter()
        .find(|candidate| candidate.id == project.id)
        .unwrap();
    let project = store
        .set_project_mirror(
            project.id,
            SetProjectMirror {
                request_id: RequestId::new(),
                expected_revision: project.revision,
                runner_id: first,
                path: "/first/mirror".into(),
            },
        )
        .unwrap();
    store
        .set_project_mirror(
            project.id,
            SetProjectMirror {
                request_id: RequestId::new(),
                expected_revision: project.revision,
                runner_id: second,
                path: "/second/mirror".into(),
            },
        )
        .unwrap();

    let result = |parent: char, commit: char, bytes: &[u8]| {
        let checkpoint = {
            let mut db = store.0.get().unwrap();
            let tx = db.transaction().unwrap();
            let owner = super::super::work::stream(&tx, setup.stream.id).unwrap();
            let checkpoint = Store::enqueue_portable_result(
                &tx,
                &owner,
                ProjectCheckpointOrigin {
                    runner_id: source,
                    repository: "factory:managed".into(),
                    repository_path: String::new(),
                    base_branch: "main".into(),
                },
            )
            .unwrap();
            tx.commit().unwrap();
            checkpoint
        };
        store
            .acknowledge(source, checkpoint.id, ack(&checkpoint))
            .unwrap();
        let receipt = store
            .upload_checkpoint_bundle(
                source,
                checkpoint.id,
                checkpoint.ownership_epoch,
                bytes.to_vec(),
            )
            .unwrap();
        store
            .complete(
                source,
                checkpoint.id,
                CommandResult {
                    request_id: RequestId::new(),
                    ownership_epoch: checkpoint.ownership_epoch,
                    result: CommandOutput::Checkpoint {
                        checkpoint: GitCheckpoint {
                            commit: commit.to_string().repeat(40),
                            parent: parent.to_string().repeat(40),
                            tree: "e".repeat(40),
                            bundle_path: "/source/result.bundle".into(),
                            manifest_path: "/source/result.json".into(),
                            bundle_sha256: receipt.sha256,
                            bundle_bytes: receipt.bytes,
                        },
                    },
                },
            )
            .unwrap();
        checkpoint
    };

    let older = result('a', 'b', b"older result");
    store
        .observe_automatic_runner(first, true, true, true)
        .unwrap();
    store.scheduler_tick().unwrap();
    assert!(store.pending(first).unwrap().is_empty());
    assert!(store.pending(second).unwrap().is_empty());

    let latest = result('b', 'c', b"latest result");
    store.scheduler_tick().unwrap();
    store
        .observe_automatic_runner(second, true, true, true)
        .unwrap();
    store.scheduler_tick().unwrap();
    // Managed projects use Factory integration and registered destination
    // receipts. A legacy mirror must never confirm main by a cache return.
    assert!(store.pending(first).unwrap().is_empty());
    assert!(store.pending(second).unwrap().is_empty());
    let snapshot = store.snapshot().unwrap();
    assert!(snapshot
        .commands
        .iter()
        .any(|command| command.id == older.id));
    assert!(snapshot
        .commands
        .iter()
        .any(|command| command.id == latest.id));
}

#[test]
fn requested_runner_survives_draft_and_waits_instead_of_using_project_default() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: "Runner selection".into(),
            repository: "https://example.invalid/repository.git".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let default = RunnerId::new();
    let chosen = RunnerId::new();
    store.identify_runner(chosen, "Chosen", None).unwrap();
    store.autostart_runner(default).unwrap();
    {
        let mut db = store.0.get().unwrap();
        let tx = db.transaction().unwrap();
        let mut project = super::super::relational::load_project(&tx, project.id).unwrap();
        bind_project_runner(&mut project, chosen);
        super::super::relational::save_project(&tx, &project).unwrap();
        tx.commit().unwrap();
    }
    let mut submit = SubmitTask {
        runner_selection: Some(IntentRunnerSelection {
            runner_id: Some(chosen),
        }),
        include_project_knowledge: Some(false),
        grill_me: None,
        edit_token: None,
        draft: true,
        files: vec![],
        task: SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            requested_session: None,
            prompt: "Pinned intent".into(),
            images: vec![],
        },
    };
    let draft = store.submit_task(submit.clone()).unwrap();
    assert_eq!(
        store.submit_task(submit.clone()).unwrap().requested_runner,
        Some(chosen)
    );
    submit.draft = false;
    submit.runner_selection = None; // Older clients must not erase a saved choice.
    submit.task.request_id = RequestId::new();
    submit.task.id = Some(draft.id);
    submit.task.expected_revision = draft.revision;
    let queued = store.submit_task(submit).unwrap();
    assert_eq!(queued.requested_runner, Some(chosen));
    store
        .set_scheduler(
            project.id,
            SetScheduler {
                request_id: RequestId::new(),
                expected_revision: Revision(0),
                enabled: true,
                runner_ids: vec![default],
                max_parallel: 3,
            },
        )
        .unwrap();
    store.scheduler_tick().unwrap();
    let waiting = store
        .snapshot()
        .unwrap()
        .tickets
        .into_iter()
        .find(|t| t.id == queued.id)
        .unwrap();
    assert_eq!(waiting.status, TicketState::WaitingRunner);
    assert!(waiting.execution_command.is_none());
    let preparations = store.pending(default).unwrap();
    let snapshot = store.snapshot().unwrap();
    assert!(preparations.iter().all(|c| snapshot
        .streams
        .iter()
        .any(|s| s.id == c.stream_id && s.ticket_ids.is_empty())));

    // The title protocol is independent of runner selection; feed a ready title.
    store
        .0
        .get()
        .unwrap()
        .execute(
            "UPDATE tickets SET intent_title='Pinned intent' WHERE id=$1",
            [queued.id.to_string()],
        )
        .unwrap();
    store
        .observe_automatic_runner(chosen, true, false, false)
        .unwrap();
    store.scheduler_tick().unwrap();
    assert!(store
        .pending(chosen)
        .unwrap()
        .iter()
        .any(|c| c.kind == CommandKind::PrepareWorkspace));
    assert_eq!(store.pending(default).unwrap(), preparations);
    assert_eq!(
        store
            .scheduler_policy(project.id)
            .unwrap()
            .unwrap()
            .runner_ids,
        vec![default]
    );
}

#[test]
fn auto_replaces_a_stale_local_runner_without_changing_manual_assignments() {
    for repository in [
        "/project",
        "C:/project",
        r"C:\project",
        r"\\host\share\project",
    ] {
        assert_automatic_runner_replacement(repository);
    }
}

fn assert_automatic_runner_replacement(repository: &str) {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: "Automatic runner".into(),
            repository: repository.into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let old = RunnerId::new();
    let remote = RunnerId::new();
    let local = RunnerId::new();
    store
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            requested_session: None,
            prompt: "Run on an available host".into(),
            images: vec![],
        }))
        .unwrap();
    store.autostart_runner(old).unwrap();
    // A legacy project could be pinned to its server even though the path
    // belongs to a desktop. Stop sending it there and recover when the
    // checkpoint-capable source runner comes online.
    store
        .observe_automatic_runner_location(old, true, false, true, true)
        .unwrap();
    let snapshot = store.snapshot().unwrap();
    assert_eq!(
        snapshot
            .projects
            .iter()
            .find(|p| p.id == project.id)
            .unwrap()
            .repository,
        repository
    );
    let assert_runner = |runner| {
        assert_eq!(
            store
                .scheduler_policy(project.id)
                .unwrap()
                .unwrap()
                .runner_ids,
            [runner]
        );
    };
    store
        .observe_automatic_runner(remote, true, false, false)
        .unwrap();
    store.scheduler_tick().unwrap();
    assert_runner(old);
    assert!(store.pending(old).unwrap().is_empty());
    store
        .observe_automatic_runner(local, true, true, true)
        .unwrap();
    store.scheduler_tick().unwrap();
    assert_runner(local);
    assert!(store
        .pending(local)
        .unwrap()
        .iter()
        .any(|c| c.kind == CommandKind::PrepareWorkspace));
    let p = store
        .snapshot()
        .unwrap()
        .projects
        .into_iter()
        .find(|p| p.id == project.id)
        .unwrap();
    assert_eq!(p.runner_mapping, Some(ProjectRunnerMapping::Automatic));
    store
        .update_project(
            p.id,
            UpdateProject {
                cross_project_logs: None,
                request_id: RequestId::new(),
                expected_revision: p.revision,
                name: None,
                key: None,
                logo: None,
                repository: None,
                base_branch: None,
            },
        )
        .unwrap();
    store.scheduler_tick().unwrap();
    assert_runner(old);
}
