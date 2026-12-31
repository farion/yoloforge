#[test]
fn stale_proposal_approval_requeues_original_commit_after_an_unrelated_entry_advances_head() {
    use wire::IntegrationStatus::*;
    let (history, root, submitted, later) = history();
    let proposed = merge_tips(history.path(), &submitted, std::slice::from_ref(&later))
        .unwrap()
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_test(&directory.path().join("queue.db")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Queue".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap()
        .id;
    let repo = store.sync_repo(project, &root).unwrap();
    let runner = RunnerId::new();
    checked(
        &repo,
        &[
            "-c",
            "protocol.file.allow=always",
            "fetch",
            history.path().to_str().unwrap(),
            &root,
        ],
    )
    .unwrap();
    keep(&repo, &root).unwrap();
    save_fixture(
        &store,
        project,
        &wire::State {
            head: Some(root.clone()),
            revision: 1,
            ..Default::default()
        },
    );
    let submit = |oid: &str| {
        keep(history.path(), oid).unwrap();
        checked(
            &repo,
            &[
                "fetch",
                factory_platform::git_path(history.path()).unwrap().as_ref(),
                oid,
            ],
        )
        .unwrap();
        store
            .submit_personal(
                project,
                wire::PersonalSubmission {
                    oid: oid.into(),
                    runner: Some(runner),
                    desktop: None,
                },
            )
            .unwrap()
    };
    let original = submit(&submitted);
    checked(
        &repo,
        &[
            "-c",
            "protocol.file.allow=always",
            "fetch",
            history.path().to_str().unwrap(),
            &proposed,
        ],
    )
    .unwrap();
    keep(&repo, &proposed).unwrap();
    // Fixture for a retained Merger proposal, not an operator approval.
    store.0.get().unwrap().execute("UPDATE project_integrations SET status='proposed',base_oid=$1,resolution_oid=$2 WHERE sequence=$3",
        params![root,proposed,original.sequence]).unwrap();
    let newer = submit(&later);
    assert!(newer.sequence > original.sequence);
    // Simulate another already completed integration. The background tick
    // now finalizes retained proposals automatically, so advancing the
    // fixture explicitly is necessary to exercise a stale legacy approval.
    {
        let mut connection = store.0.get().unwrap();
        let tx = connection.transaction().unwrap();
        tx.execute(
            "UPDATE project_sync SET head=$1,revision=revision+1 WHERE project_id=$2",
            params![later, project.to_string()],
        )
        .unwrap();
        tx.execute("UPDATE project_integrations SET status='integrated',base_oid=$1,result_oid=$2 WHERE sequence=$3",
            params![root,later,newer.sequence]).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(
        state(&store.0.get().unwrap(), project)
            .unwrap()
            .unwrap()
            .head
            .as_deref(),
        Some(later.as_str())
    );
    let stale = store
        .approve_resolution(
            project,
            original.sequence,
            wire::ApproveResolution {
                base: root,
                resolution: proposed.clone(),
            },
        )
        .unwrap();
    assert_eq!(stale.status, Queued);
    assert_eq!(stale.oid, submitted);
    assert!(stale.resolution.is_none());
    assert_eq!(
        state(&store.0.get().unwrap(), project)
            .unwrap()
            .unwrap()
            .head
            .as_deref(),
        Some(later.as_str())
    );
    store.integration_tick().unwrap();
    assert_eq!(
        state(&store.0.get().unwrap(), project)
            .unwrap()
            .unwrap()
            .head
            .as_deref(),
        Some(later.as_str()),
        "The merged candidate cannot advance the base before validation"
    );
    validate_fixture_candidate(&store, project, runner);
    let page = store
        .integrations(project, wire::IntegrationQuery::default())
        .unwrap();
    let entry = page
        .entries
        .iter()
        .find(|row| row.sequence == original.sequence)
        .unwrap();
    assert_eq!(entry.status, Integrated);
    assert_eq!(entry.base.as_deref(), Some(later.as_str()));
    assert_ne!(entry.result.as_deref(), Some(proposed.as_str()));
}

#[test]
fn bundle_offer_and_readiness_are_scoped_to_exact_confirmed_commit() {
    use futures_util::FutureExt;
    let (gitdir, root, left, _) = history();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("state.db")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Sync".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let a = RunnerId::new();
    let b = RunnerId::new();
    for runner in [a, b] {
        store
            .observe_automatic_runner_location(runner, true, false, false, false)
            .unwrap();
    }
    store.sync_projects(a).unwrap();
    let offer = |oid: &str| {
        keep(gitdir.path(), oid).unwrap();
        let repo = store.sync_repo(project.id, oid).unwrap();
        checked(
            &repo,
            &[
                "fetch",
                factory_platform::git_path(gitdir.path()).unwrap().as_ref(),
                oid,
            ],
        )
        .unwrap();
        store.sync_offer(
            a,
            project.id,
            wire::Input {
                registration: RegistrationId::new(),
                source: "cache".into(),
                oid: oid.into(),
                error: None,
            },
        )
    };
    assert!(offer(&root).unwrap().head.is_none());
    let wake = store.scheduler_wakeup();
    assert!(wake.notified().now_or_never().is_some());
    assert!(offer(&root).unwrap().head.is_none());
    assert!(wake.notified().now_or_never().is_none());
    {
        let mut db = store.0.get().unwrap();
        let mut s = state(&db, project.id).unwrap().unwrap();
        s.bootstrap_ms = 1;
        let tx = db.transaction().unwrap();
        save(&tx, project.id, &s).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(
        store.sync_projects(b).unwrap()[0].state.head.as_deref(),
        Some(root.as_str())
    );
    assert!(store
        .git_transport_repository(project.id, "sha1")
        .unwrap()
        .is_dir());
    store.sync_ack(b, project.id, &root).unwrap();
    assert!(wake.notified().now_or_never().is_some());
    store.sync_ack(b, project.id, &root).unwrap();
    assert!(wake.notified().now_or_never().is_none());
    store
        .0
        .get()
        .unwrap()
        .execute(
            "UPDATE project_sync_ready SET seen_ms=0 WHERE project_id=$1",
            [project.id.to_string()],
        )
        .unwrap();
    store.sync_ack(b, project.id, &root).unwrap();
    assert!(wake.notified().now_or_never().is_some());
    assert_eq!(
        ready(&store.0.get().unwrap(), project.id, None, &root).unwrap(),
        vec![b]
    );
    assert!(
        offer(&left).is_err(),
        "Runner offers must not advance a confirmed Factory base"
    );
    let submission = store
        .submit_personal(
            project.id,
            wire::PersonalSubmission {
                oid: left.clone(),
                runner: Some(a),
                desktop: None,
            },
        )
        .unwrap();
    assert_eq!(submission.status, wire::IntegrationStatus::Queued);
    assert_eq!(
        state(&store.0.get().unwrap(), project.id)
            .unwrap()
            .unwrap()
            .head
            .as_deref(),
        Some(root.as_str())
    );
    store.integration_tick().unwrap();
    assert_eq!(
        state(&store.0.get().unwrap(), project.id)
            .unwrap()
            .unwrap()
            .head
            .as_deref(),
        Some(root.as_str()),
        "An unvalidated candidate is not the Factory base"
    );
    validate_fixture_candidate(&store, project.id, a);
    assert_eq!(
        state(&store.0.get().unwrap(), project.id)
            .unwrap()
            .unwrap()
            .head
            .as_deref(),
        Some(left.as_str())
    );
    assert!(store.sync_ack(b, project.id, &root).is_err());
    assert!(ready(&store.0.get().unwrap(), project.id, None, &left)
        .unwrap()
        .is_empty());
    store.sync_ack(a, project.id, &left).unwrap();
    assert_eq!(
        ready(&store.0.get().unwrap(), project.id, None, &left).unwrap(),
        vec![a]
    );
    store.sync_ack(b, project.id, &left).unwrap();
    assert_eq!(
        ready(&store.0.get().unwrap(), project.id, None, &left)
            .unwrap()
            .len(),
        2
    );
    store
        .sync_report(
            b,
            project.id,
            &left,
            Some("Local edits: commit or save them; sync retries automatically"),
        )
        .unwrap();
    let blocked = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
    assert!(blocked.blocked.contains_key(&b.to_string()));
    assert_eq!(
        ready(&store.0.get().unwrap(), project.id, None, &left).unwrap(),
        vec![a]
    );
    store.sync_report(b, project.id, &root, None).unwrap_err();
    assert_eq!(
        state(&store.0.get().unwrap(), project.id).unwrap().unwrap(),
        blocked
    );
    store
        .sync_report(
            b,
            project.id,
            &left,
            Some("Local edits: commit or save them; sync retries automatically"),
        )
        .unwrap();
    assert_eq!(
        state(&store.0.get().unwrap(), project.id).unwrap().unwrap(),
        blocked,
        "Repeated failures must not flood project events"
    );
    store.sync_ack(b, project.id, &left).unwrap();
    assert!(state(&store.0.get().unwrap(), project.id)
        .unwrap()
        .unwrap()
        .blocked
        .is_empty());
    assert_eq!(
        ready(&store.0.get().unwrap(), project.id, None, &left)
            .unwrap()
            .len(),
        2
    );
    let mut conflict = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
    conflict.conflict = vec![root, left.clone()];
    save_fixture(&store, project.id, &conflict);
    assert!(
        ready(&store.0.get().unwrap(), project.id, None, &left)
            .unwrap()
            .is_empty(),
        "Previously acknowledged runners must not start fresh work on a conflicted main"
    );
    assert!(store.sync_ack(a, project.id, &left).is_err());
}

#[test]
fn explicit_repairs_keep_factory_head_survive_restart_and_require_the_exact_receipt() {
    let (history, root, left, right) = history();
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("repair.db");
    let store = Store::open_test(&database).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Repair all".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let runners = [RunnerId::new(), RunnerId::new()];
    for runner in runners {
        store
            .observe_automatic_runner_location(runner, true, false, false, false)
            .unwrap();
    }
    let repo = store.sync_repo(project.id, &root).unwrap();
    for oid in [&root, &left, &right] {
        checked(
            &repo,
            &[
                "-c",
                "protocol.file.allow=always",
                "fetch",
                history.path().to_str().unwrap(),
                oid,
            ],
        )
        .unwrap();
        keep(&repo, oid).unwrap();
    }
    let initial = wire::State {
        head: Some(root.clone()),
        conflict: vec![root.clone(), left.clone(), right.clone()],
        revision: 3,
        observed: [
            (format!("{}/cache", runners[0]), left.clone()),
            (format!("{}/cache", runners[1]), right.clone()),
        ]
        .into(),
        blocked: [(runners[0].to_string(), "Local conflict".into())].into(),
        ..Default::default()
    };
    save_fixture(&store, project.id, &initial);
    let request = RequestId::new();
    assert!(store
        .repair_sync(
            project.id,
            wire::Repair {
                request_id: RequestId::new(),
                revision: 3,
                runners: runners.to_vec(),
                selected: None,
            }
        )
        .is_err());
    let repair = || wire::Repair {
        request_id: request,
        revision: 3,
        runners: runners.to_vec(),
        selected: Some(root.clone()),
    };
    let queued = store.repair_sync(project.id, repair()).unwrap();
    assert_eq!(
        queued.head,
        Some(root.clone()),
        "The explicitly selected base is retained"
    );
    assert!(queued.conflict.is_empty());
    assert_eq!(queued.repairs.len(), 2);
    assert!(
        queued.blocked.is_empty(),
        "Old checkout failures are superseded by the pending repair"
    );
    assert_eq!(
        store.repair_sync(project.id, repair()).unwrap(),
        queued,
        "UI retries must be idempotent"
    );
    for tip in [&left, &right] {
        checked(&repo, &["cat-file", "-e", tip]).unwrap();
    }
    drop(store);
    let store = Store::open_test(&database).unwrap();
    for runner in runners {
        store
            .observe_automatic_runner_location(runner, true, false, false, false)
            .unwrap();
    }
    assert_eq!(
        state(&store.0.get().unwrap(), project.id).unwrap().unwrap(),
        queued
    );
    let receipt = |request_id, oid: &str| wire::RepairReceipt {
        request_id,
        oid: oid.into(),
    };
    assert!(store
        .complete_sync_repair(runners[0], project.id, receipt(RequestId::new(), &root))
        .is_err());
    assert!(store
        .complete_sync_repair(runners[0], project.id, receipt(request, &left))
        .is_err());
    store
        .sync_report(runners[0], project.id, &root, Some("Repair attempt failed"))
        .unwrap();
    let failed = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
    assert!(
        failed.blocked.contains_key(&runners[0].to_string()) && failed.repairs.len() == 2,
        "A new blocker stays visible while the durable repair can retry"
    );
    // Even a concurrent ordinary ACK must not bypass the pending repair.
    store.sync_ack(runners[0], project.id, &root).unwrap();
    assert!(ready(&store.0.get().unwrap(), project.id, None, &root)
        .unwrap()
        .is_empty());
    store
        .complete_sync_repair(runners[0], project.id, receipt(request, &root))
        .unwrap();
    assert_eq!(
        ready(&store.0.get().unwrap(), project.id, None, &root).unwrap(),
        vec![runners[0]]
    );
    assert_eq!(
        state(&store.0.get().unwrap(), project.id)
            .unwrap()
            .unwrap()
            .repairs
            .len(),
        1
    );
    store
        .complete_sync_repair(runners[1], project.id, receipt(request, &root))
        .unwrap();
    let finished = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
    assert!(finished.repairs.is_empty() && finished.blocked.is_empty());
    store.repair_sync(project.id, repair()).unwrap();
    assert_eq!(
        state(&store.0.get().unwrap(), project.id).unwrap().unwrap(),
        finished,
        "A lost UI confirmation must not recreate finished repair jobs"
    );
    store
        .sync_report(
            runners[0],
            project.id,
            &root,
            Some("A later checkout failure"),
        )
        .unwrap();
    store
        .complete_sync_repair(runners[0], project.id, receipt(request, &root))
        .unwrap();
    assert!(state(&store.0.get().unwrap(), project.id)
        .unwrap()
        .unwrap()
        .blocked
        .contains_key(&runners[0].to_string()));
    assert!(
        !ready(&store.0.get().unwrap(), project.id, None, &root)
            .unwrap()
            .contains(&runners[0]),
        "An old repair receipt cannot hide a new sync failure"
    );
}

#[test]
fn sync_changes_preserve_assigned_work_but_fence_conflicting_checkout_state() {
    for role in ["merger", "continuation", "manual", "fresh"] {
        for runner_changed in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::open_test(&dir.path().join("state.db")).unwrap();
            let runner = RunnerId::new();
            let project = store
                .create_project(CreateProject {
                    request_id: RequestId::new(),
                    name: "Sync recovery".into(),
                    key: None,
                    logo: None,
                    repository: "factory:managed".into(),
                    base_branch: "main".into(),
                })
                .unwrap();
            store
                .update_profile(
                    project.id,
                    UpdateProfile {
                        request_id: RequestId::new(),
                        expected_revision: project.revision,
                        profile: ExecutionProfile {
                            provider_id: "test".into(),
                            model_id: "test".into(),
                            ..Default::default()
                        },
                    },
                )
                .unwrap();
            let ticket = store
                .submit_task(task_submission(SaveTask {
                    request_id: RequestId::new(),
                    id: None,
                    expected_revision: Revision(0),
                    project_id: project.id,
                    requested_session: None,
                    prompt: "Keep my work".into(),
                    images: vec![],
                }))
                .unwrap();
            let owner = store
                .create_stream(CreateStream {
                    request_id: RequestId::new(),
                    project_id: project.id,
                    runner_id: runner,
                    goal: ticket.title.clone(),
                    ticket_ids: vec![ticket.id],
                })
                .unwrap();
            let prepare = store
                .enqueue(
                    owner.id,
                    EnqueueCommand {
                        request_id: RequestId::new(),
                        expected_revision: owner.revision,
                        kind: CommandKind::PrepareWorkspace,
                        prompt: None,
                    },
                )
                .unwrap();
            store
                .acknowledge(
                    runner,
                    prepare.id,
                    AckCommand {
                        request_id: RequestId::new(),
                        ownership_epoch: prepare.ownership_epoch,
                    },
                )
                .unwrap();
            store
                .complete(
                    runner,
                    prepare.id,
                    CommandResult {
                        request_id: RequestId::new(),
                        ownership_epoch: prepare.ownership_epoch,
                        result: CommandOutput::Workspace {
                            workspace: Workspace {
                                path: "/test/worktree".into(),
                                branch: owner.branch.clone(),
                                base_commit: "a".repeat(40),
                            },
                        },
                    },
                )
                .unwrap();
            let revision = store
                .snapshot()
                .unwrap()
                .streams
                .into_iter()
                .find(|s| s.id == owner.id)
                .unwrap()
                .revision;
            let mut command = store
                .enqueue(
                    owner.id,
                    EnqueueCommand {
                        request_id: RequestId::new(),
                        expected_revision: revision,
                        kind: CommandKind::RunAgent,
                        prompt: Some("Existing work".into()),
                    },
                )
                .unwrap();
            let spec = command.agent_spec.as_mut().unwrap();
            spec.role = if role == "merger" { MERGER_ROLE } else { "" }.into();
            spec.profile.provider_id = "test".into();
            spec.profile.model_id = "test".into();
            if role == "continuation" {
                spec.continuation = Some(SessionContinuation {
                    root_command_id: CommandId::new(),
                    previous_command_id: CommandId::new(),
                });
            }
            spec.manual_turn = role == "manual";
            command.workspace_spec.as_mut().unwrap().setup = Some(ProjectSetup {
                repository_source: format!("factory:sync:{}", "a".repeat(40)),
                runner_id: runner,
                repository_path: String::new(),
                service_registration: String::new(),
                harness: None,
            });
            {
                let mut db = store.0.get().unwrap();
                let tx = db.transaction().unwrap();
                if let Some(continuation) = command
                    .agent_spec
                    .as_ref()
                    .and_then(|a| a.continuation.as_ref())
                {
                    let mut predecessor = command.clone();
                    predecessor.state = CommandState::Succeeded;
                    predecessor.agent_spec.as_mut().unwrap().continuation = None;
                    predecessor.id = continuation.root_command_id;
                    super::super::command_storage::insert(&tx, &predecessor).unwrap();
                    predecessor.id = continuation.previous_command_id;
                    super::super::command_storage::insert(&tx, &predecessor).unwrap();
                }
                super::super::work::save_command(&tx, &command, "pending").unwrap();
                let mut ticket = ticket.clone();
                ticket.status = TicketState::InProgress;
                ticket.execution_command = Some(command.id);
                super::super::scheduler::save_ticket(&tx, &mut ticket).unwrap();
                tx.execute(
                    "INSERT INTO scheduler_runs(ticket_id,stream_id,prepare_id,agent_id,prompt)
                    VALUES($1,$2,$3,$3,$4)",
                    params![
                        ticket.id.to_string(),
                        owner.id.to_string(),
                        command.id.to_string(),
                        "Keep my work"
                    ],
                )
                .unwrap();
                save(
                    &tx,
                    project.id,
                    &wire::State {
                        head: Some(if runner_changed { "a" } else { "b" }.repeat(40)),
                        ..Default::default()
                    },
                )
                .unwrap();
                tx.commit().unwrap();
            }
            store
                .set_scheduler(
                    project.id,
                    SetScheduler {
                        request_id: RequestId::new(),
                        expected_revision: Revision(0),
                        enabled: true,
                        runner_ids: vec![runner],
                        max_parallel: 1,
                    },
                )
                .unwrap();
            if runner_changed {
                let other = RunnerId::new();
                store
                    .observe_automatic_runner_location(other, true, false, false, false)
                    .unwrap();
                store.sync_ack(other, project.id, &"a".repeat(40)).unwrap();
            }
            let ack = || AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: command.ownership_epoch,
            };
            if role == "fresh" && runner_changed {
                let mut sync = state(&store.0.get().unwrap(), project.id).unwrap().unwrap();
                sync.blocked.insert(
                    runner.to_string(),
                    "Commit local edits; sync retries".into(),
                );
                save_fixture(&store, project.id, &sync);
                assert!(
                    store.acknowledge(runner, command.id, ack()).is_err(),
                    "A pending first turn must not bypass a newly reported checkout failure"
                );
                sync.blocked.clear();
                sync.conflict = vec!["a".repeat(40), "b".repeat(40)];
                save_fixture(&store, project.id, &sync);
                assert!(
                    store.acknowledge(runner, command.id, ack()).is_err(),
                    "A pending first turn must not start after main histories conflict"
                );
                sync.conflict.clear();
                save_fixture(&store, project.id, &sync);
            }
            store.scheduler_tick().unwrap();
            let snapshot = store.snapshot().unwrap();
            let actual = snapshot
                .commands
                .iter()
                .find(|c| c.id == command.id)
                .unwrap();
            let ticket = snapshot.tickets.iter().find(|t| t.id == ticket.id).unwrap();
            assert_eq!(
                actual.state,
                CommandState::Pending,
                "{role}, runner changed: {runner_changed}"
            );
            assert_eq!(ticket.execution_command, Some(command.id));
            assert_eq!(ticket.status, TicketState::ImplementationStarting);
            assert!(
                store.acknowledge(runner, command.id, ack()).is_ok(),
                "An assigned worktree stays pinned when the project base advances: {role}"
            );
            assert_eq!(
                snapshot
                    .commands
                    .iter()
                    .filter(|c| c.stream_id == command.stream_id)
                    .count(),
                if role == "continuation" { 4 } else { 2 },
                "Do not silently replace assigned work"
            );
        }
    }
}
