use super::*;

#[test]
fn stateless_release_lease_covers_progress_reporting_retries() {
    let report_deadline_ms = 30_000;
    let report_interval_ms = 500;
    assert!(LEASE_MS > report_deadline_ms + report_interval_ms);
    assert_eq!(LEASE_MS, 45_000);
    assert_eq!(ADMISSION_LEASE_MS, 30_000);
}

#[test]
fn stateless_release_report_receipts_only_match_the_same_update() {
    let report = RequestId::new();
    assert!(!same_report(None, report));
    assert!(!same_report(Some(&RequestId::new().to_string()), report));
    assert!(same_report(Some(&report.to_string()), report));
    let migration = include_str!("../../../../postgres/current/core.sql");
    assert!(migration.contains("last_report_id text COLLATE \"C\""));
}

#[test]
fn releases_allow_project_work_and_never_redispatch() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("factory.db")).unwrap();
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: "Releases".into(),
            repository: dir.path().join("repository").to_str().unwrap().into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let def = Definition {
        script: "a".repeat(40),
        manifest_blob: None,
        manifest: Manifest::default(),
    };
    let candidate = AvailableRunner {
        checks: factory_protocol::project_checks::Observation {
            commit: "b".repeat(40),
            validation: None,
        },
        id: runner,
        name: "test runner".into(),
        agent_ready: true,
        checkout: release_checkout(&project),
        configuration: Configuration::Ready(def.clone()),
    };
    let candidates = || vec![(registration, candidate.clone())];
    let start = || Start {
        request_id: RequestId::new(),
        script: def.script.clone(),
        manifest_blob: None,
        runner: None,
        attributes: Values::new(),
    };
    let stale = AvailableRunner {
        checkout: Checkout {
            branch: "old".into(),
            ..candidate.checkout.clone()
        },
        ..candidate.clone()
    };
    assert!(store
        .start_release(project.id, &start(), vec![(registration, stale)])
        .is_err());
    assert!(store.start_release(project.id, &start(), vec![]).is_err());
    let agent = store
        .release_agent(project.id, vec![candidate.clone()])
        .unwrap();
    assert!(agent.release_agent);
    assert_eq!(
        store.release_agent(project.id, vec![]).unwrap().id,
        agent.id
    );
    let request = start();
    let (run, dispatch) = store
        .start_release(project.id, &request, candidates())
        .unwrap();
    assert_eq!(dispatch.unwrap().1.run.id, run.id);
    assert_eq!(
        store.active_release_runners().unwrap(),
        [(runner, registration)].into()
    );
    assert!(store
        .start_release(project.id, &request, vec![])
        .unwrap()
        .1
        .is_none());
    assert!(matches!(
        store.start_release(project.id, &start(), candidates()),
        Err(StoreError::WorkConflict)
    ));
    let owner = store
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: project.id,
            goal: "Other work".into(),
            runner_id: runner,
            ticket_ids: vec![],
        })
        .unwrap();
    let enqueue = || {
        store.enqueue(
            owner.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: owner.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
        )
    };
    assert!(enqueue().is_ok());
    assert_eq!(
        store
            .update_release(runner, RegistrationId::new(), run.id, Update::default())
            .unwrap(),
        Directive::Stop
    );
    let update = |update| {
        store
            .update_release(runner, registration, run.id, update)
            .unwrap()
    };
    let first = Update {
        report_id: Some(RequestId::new()),
        log: "first\n".into(),
        checkout: Some(("b".repeat(40), true)),
        ..Default::default()
    };
    assert_eq!(update(first.clone()), Directive::Continue);
    assert_eq!(update(first.clone()), Directive::Continue);
    assert!(
        store
            .update_release(
                runner,
                registration,
                run.id,
                Update {
                    checkout: Some(("c".repeat(40), true)),
                    ..first.clone()
                }
            )
            .is_err(),
        "a receipt must not bypass the commit pin"
    );
    assert!(
        store
            .update_release(
                runner,
                registration,
                run.id,
                Update {
                    finish: Some(Status::Cancelled),
                    ..first.clone()
                }
            )
            .is_err(),
        "a receipt must not bypass cancellation admission"
    );
    assert_eq!(
        store.release_detail(project.id, run.id).unwrap().log,
        "first\n"
    );
    store.cancel_release(project.id, run.id).unwrap();
    assert_eq!(update(first), Directive::Cancel);
    assert_eq!(
        store.release_detail(project.id, run.id).unwrap().log,
        "first\n"
    );
    let stopping = store.release_detail(project.id, run.id).unwrap().release;
    assert_eq!(stopping.status, Status::Running);
    assert!(stopping.cancel_requested);
    assert!(store.release_overview(project.id, vec![]).unwrap().history[0].cancel_requested);
    assert_eq!(update(Update::default()), Directive::Cancel);
    assert_eq!(
        store.active_release_runners().unwrap(),
        [(runner, registration)].into()
    );
    update(Update {
        finish: Some(Status::Cancelled),
        ..Default::default()
    });
    let cancelled = store.release_detail(project.id, run.id).unwrap().release;
    assert_eq!(cancelled.status, Status::Cancelled);
    assert!(store.active_release_runners().unwrap().is_empty());
    assert!(!cancelled.cancel_requested);
    assert_eq!(cancelled.checkout_dirty, Some(true));
    let (retry, _) = store
        .start_release(project.id, &start(), candidates())
        .unwrap();
    assert_ne!(retry.id, run.id);
    store.cancel_release(project.id, retry.id).unwrap();
    store
        .update_release(
            runner,
            registration,
            retry.id,
            Update {
                finish: Some(Status::Succeeded),
                ..Default::default()
            },
        )
        .unwrap();
    let completed = store.release_detail(project.id, retry.id).unwrap().release;
    assert_eq!(completed.status, Status::Succeeded);
    assert!(!completed.cancel_requested);
    let (retry, _) = store
        .start_release(project.id, &start(), candidates())
        .unwrap();
    store
        .0
        .get()
        .unwrap()
        .execute(
            "UPDATE project_releases SET lease_until=0 WHERE id=$1",
            [retry.id.to_string()],
        )
        .unwrap();
    assert!(store.active_release_runners().unwrap().is_empty());
    let before_failure = store.snapshot().unwrap().cursor;
    // History keys can be consumed without publishing a feed event.
    let _: u64 = store
        .0
        .get()
        .unwrap()
        .query_row("SELECT nextval('factory_history_id')", [], |row| row.get(0))
        .unwrap();
    store.expire_releases().unwrap();
    assert_eq!(
        store
            .release_detail(project.id, retry.id)
            .unwrap()
            .release
            .status,
        Status::Failed
    );
    let snapshot = store.snapshot().unwrap();
    let failure = &snapshot.release_failures[0];
    let delivered = store
        .desktop_events(before_failure)
        .unwrap()
        .events
        .into_iter()
        .find(|event| {
            event.kind == "release.finished" && event.aggregate_id == retry.id.to_string()
        })
        .unwrap();
    assert_eq!(failure.project, project.id);
    assert_eq!(failure.sequence, delivered.sequence);
    assert!(failure.sequence <= snapshot.cursor);
    // The workspace command queued during the first release is still
    // pending; it does not reserve this release's publication destination.
    assert!(store
        .start_release(project.id, &start(), candidates())
        .is_ok());
}

