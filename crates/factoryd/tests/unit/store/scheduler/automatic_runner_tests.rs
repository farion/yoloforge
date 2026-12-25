use super::*;

#[test]
fn server_runner_does_not_inherit_a_desktop_path_from_an_empty_binding() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let runner = RunnerId::new();
    let mut project = store.create_project(CreateProject {
        request_id: RequestId::new(), name: "Remote source".into(), key: None, logo: None,
        repository: "/opt/repos/worldofai".into(), base_branch: "main".into(),
        runner_mapping: Some(ProjectRunnerMapping::Runner(runner)),
    }).unwrap();
    bind_project_runner(&mut project, runner);
    store.observe_automatic_runner_location(runner, true, true, true, true).unwrap();
    let mut db = store.0.get().unwrap();
    let tx = db.transaction().unwrap();
    assert!(!has_runner_repository_source(&tx, &project, runner).unwrap());
    project.runner_bindings.get_mut(&runner).unwrap().repository_path = "/data/repos/worldofai".into();
    assert!(has_runner_repository_source(&tx, &project, runner).unwrap());
}

#[test]
fn assigned_work_moves_only_after_explicit_restart_and_safe_start_fencing() {
    for (accepted, started, contained, rebooted, server_first) in [
        (false, false, false, false, false), (true, false, false, false, false),
        (true, true, false, false, false), (true, true, true, false, false),
        (true, true, false, true, false), (false, false, false, false, true),
    ] {
        let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
        let source = RunnerId::new();
        let target = RunnerId::new();
        let project = store.create_project(CreateProject {
            request_id: RequestId::new(), name: "Failover".into(), key: None, logo: None,
            repository: "/desktop/private/checkout".into(), base_branch: "main".into(),
            runner_mapping: Some(ProjectRunnerMapping::Automatic),
        }).unwrap();
        store.update_profile(project.id, UpdateProfile {
            request_id: RequestId::new(), expected_revision: project.revision,
            profile: ExecutionProfile { provider_id: "test".into(), model_id: "test".into(), ..Default::default() },
        }).unwrap();
        let ticket = store.save_task(SaveTask {
            request_id: RequestId::new(), id: None, expected_revision: Revision(0),
            project_id: project.id, requested_session: None, prompt: "Continue work".into(), images: vec![],
        }).unwrap();
        store.0.get().unwrap().execute("UPDATE tickets SET intent_title='Continue work' WHERE id=$1",
            [ticket.id.to_string()]).unwrap();
        store.observe_automatic_runner(source, true, true, true).unwrap();
        store.observe_automatic_runner_location(target, true, false, true, server_first).unwrap();
        if server_first {
            store.autostart_runner_at(target, true).unwrap();
            assert!(store.scheduler_policy(project.id).unwrap().is_none(),
                "The server runner cannot claim the desktop checkout path");
        }
        store.autostart_runner(source).unwrap();
        store.scheduler_tick().unwrap();
        let [prepare]: [RunnerCommand; 1] = store.pending(source).unwrap().try_into().unwrap();
        assert_eq!(prepare.kind, CommandKind::PrepareWorkspace);
        assert!(prepare.workspace_spec.as_ref().unwrap().setup.is_some());
        assert_eq!(store.snapshot().unwrap().projects[0].runner_mapping, Some(ProjectRunnerMapping::Automatic));
        {
            let mut db = store.0.get().unwrap();
            let tx = db.transaction().unwrap();
            assert!(checkpoint_runner_ready(&tx, source, 0).unwrap());
        }
        let ack = |c: &RunnerCommand| AckCommand { request_id: RequestId::new(), ownership_epoch: c.ownership_epoch };
        let complete = |c: &RunnerCommand, result| {
            store.complete(c.runner_id, c.id, CommandResult {
                request_id: RequestId::new(), ownership_epoch: c.ownership_epoch, result,
            }).unwrap();
        };
        store.acknowledge(source, prepare.id, ack(&prepare)).unwrap();
        complete(&prepare, CommandOutput::Workspace { workspace: Workspace {
            path: "/source/worktree".into(), branch: prepare.workspace_spec.as_ref().unwrap().branch.clone(),
            base_commit: "a".repeat(40),
        }});
        store.scheduler_tick().unwrap();
        assert!(store.task_payload(ticket.id).unwrap().execution_command.is_some(),
            "The intent owns its workspace directly, without routing");
        let [checkpoint]: [RunnerCommand; 1] = store.pending(source).unwrap().try_into().unwrap();
        assert_eq!(checkpoint.kind, CommandKind::Checkpoint);
        assert!(store.checkpoint(checkpoint.id).unwrap().unwrap().committed_only);
        assert!(store.require_checkpoint_support(source, checkpoint.id, 1, true, false).is_err());
        store.acknowledge(source, checkpoint.id, ack(&checkpoint)).unwrap();
        let bundle = b"fixture bundle".to_vec();
        let receipt = store.upload_checkpoint_bundle(source, checkpoint.id, 1, bundle.clone()).unwrap();
        complete(&checkpoint, CommandOutput::Checkpoint { checkpoint: GitCheckpoint {
            commit: "b".repeat(40), parent: "a".repeat(40), tree: "c".repeat(40),
            bundle_path: "/source/file.bundle".into(), manifest_path: "/source/manifest.json".into(),
            bundle_sha256: receipt.sha256, bundle_bytes: receipt.bytes,
        }});
        store.scheduler_tick().unwrap();
        assert!(store.pending(target).unwrap().is_empty(),
            "Even a preferred server runner cannot silently take over assigned work");
        let [agent]: [RunnerCommand; 1] = store.pending(source).unwrap().try_into().unwrap();
        assert_eq!(agent.kind, CommandKind::RunAgent);
        if accepted {
            store.acknowledge(source, agent.id, ack(&agent)).unwrap();
        }
        let start = || ObserveAgent {
            ownership_epoch: 1, progress: AgentProgress {
                session_id: agent.session_id(), message_id: agent_message_id(agent.id),
                phase: AgentPhase::Starting, summary: AGENT_START_GRANT.into(),
            },
        };
        let boot = |machine: &str, boot: &str| NativeRunnerBoot { machine: machine.repeat(64), boot: boot.repeat(64) };
        if rebooted {
            store.observe_native_runner_boot(source, Some(boot("a", "1"))).unwrap();
        }
        if started {
            store.observe_agent(source, agent.id, start()).unwrap();
        }
        let binding = RuntimeBinding {
            command_id: agent.id, stream_id: agent.stream_id, runner_id: source,
            ownership_epoch: 1, daemon_id: "test-engine".into(),
            runtime: RuntimeRef {
                container_id: "a".repeat(64), started_at: "2026-11-21T00:00:00Z".into(),
            },
            endpoint: "http://127.0.0.1:4096".into(), workspace: "/source/implementation".into(),
        };
        if contained {
            store.report_runtime_binding(source, agent.id, binding.clone()).unwrap();
        }
        store.observe_automatic_runner(source, false, false, true).unwrap();
        store.scheduler_tick().unwrap_or_else(|error| panic!(
            "scheduler after source disconnect: accepted={accepted} started={started} contained={contained} rebooted={rebooted}: {error:?}"
        ));
        assert!(store.pending(target).unwrap().is_empty(),
            "Losing contact must not silently move an assigned intent");
        assert!(store.termination(agent.id).unwrap().is_none());
        store.0.get().unwrap().execute(
            "UPDATE automatic_runner_contacts SET seen_ms=0 WHERE runner_id=$1",
            [source.to_string()],
        ).unwrap();
        store.scheduler_tick().unwrap();
        let context = store.intent_context(ticket.id, None).unwrap();
        assert!(context.runner_offline);
        assert!(matches!(store.restart_offline_intent(ticket.id, factory_protocol::desktop_reads::RestartOffline {
            request_id: RequestId::new(), expected_revision: Revision(context.intent.revision.0 - 1),
        }), Err(StoreError::WorkConflict)));
        let restart=|| factory_protocol::desktop_reads::RestartOffline {request_id:RequestId::new(),expected_revision:store.task_payload(ticket.id).unwrap().revision};
        if accepted {
            assert!(store.restart_offline_intent(ticket.id,restart()).is_err(),
                "Accepted ownership fences restarts until the old execution is safely stopped");
            if !rebooted {continue;}
            store.observe_native_runner_boot(source, Some(boot("b", "2"))).unwrap();
            assert!(store.restart_offline_intent(ticket.id,restart()).is_err());
            store.observe_native_runner_boot(source, Some(boot("a", "1"))).unwrap();
            assert!(store.restart_offline_intent(ticket.id,restart()).is_err());
            store.observe_native_runner_boot(source, Some(boot("a", "2"))).unwrap();
        }
        store.restart_offline_intent(ticket.id,restart()).unwrap();
        let pending = store.pending(target).unwrap();
        let [replacement]: [RunnerCommand; 1] = pending.try_into().unwrap();
        assert_eq!(replacement.ownership_epoch, 2);
        assert_eq!(replacement.stream_id, agent.stream_id);
        let spec = replacement.workspace_spec.as_ref().unwrap();
        assert_eq!(spec.setup.as_ref().unwrap().repository_source, CHECKPOINT_REPOSITORY);
        assert_eq!(spec.checkpoint.as_ref().unwrap().command_id, checkpoint.id);
        assert!(store.acknowledge(source, agent.id, ack(&agent)).is_err());
        assert!(store.observe_agent(source, agent.id, start()).is_err());
        store.acknowledge(target, replacement.id, ack(&replacement)).unwrap();
        assert_eq!(store.download_checkpoint_bundle(target, replacement.id, 2).unwrap(), bundle);
        complete(&replacement, CommandOutput::Workspace { workspace: Workspace {
            path: "/target/worktree".into(), branch: spec.branch.clone(), base_commit: "b".repeat(40),
        }});
        assert_eq!(store.snapshot().unwrap().tickets.iter()
            .find(|t| t.id == ticket.id).unwrap().execution_command, Some(replacement.id));
        store.scheduler_tick().unwrap();
        let [remote_checkpoint]: [RunnerCommand; 1] = store.pending(target).unwrap().try_into().unwrap();
        assert_eq!(remote_checkpoint.kind, CommandKind::Checkpoint);
        store.acknowledge(target, remote_checkpoint.id, ack(&remote_checkpoint)).unwrap();
        // An unavailable backup must not prevent otherwise valid local execution.
        complete(&remote_checkpoint, CommandOutput::CheckpointError {
            checkpoint_error: "Test bundle unavailable".into(),
        });
        store.scheduler_tick().unwrap();
        let [remote_agent]: [RunnerCommand; 1] = store.pending(target).unwrap().try_into().unwrap();
        assert_eq!(remote_agent.kind, CommandKind::RunAgent);
        assert_eq!(remote_agent.ownership_epoch, 2);
        if !accepted {
            let queue = || store.save_task(SaveTask {
                request_id: RequestId::new(), id: None, expected_revision: Revision(0),
                project_id: project.id, requested_session: None,
                prompt: "A new intent while the laptop is offline".into(), images: vec![],
            }).unwrap();
            let offline_ticket = queue();
            store.scheduler_tick().unwrap();
            let [controller]: [RunnerCommand; 1] = store.pending(target).unwrap().into_iter()
                .filter(|c| c.kind == CommandKind::PrepareWorkspace)
                .collect::<Vec<_>>().try_into().unwrap();
            let controller_spec = controller.workspace_spec.as_ref().unwrap();
            assert_eq!(controller_spec.checkpoint.as_ref().unwrap().command_id, checkpoint.id);
            assert_eq!(controller_spec.setup.as_ref().unwrap().repository_source, CHECKPOINT_REPOSITORY);
            store.acknowledge(target, controller.id, ack(&controller)).unwrap();
            complete(&controller, CommandOutput::Workspace { workspace: Workspace {
                path: "/target/orchestrator".into(), branch: controller_spec.branch.clone(), base_commit: "b".repeat(40),
            }});
            store.scheduler_tick().unwrap();
            assert_eq!(store.0.get().unwrap().query_row(
                "SELECT stream_id FROM orchestrators WHERE project_id=$1",
                [project.id.to_string()],|r|r.get::<_,String>(0)).unwrap(),controller.stream_id.to_string(),
                "Background naming must retain the live imported controller, not recreate it on the offline source");
            // Title-only controllers read the imported source directly;
            // they do not create an Implementer's baseline checkpoint.
            let title = store.pending(target).unwrap().into_iter().find(|c|
                c.stream_id == controller.stream_id && c.agent_spec.as_ref()
                    .is_some_and(|spec| spec.role == "orchestrator")).unwrap();
            store.acknowledge(target, title.id, ack(&title)).unwrap();
            complete(&title, CommandOutput::Agent { agent: AgentProgress {
                session_id: title.session_id(), message_id: agent_message_id(title.id),
                phase: AgentPhase::Succeeded, summary: r#"{"intent_title":"Offline work"}"#.into(),
            }});
            store.scheduler_tick().unwrap();
            let snapshot = store.snapshot().unwrap();
            let work = snapshot.tickets.iter().find(|t| t.id == offline_ticket.id).unwrap().execution_command.unwrap();
            let work = snapshot.commands.iter().find(|c| c.id == work).unwrap();
            assert_eq!(work.runner_id, target);
            assert_eq!(work.workspace_spec.as_ref().unwrap().checkpoint.as_ref().unwrap().command_id, checkpoint.id);

            store.acknowledge(target, remote_agent.id, ack(&remote_agent)).unwrap();
            complete(&remote_agent, CommandOutput::Agent { agent: AgentProgress {
                session_id: remote_agent.session_id(), message_id: agent_message_id(remote_agent.id),
                phase: AgentPhase::Succeeded, summary: "Made newer changes".into(),
            }});
            let too_old = queue();
            store.scheduler_tick().unwrap();
            let snapshot = store.snapshot().unwrap();
            let blocked = snapshot.tickets.iter().find(|t| t.id == too_old.id).unwrap();
            assert!(blocked.execution_command.is_none());
            assert_eq!(blocked.status,TicketState::WaitingSource);
            assert!(blocked.routing_note.contains("Checkpoint"),"{}",blocked.routing_note);
            for prep in store.pending(target).unwrap().iter().filter(|c|c.kind==CommandKind::PrepareWorkspace) {
                store.acknowledge(target,prep.id,ack(prep)).unwrap();
                complete(prep,CommandOutput::Workspace {workspace:Workspace {
                    path:"/target/reviewer".into(),branch:prep.workspace_spec.as_ref().unwrap().branch.clone(),
                    base_commit:"b".repeat(40),
                }});
            }
            store.scheduler_tick().unwrap();
            let reviewer = store.pending(target).unwrap().into_iter()
                .find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer")).unwrap();
            assert!(!store.pending(target).unwrap().iter().any(|c|
                c.stream_id == remote_agent.stream_id && c.kind == CommandKind::Checkpoint));
            store.acknowledge(target, reviewer.id, ack(&reviewer)).unwrap();
            complete(&reviewer, CommandOutput::Agent { agent: AgentProgress {
                session_id: reviewer.session_id(), message_id: agent_message_id(reviewer.id),
                phase: AgentPhase::Succeeded, summary: r#"{"action":"approve"}"#.into(),
            }});
            store.scheduler_tick().unwrap();
            let export = store.pending(target).unwrap().into_iter()
                .find(|c| c.stream_id == remote_agent.stream_id && c.kind == CommandKind::Checkpoint)
                .expect("a successful imported result is exported without stopping the native runner");
            let export_spec = store.checkpoint(export.id).unwrap().unwrap();
            assert!(export_spec.committed_only);
            assert_eq!(export_spec.project_result.unwrap().runner_id, source);
            store.acknowledge(target, export.id, ack(&export)).unwrap();
            let receipt = store.upload_checkpoint_bundle(target, export.id, 2, b"result fixture".to_vec()).unwrap();
            complete(&export, CommandOutput::Checkpoint { checkpoint: GitCheckpoint {
                commit: "d".repeat(40), parent: "b".repeat(40), tree: "e".repeat(40),
                bundle_path: "/target/result.bundle".into(), manifest_path: "/target/result.json".into(),
                bundle_sha256: receipt.sha256, bundle_bytes: receipt.bytes,
            }});
            // The newer intent was waiting for a current checkpoint while
            // its independent title turn shared the review controller.
            // A verified export supplies the source, not the title reply.
            let title=store.pending(target).unwrap().into_iter().find(|c|
                c.agent_spec.as_ref().is_some_and(|spec|spec.role=="orchestrator"
                    && spec.prompt.contains("title-only request")))
                .expect("the newer intent still needs its title response");
            store.acknowledge(target,title.id,ack(&title)).unwrap();
            complete(&title,CommandOutput::Agent {agent:AgentProgress {
                session_id:title.session_id(),message_id:agent_message_id(title.id),
                phase:AgentPhase::Succeeded,summary:r#"{"intent_title":"Use the exported result"}"#.into(),
            }});
            store.scheduler_tick().unwrap();
            let fresh=store.task_payload(too_old.id).unwrap().execution_command
                .expect("the named intent starts once the new checkpoint is verified");
            assert!(store.pending(target).unwrap().iter().any(|c|
                c.id == fresh && c.kind == CommandKind::PrepareWorkspace && c.workspace_spec.as_ref()
                    .and_then(|spec| spec.checkpoint.as_ref())
                    .is_some_and(|seed| seed.command_id == export.id)));
            assert!(store.pending(source).unwrap().is_empty());
            store.observe_automatic_runner(source, true, true, true).unwrap();
            store.scheduler_tick().unwrap();
            let returned = store.pending(source).unwrap().into_iter().find(|command|
                command.workspace_spec.as_ref().and_then(|spec| spec.setup.as_ref())
                    .is_some_and(|setup| setup.repository_source == CHECKPOINT_RETURN)).unwrap();
            let spec = returned.workspace_spec.as_ref().unwrap();
            assert_eq!(spec.setup.as_ref().unwrap().repository_path, "/desktop/private/checkout");
            assert_eq!(spec.checkpoint.as_ref().unwrap().command_id, export.id);
            store.acknowledge(source, returned.id, ack(&returned)).unwrap();
            assert_eq!(store.download_checkpoint_bundle(source, returned.id, 1).unwrap(), b"result fixture");
            complete(&returned, CommandOutput::Workspace { workspace: Workspace {
                path: "/desktop/private/checkout".into(), branch: "main".into(), base_commit: "d".repeat(40),
            }});
            store.scheduler_tick().unwrap();
            assert!(!store.pending(source).unwrap().iter().any(|command|
                command.workspace_spec.as_ref().and_then(|spec| spec.setup.as_ref())
                    .is_some_and(|setup| setup.repository_source == CHECKPOINT_RETURN)));
            let mut db = store.0.get().unwrap();
            let tx = db.transaction().unwrap();
            let outdated = super::super::work::stream(&tx, work.stream_id).unwrap();
            assert!(!super::super::checkpoints::offline_seed_is_current(&tx, &outdated).unwrap());
            assert!(portable_source(&tx, project.id, 0).unwrap().is_none(),
                "After a successful return, the reachable checkout is authoritative again");
        }
    }
}

#[test]
fn managed_results_never_bypass_factory_integration_via_legacy_checkpoint_returns() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let source = RunnerId::new();
    let first = RunnerId::new();
    let second = RunnerId::new();
    let setup = store.setup_project(SetupProject {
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
    }).unwrap();
    let ack = |command: &RunnerCommand| AckCommand {
        request_id: RequestId::new(),
        ownership_epoch: command.ownership_epoch,
    };
    store.acknowledge(source, setup.command.id, ack(&setup.command)).unwrap();
    store.complete(source, setup.command.id, CommandResult {
        request_id: RequestId::new(),
        ownership_epoch: setup.command.ownership_epoch,
        result: CommandOutput::Workspace { workspace: Workspace {
            path: "/source/worktree".into(),
            branch: setup.command.workspace_spec.as_ref().unwrap().branch.clone(),
            base_commit: "a".repeat(40),
        }},
    }).unwrap();
    let project = store.update_project(setup.project.id, UpdateProject {
        logo: None,
        runner_mapping: Some(ProjectRunnerMapping::Automatic),
        key: None,
        request_id: RequestId::new(),
        expected_revision: setup.project.revision,
        name: None,
        repository: None,
        base_branch: None,
    }).unwrap();
    store.set_scheduler(project.id, SetScheduler {
        request_id: RequestId::new(),
        expected_revision: Revision(0),
        enabled: true,
        runner_ids: vec![source],
        max_parallel: 1,
    }).unwrap();
    let project = store.snapshot().unwrap().projects.into_iter()
        .find(|candidate| candidate.id == project.id).unwrap();
    let project = store.set_project_mirror(project.id, SetProjectMirror {
        request_id: RequestId::new(),
        expected_revision: project.revision,
        runner_id: first,
        path: "/first/mirror".into(),
    }).unwrap();
    store.set_project_mirror(project.id, SetProjectMirror {
        request_id: RequestId::new(),
        expected_revision: project.revision,
        runner_id: second,
        path: "/second/mirror".into(),
    }).unwrap();

    let result = |parent: char, commit: char, bytes: &[u8]| {
        let checkpoint = {
            let mut db = store.0.get().unwrap();
            let tx = db.transaction().unwrap();
            let owner = super::super::work::stream(&tx, setup.stream.id).unwrap();
            let checkpoint = Store::enqueue_portable_result(&tx, &owner, ProjectCheckpointOrigin {
                runner_id: source,
                repository: "factory:managed".into(),
                repository_path: String::new(),
                base_branch: "main".into(),
            }).unwrap();
            tx.commit().unwrap();
            checkpoint
        };
        store.acknowledge(source, checkpoint.id, ack(&checkpoint)).unwrap();
        let receipt = store.upload_checkpoint_bundle(
            source, checkpoint.id, checkpoint.ownership_epoch, bytes.to_vec(),
        ).unwrap();
        store.complete(source, checkpoint.id, CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: checkpoint.ownership_epoch,
            result: CommandOutput::Checkpoint { checkpoint: GitCheckpoint {
                commit: commit.to_string().repeat(40),
                parent: parent.to_string().repeat(40),
                tree: "e".repeat(40),
                bundle_path: "/source/result.bundle".into(),
                manifest_path: "/source/result.json".into(),
                bundle_sha256: receipt.sha256,
                bundle_bytes: receipt.bytes,
            }},
        }).unwrap();
        checkpoint
    };

    let older = result('a', 'b', b"older result");
    store.observe_automatic_runner(first, true, true, true).unwrap();
    store.scheduler_tick().unwrap();
    assert!(store.pending(first).unwrap().is_empty());
    assert!(store.pending(second).unwrap().is_empty());

    let latest = result('b', 'c', b"latest result");
    store.scheduler_tick().unwrap();
    store.observe_automatic_runner(second, true, true, true).unwrap();
    store.scheduler_tick().unwrap();
    // Managed projects use Factory integration and registered destination
    // receipts. A legacy mirror must never confirm main by a cache return.
    assert!(store.pending(first).unwrap().is_empty());
    assert!(store.pending(second).unwrap().is_empty());
    let snapshot=store.snapshot().unwrap();
    assert!(snapshot.commands.iter().any(|command|command.id==older.id));
    assert!(snapshot.commands.iter().any(|command|command.id==latest.id));
}