#[test]
fn release_agent_reuses_its_session_and_rotates_only_after_missing_receipt() {
    release_agent_reopens_after(AGENT_SESSION_MISSING);
}

#[test]
fn release_agent_uses_corrected_checkout_and_reopens_a_moved_session() {
    release_agent_reopens_after(AGENT_LOCATION_CHANGED);
}

fn release_agent_reopens_after(reopen_reason: &str) {
    use factory_protocol::directs::{DirectSelection, PromptDirect};
    let dir = tempfile::tempdir().unwrap();
    let repository = dir.path().join("repo").to_str().unwrap().to_owned();
    let store = Store::open_test(Path::new(":memory:")).unwrap();
    let runner = RunnerId::new();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: "Configuration".into(),
            repository: repository.clone(),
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
                    provider_id: "provider".into(),
                    model_id: "model".into(),
                    ..Default::default()
                },
            },
        )
        .unwrap();
    let direct = store
        .release_agent(
            project.id,
            vec![AvailableRunner {
                checks: Default::default(),
                id: runner,
                name: "Runner".into(),
                agent_ready: true,
                checkout: release_checkout(&project),
                configuration: Configuration::Missing,
            }],
        )
        .unwrap();
    let prompt = |selection, text: &str| {
        store
            .prompt_direct(
                direct.id,
                PromptDirect {
                    request_id: RequestId::new(),
                    prompt: text.into(),
                    selection,
                    images: vec![],
                    files: vec![],
                },
            )
            .unwrap()
    };
    let ack = |c: &RunnerCommand| {
        store
            .acknowledge(
                runner,
                c.id,
                AckCommand {
                    request_id: RequestId::new(),
                    ownership_epoch: c.ownership_epoch,
                },
            )
            .unwrap()
    };
    let complete = |c: &RunnerCommand, result| {
        store
            .complete(
                runner,
                c.id,
                CommandResult {
                    request_id: RequestId::new(),
                    ownership_epoch: c.ownership_epoch,
                    result,
                },
            )
            .unwrap()
    };
    let agent_result = |c: &RunnerCommand, phase, summary: &str| CommandOutput::Agent {
        agent: AgentProgress {
            session_id: c.session_id(),
            message_id: agent_message_id(c.id),
            summary: summary.into(),
            phase,
        },
    };
    let next = || store.pending(runner).unwrap().pop().unwrap();
    prompt(
        Some(DirectSelection {
            reasoning: Default::default(),
            runner_id: runner,
            model: None,
            optional_mcps: None,
        }),
        "Configure releases",
    );
    let prep = next();
    assert_eq!(
        prep.workspace_spec.as_ref().unwrap().branch,
        AGENT_WORKSPACE
    );
    ack(&prep);
    complete(
        &prep,
        CommandOutput::Workspace {
            workspace: Workspace {
                path: repository,
                branch: AGENT_WORKSPACE.into(),
                base_commit: "a".repeat(40),
            },
        },
    );
    let first = next();
    let spec = first.agent_spec.as_ref().unwrap();
    assert_eq!(spec.role, AGENT_ROLE);
    assert!(!spec.read_only);
    assert_eq!(spec.prompt, "Configure releases");
    assert_eq!(spec.user_prompt, None);
    ack(&first);
    // A first turn rejected before workspace/session creation has no archive
    // either. The next explicit prompt must not remain pinned to that dead root.
    complete(
        &first,
        agent_result(&first, AgentPhase::Failed, WORKSPACE_IDENTITY_FAILURE),
    );
    prompt(None, "Configure releases");
    let retry_prepare = next();
    assert_eq!(retry_prepare.kind, CommandKind::PrepareWorkspace);
    ack(&retry_prepare);
    complete(
        &retry_prepare,
        CommandOutput::Workspace {
            workspace: Workspace {
                path: first
                    .workspace_spec
                    .as_ref()
                    .unwrap()
                    .setup
                    .as_ref()
                    .unwrap()
                    .repository_path
                    .clone(),
                branch: AGENT_WORKSPACE.into(),
                base_commit: "a".repeat(40),
            },
        },
    );
    let replacement = next();
    assert_ne!(replacement.session_id(), first.session_id());
    assert!(replacement
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .ends_with("\n\nUser request:\nConfigure releases"));
    let first = replacement;
    ack(&first);
    store
        .report_archive(
            runner,
            first.id,
            ReportArchive {
                ownership_epoch: first.ownership_epoch,
                batch: ArchiveBatch {
                    session_id: first.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
    complete(&first, agent_result(&first, AgentPhase::Succeeded, "Done"));
    let queued = prompt(None, "Refine the script");
    assert_eq!(queued.current_command_id, Some(first.id));
    // The real Runner captures the live checkout before the next turn.
    store.mutate(RequestId::new(), "fixture.published_engineer", &first.id, |tx| {
        tx.execute("INSERT INTO project_engineer_publications(command_id,commit_oid) VALUES($1,$2)",
            params![first.id.to_string(), "a".repeat(40)])?;
        super::directs::advance_queued(tx)
    }).unwrap();
    for (index, failure) in [
        CONTINUATION_NOT_SENT,
        WORKSPACE_IDENTITY_FAILURE,
        WORKSPACE_SCRATCH_WRITE_FAILURE,
        AGENT_CHECKOUT_UNAVAILABLE,
    ]
    .into_iter()
    .enumerate()
    {
        if index != 0 {
            prompt(None, "Refine the script");
        }
        let continuation = next();
        assert_eq!(continuation.session_id(), first.session_id());
        assert!(continuation
            .agent_spec
            .as_ref()
            .unwrap()
            .prompt
            .ends_with("\n\nUser request:\nRefine the script"));
        assert_eq!(
            continuation
                .agent_spec
                .as_ref()
                .unwrap()
                .user_prompt
                .as_deref(),
            Some("Refine the script")
        );
        assert_eq!(
            continuation
                .agent_spec
                .as_ref()
                .unwrap()
                .continuation
                .as_ref()
                .unwrap()
                .previous_command_id,
            first.id
        );
        ack(&continuation);
        // Deliberately no archive: these turns never reached OpenCode.
        complete(
            &continuation,
            agent_result(&continuation, AgentPhase::Failed, failure),
        );
    }
    let corrected_path = dir.path().join("corrected").to_str().unwrap().to_owned();
    if reopen_reason == AGENT_LOCATION_CHANGED {
        // Simulate a corrected runner binding after preparation while retaining
        // the old workspace receipt and native session history.
        store
            .mutate(
                RequestId::new(),
                "fixture.correct_binding",
                &project.id,
                |tx| {
                    let mut current = super::project(tx, project.id)?;
                    current
                        .runner_bindings
                        .get_mut(&runner)
                        .unwrap()
                        .repository_path = corrected_path.clone();
                    super::relational::save_project(tx, &current)?;
                    Ok(())
                },
            )
            .unwrap();
    }
    prompt(None, "Refine the script");
    let continuation = next();
    assert_eq!(continuation.session_id(), first.session_id());
    assert_eq!(
        continuation
            .agent_spec
            .as_ref()
            .unwrap()
            .continuation
            .as_ref()
            .unwrap()
            .previous_command_id,
        first.id
    );
    let path = |c: &RunnerCommand| {
        c.workspace_spec
            .as_ref()
            .unwrap()
            .setup
            .as_ref()
            .unwrap()
            .repository_path
            .clone()
    };
    if reopen_reason == AGENT_LOCATION_CHANGED {
        assert_ne!(path(&first), corrected_path);
        assert_eq!(path(&continuation), corrected_path);
    }
    ack(&continuation);
    complete(
        &continuation,
        agent_result(&continuation, AgentPhase::Failed, reopen_reason),
    );
    let replacement = next();
    assert_ne!(replacement.session_id(), first.session_id());
    assert_eq!(path(&replacement), path(&continuation));
    let spec = replacement.agent_spec.as_ref().unwrap();
    assert!(spec
        .prompt
        .ends_with("\n\nUser request:\nRefine the script"));
    assert_eq!(spec.user_prompt.as_deref(), Some("Refine the script"));
    assert_eq!(
        store.release_agent(project.id, vec![]).unwrap().id,
        direct.id
    );
    assert!(store.snapshot().unwrap().tickets.is_empty());
    // An ordinary failure is NOT proof that a prompt was unsent. Without
    // its archive, another prompt must remain fenced rather than replayed.
    ack(&replacement);
    complete(
        &replacement,
        agent_result(
            &replacement,
            AgentPhase::Failed,
            "Prompt delivery uncertain",
        ),
    );
    assert_eq!(
        prompt(None, "Do not blindly replay").current_command_id,
        Some(replacement.id)
    );
}