#[test]
fn requested_runner_survives_draft_and_waits_instead_of_using_project_default() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store.create_project(CreateProject {
        request_id: RequestId::new(), key: None, logo: None, name: "Runner selection".into(),
        repository: "https://example.invalid/repository.git".into(),
        base_branch: "main".into(), runner_mapping: None,
    }).unwrap();
    let default = RunnerId::new();
    let chosen = RunnerId::new();
    store.identify_runner(chosen, "Chosen", None).unwrap();
    store.autostart_runner(default).unwrap();
    {
        let mut db=store.0.get().unwrap();
        let tx=db.transaction().unwrap();
        let mut project=super::super::relational::load_project(&tx,project.id).unwrap();
        bind_project_runner(&mut project,chosen);
        super::super::relational::save_project(&tx,&project).unwrap();
        tx.commit().unwrap();
    }
    let mut submit = SubmitTask {
        runner_selection: Some(IntentRunnerSelection { runner_id: Some(chosen) }),
        include_project_knowledge: Some(false), grill_me: None, edit_token: None, draft: true, files: vec![],
        task: SaveTask { request_id: RequestId::new(), id: None, expected_revision: Revision(0),
            project_id: project.id, requested_session: None, prompt: "Pinned intent".into(), images: vec![] },
    };
    let draft = store.submit_task(submit.clone()).unwrap();
    assert_eq!(store.submit_task(submit.clone()).unwrap().requested_runner, Some(chosen));
    submit.draft = false;
    submit.runner_selection = None; // Older clients must not erase a saved choice.
    submit.task.request_id = RequestId::new();
    submit.task.id = Some(draft.id);
    submit.task.expected_revision = draft.revision;
    let queued = store.submit_task(submit).unwrap();
    assert_eq!(queued.requested_runner, Some(chosen));
    store.set_scheduler(project.id,SetScheduler {
        request_id:RequestId::new(),expected_revision:Revision(0),enabled:true,
        runner_ids:vec![default],max_parallel:3,
    }).unwrap();
    store.scheduler_tick().unwrap();
    let waiting = store.snapshot().unwrap().tickets.into_iter().find(|t| t.id == queued.id).unwrap();
    assert_eq!(waiting.status, TicketState::WaitingRunner);
    assert!(waiting.execution_command.is_none());
    let preparations = store.pending(default).unwrap();
    let snapshot = store.snapshot().unwrap();
    assert!(preparations.iter().all(|c| snapshot.streams.iter()
        .any(|s| s.id == c.stream_id && s.ticket_ids.is_empty())));

    // The title protocol is independent of runner selection; feed a ready title.
    store.0.get().unwrap().execute("UPDATE tickets SET intent_title='Pinned intent' WHERE id=$1",
        [queued.id.to_string()]).unwrap();
    store.observe_automatic_runner(chosen, true, false, false).unwrap();
    store.scheduler_tick().unwrap();
    assert!(store.pending(chosen).unwrap().iter().any(|c| c.kind == CommandKind::PrepareWorkspace));
    assert_eq!(store.pending(default).unwrap(), preparations);
    assert_eq!(store.scheduler_policy(project.id).unwrap().unwrap().runner_ids, vec![default]);
}

#[test]
fn auto_replaces_a_stale_local_runner_without_changing_manual_assignments() {
    for repository in ["/project", "C:/project", r"C:\project", r"\\host\share\project"] {
        assert_automatic_runner_replacement(repository);
    }
}

fn assert_automatic_runner_replacement(repository: &str) {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store.create_project(CreateProject {
        request_id: RequestId::new(), key: None, logo: None,
        name: "Automatic runner".into(),
        repository: repository.into(),
        base_branch: "main".into(), runner_mapping: None,
    }).unwrap();
    let old = RunnerId::new();
    let remote = RunnerId::new();
    let local = RunnerId::new();
    store.save_task(SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, requested_session: None,
        prompt: "Run on an available host".into(), images: vec![],
    }).unwrap();
    store.autostart_runner(old).unwrap();
    // A legacy project could be pinned to its server even though the path
    // belongs to a desktop. Stop sending it there and recover when the
    // checkpoint-capable source runner comes online.
    store.observe_automatic_runner_location(old, true, false, true, true).unwrap();
    let snapshot = store.snapshot().unwrap();
    assert_eq!(snapshot.projects.iter().find(|p| p.id == project.id).unwrap().repository, repository);
    let assert_runner = |runner| {
        assert_eq!(store.scheduler_policy(project.id).unwrap().unwrap().runner_ids, [runner]);
    };
    store.observe_automatic_runner(remote, true, false, false).unwrap();
    store.scheduler_tick().unwrap();
    assert_runner(old);
    assert!(store.pending(old).unwrap().is_empty());
    store.observe_automatic_runner(local, true, true, true).unwrap();
    store.scheduler_tick().unwrap();
    assert_runner(local);
    assert!(store.pending(local).unwrap().iter().any(|c| c.kind == CommandKind::PrepareWorkspace));
    let p = store.snapshot().unwrap().projects.into_iter().find(|p| p.id == project.id).unwrap();
    assert_eq!(p.runner_mapping, Some(ProjectRunnerMapping::Automatic));
    store.update_project(p.id, UpdateProject {
        request_id: RequestId::new(), expected_revision: p.revision,
        name: None, key: None, logo: None, repository: None, base_branch: None,
        runner_mapping: Some(ProjectRunnerMapping::Runner(old)),
    }).unwrap();
    store.scheduler_tick().unwrap();
    assert_runner(old);
}
