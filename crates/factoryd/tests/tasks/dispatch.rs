#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn fresh_git_requests_preserve_the_whole_prompt_without_model_authorized_target_git() {
    for mixed in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("store");
        let store = Store::open_test(&db).unwrap();
        let project = store
            .create_project(CreateProject {
                key: None,
                logo: None,
                request_id: RequestId::new(),
                name: "Release routing".into(),
                repository: dir.path().join("project").display().to_string(),
                base_branch: "main".into(),
            })
            .unwrap();
        configure_models(&store);
        let runner = RunnerId::new();
        let original = if mixed {
            "Implement X, then commit, tag, push"
        } else {
            "commit, tag, push"
        };
        let task = store
            .submit_task(task_submission(SaveTask {
                request_id: RequestId::new(),
                id: None,
                expected_revision: Revision(0),
                project_id: project.id,
                requested_session: None,
                prompt: original.into(),
                images: vec![],
            }))
            .unwrap();
        store.autostart_runner(runner).unwrap();
        route_new(&store, task.id);
        prepare(&store, &store.pending(runner).unwrap()[0]);
        store.scheduler_tick().unwrap();
        let first = store.pending(runner).unwrap().pop().unwrap();
        assert!(is_implementer(&first));
        assert!(first
            .agent_spec
            .as_ref()
            .unwrap()
            .prompt
            .starts_with(original));
        assert!(first.workspace_spec.as_ref().unwrap().target_git.is_none());
        drop(store);
        let store = Store::open_test(&db).unwrap();
        store.scheduler_tick().unwrap();
        let pending = store.pending(runner).unwrap();
        assert_eq!(pending.len(), 1);
        let command = &pending[0];
        assert_eq!(command.intent_key.as_deref(), Some(task.key.as_str()));
        assert_eq!(first.id, command.id);
        assert_eq!(command.kind, CommandKind::RunAgent);
        assert!(command
            .agent_spec
            .as_ref()
            .unwrap()
            .prompt
            .starts_with(original));
        assert!(command
            .workspace_spec
            .as_ref()
            .unwrap()
            .target_git
            .is_none());
        store
            .require_target_git_support(runner, command.id, 1, false)
            .unwrap();
        assert_eq!(
            store
                .snapshot()
                .unwrap()
                .tickets
                .iter()
                .find(|t| t.id == task.id)
                .unwrap()
                .execution_command,
            Some(command.id)
        );
    }
}

#[test]
pub(super) fn committed_intent_wakes_scheduler_and_remapping_moves_future_intents_not_assigned_sessions(
) {
    use futures_util::FutureExt;
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store
        .create_project(CreateProject {
            key: None,
            logo: None,
            request_id: RequestId::new(),
            name: "Wakeup".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let old = RunnerId::new();
    let new = RunnerId::new();
    configure_models(&store);
    let wakeup = store.scheduler_wakeup();
    let submission = |prompt: &str| SaveTask {
        request_id: RequestId::new(),
        id: None,
        expected_revision: Revision(0),
        project_id: project.id,
        requested_session: None,
        prompt: prompt.into(),
        images: vec![],
    };
    store
        .submit_task(SubmitTask {
            runner_selection: None,
            include_project_knowledge: Some(false),
            grill_me: None,
            task: submission("Draft only"),
            draft: true,
            files: vec![],
            edit_token: None,
        })
        .unwrap();
    assert!(
        wakeup.notified().now_or_never().is_some(),
        "Saving a draft wakes the independent title generator, not implementation"
    );
    assert!(store.submit_task(task_submission(submission(""))).is_err());
    assert!(wakeup.notified().now_or_never().is_none());
    let task = store
        .submit_task(task_submission(submission("Route this intent")))
        .unwrap();
    assert!(wakeup.notified().now_or_never().is_some());
    assert!(store
        .snapshot()
        .unwrap()
        .tickets
        .iter()
        .any(|ticket| ticket.id == task.id));
    store.autostart_runner(old).unwrap();
    route_new(&store, task.id);
    let prep = store
        .pending(old)
        .unwrap()
        .into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    prepare(&store, &prep);
    let project = store
        .snapshot()
        .unwrap()
        .projects
        .into_iter()
        .find(|p| p.id == project.id)
        .unwrap();
    store
        .update_project(
            project.id,
            UpdateProject {
                cross_project_logs: None,
                request_id: RequestId::new(),
                expected_revision: project.revision,
                name: None,
                key: None,
                repository: None,
                base_branch: None,
                logo: None,
            },
        )
        .unwrap();
    store.scheduler_tick().unwrap();
    let existing = store.task_payload(task.id).unwrap();
    assert!(store
        .pending(old)
        .unwrap()
        .iter()
        .any(|c| Some(c.id) == existing.execution_command));
    let next = store
        .submit_task(task_submission(submission("Use the new runner")))
        .unwrap();
    route_new(&store, next.id);
    let prep = store
        .pending(new)
        .unwrap()
        .into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    prepare(&store, &prep);
    store.scheduler_tick().unwrap();
    assert!(store.pending(new).unwrap().iter().any(|c| is_implementer(c)
        && Some(c.id) == store.task_payload(next.id).unwrap().execution_command));
}

#[test]
pub(super) fn manual_prompt_reopens_a_normally_closed_worker_only_after_valid_admission() {
    let s = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Closed worker chat".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let intent = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Interview".into(),
            description: "Continue the interview".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let first = s.pending(runner).unwrap().pop().unwrap();
    s.set_session_manual(
        first.id,
        SetSessionManual {
            request_id: RequestId::new(),
            manual: true,
        },
    )
    .unwrap();
    agent_reply(
        &s,
        &first,
        &format!("{PUBLICATION_PREPARED_PREFIX}\nInterview response"),
    );
    final_archive(&s, &first);
    let owner = s
        .snapshot()
        .unwrap()
        .streams
        .into_iter()
        .find(|w| w.id == first.stream_id)
        .unwrap();
    s.close_session(
        first.id,
        CloseSession {
            request_id: RequestId::new(),
            expected_stream_revision: owner.revision,
            reason: "The session succeeded.".into(),
        },
    )
    .unwrap();
    let prompt = |text: &str| PromptSession {
        request_id: RequestId::new(),
        prompt: text.into(),
        images: vec![],
        files: vec![],
    };
    assert!(s.prompt_manual_session(first.id, prompt("")).is_err());
    assert!(
        s.session_closure(first.id).unwrap().is_some(),
        "Invalid input must not reopen"
    );
    let body = prompt("Weiter mit dem Interview.");
    let next = s.prompt_manual_session(first.id, body.clone()).unwrap();
    assert_eq!(next.session_root(), first.id);
    assert_eq!(next.stream_id, first.stream_id);
    assert_eq!(
        s.task_payload(intent.id).unwrap().execution_command,
        Some(next.id)
    );
    assert!(s.session_closure(first.id).unwrap().is_none());
    assert_eq!(s.prompt_manual_session(first.id, body).unwrap().id, next.id);
}

#[test]
pub(super) fn published_session_cannot_be_reused_even_after_reopening_it() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Archived".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let first = store
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            prompt: "Initial request".into(),
            images: vec![],
            requested_session: None,
        }))
        .unwrap();
    configure_models(&store);
    store.autostart_runner(runner).unwrap();
    route_new(&store, first.id);
    let prep = store
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    prepare(&store, &prep);
    store.scheduler_tick().unwrap();
    let original = store
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.agent_spec.as_ref().is_some_and(|a| !a.read_only))
        .unwrap();
    assert!(original.agent_spec.as_ref().unwrap().repo_skills.is_none());
    complete(
        &store,
        &original,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: original.session_id(),
                message_id: agent_message_id(original.id),
                phase: AgentPhase::Succeeded,
                summary: format!("{PUBLICATION_PREPARED_PREFIX}\nDone"),
            },
        },
    );
    store
        .report_archive(
            runner,
            original.id,
            ReportArchive {
                ownership_epoch: original.ownership_epoch,
                batch: ArchiveBatch {
                    session_id: original.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
    approve_review(&store, runner);
    finish_publication(&store, runner);
    let owner = store
        .snapshot()
        .unwrap()
        .streams
        .into_iter()
        .find(|w| w.id == original.stream_id)
        .unwrap();
    store
        .close_session(
            original.id,
            CloseSession {
                request_id: RequestId::new(),
                expected_stream_revision: owner.revision,
                reason: "Archived".into(),
            },
        )
        .unwrap();
    store
        .set_project_skills(
            project.id,
            SetProjectSkills {
                request_id: RequestId::new(),
                expected_revision: Revision(0),
                repo_skills: vec!["new-skill".into()],
                factory_skills: vec![],
            },
        )
        .unwrap();
    assert!(store
        .prompt_session(
            original.id,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "Follow up in this session".into(),
                images: vec![],
                files: vec![],
            }
        )
        .is_err());
    assert!(store.session_closure(original.id).unwrap().is_some());
    let snapshot = store.desktop_snapshot().unwrap();
    assert!(snapshot
        .commands
        .iter()
        .all(|c| c.id == original.id || c.session_root() != original.id));
}

#[tokio::test]
pub(super) async fn direct_session_prompt_remains_pinned_but_new_intent_does_not_wait_for_missing_context(
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Fixed".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let runner = RunnerId::new();
    configure_models(&s);
    s.autostart_runner(runner).unwrap();
    let task = |text: &str, session| SaveTask {
        request_id: RequestId::new(),
        id: None,
        expected_revision: Revision(0),
        project_id: p.id,
        prompt: text.into(),
        images: vec![],
        requested_session: session,
    };
    let first = s
        .submit_task(task_submission(task("Build calculator", None)))
        .unwrap();
    configure_models(&s);
    s.autostart_runner(runner).unwrap();
    route_new(&s, first.id);
    assert!(
        s.supervisor_policy(p.id).unwrap().is_none(),
        "A new intent no longer requires a routing controller"
    );
    let prep = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    prepare(&s, &prep);
    s.scheduler_tick().unwrap();
    let c = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.kind == CommandKind::RunAgent)
        .unwrap();
    let direct = PromptSession {
        request_id: RequestId::new(),
        prompt: format!(
            "Add multiplication\n{}End of follow-up.",
            "Details: ä, ö, ü.\n".repeat(3_000)
        ),
        images: vec![],
        files: vec![
            PromptFile::from_bytes("details.txt".into(), b"Direct session details").unwrap(),
        ],
    };
    let follow = post_prompt(&s, &format!("/v1/commands/{}/prompt", c.id), &direct).await;
    assert_eq!(follow.id, first.id);
    assert_eq!(follow.prompt, first.prompt);
    assert_eq!(follow.project_id, p.id);
    assert_eq!(
        s.prompt_session(c.id, direct.clone()).unwrap().id,
        follow.id
    );
    let controller = s
        .snapshot()
        .unwrap()
        .commands
        .into_iter()
        .find(|c| {
            c.agent_spec
                .as_ref()
                .is_some_and(|spec| spec.role == "orchestrator")
        })
        .unwrap();
    assert!(s
        .prompt_session(
            controller.id,
            PromptSession {
                request_id: RequestId::new(),
                ..direct.clone()
            }
        )
        .is_err());
    assert!(s
        .prompt_session(
            CommandId::new(),
            PromptSession {
                request_id: RequestId::new(),
                ..direct.clone()
            }
        )
        .is_err());
    s.scheduler_tick().unwrap();
    assert!(
        s.desktop_snapshot()
            .unwrap()
            .intent_problems
            .iter()
            .all(|problem| problem.ticket_id != follow.id),
        "Waiting for an active session is not an Intent problem"
    );
    let orphan = s
        .submit_task(task_submission(task(
            "A formerly fixed follow-up",
            Some(c.id),
        )))
        .unwrap();
    let missing = CommandId::new();
    let historical = s
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: p.id,
            runner_id: runner,
            goal: "Historical missing context".into(),
            ticket_ids: vec![],
        })
        .unwrap();
    {
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        // The referenced command identity is retained by FK; its usable session
        // context may still be absent (for example after historical recovery).
        db.execute("INSERT INTO commands(id,stream_id,runner_id,ownership_epoch,kind,state,created_ms)
            SELECT $1,$3,runner_id,ownership_epoch,'run_agent','failed',created_ms FROM commands WHERE id=$2",
            factoryd::database::params![missing.to_string(),c.id.to_string(),historical.id.to_string()]).unwrap();
        db.execute(
            "UPDATE tickets SET requested_session=$1 WHERE id=$2",
            factoryd::database::params![missing.to_string(), orphan.id.to_string()],
        )
        .unwrap();
    }
    route_new(&s, orphan.id);
    let problems = s.desktop_snapshot().unwrap().intent_problems;
    assert!(
        problems.iter().all(|p| p.ticket_id != orphan.id),
        "A missing context reference is not a blocker for a new intent"
    );
    let before = s.task_payload(orphan.id).unwrap();
    assert_eq!(before.requested_session, Some(missing));
    assert_eq!(before.prompt, orphan.prompt);
    let separate = before
        .execution_command
        .and_then(|id| {
            s.snapshot()
                .unwrap()
                .commands
                .into_iter()
                .find(|run| run.id == id)
        })
        .unwrap();
    assert_eq!(separate.kind, CommandKind::PrepareWorkspace);
    assert_ne!(separate.stream_id, c.stream_id);
    s.delete_task(
        orphan.id,
        DeleteTask {
            request_id: RequestId::new(),
        },
    )
    .unwrap();
    complete(
        &s,
        &c,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: c.session_id(),
                message_id: agent_message_id(c.id),
                phase: AgentPhase::Succeeded,
                summary: format!("{PUBLICATION_PREPARED_PREFIX}\nCalculator done"),
            },
        },
    );
    s.scheduler_tick().unwrap();
    s.report_archive(
        runner,
        c.id,
        ReportArchive {
            ownership_epoch: 1,
            batch: ArchiveBatch {
                session_id: c.session_id(),
                revision: 1,
                captured_unix_ms: 1,
                final_scan_complete: true,
                messages: vec![],
            },
        },
    )
    .unwrap();
    s.scheduler_tick().unwrap();
    let continuing = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|run| run.id != c.id && run.session_root() == c.id)
        .unwrap();
    assert_eq!(continuing.stream_id, c.stream_id);
    assert_eq!(continuing.agent_spec.as_ref().unwrap().files, direct.files);
    assert_eq!(
        s.task_payload(first.id).unwrap().execution_command,
        Some(continuing.id)
    );
    let automatic = s
        .submit_task(task_submission(task("Add division", None)))
        .unwrap();
    route_new(&s, automatic.id);
    let automatic_command = s.task_payload(automatic.id).unwrap().execution_command;
    let preparation = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| Some(c.id) == automatic_command)
        .unwrap();
    assert_eq!(preparation.kind, CommandKind::PrepareWorkspace);
    assert_ne!(preparation.stream_id, c.stream_id);
    assert_eq!(
        s.task_payload(automatic.id).unwrap().execution_command,
        Some(preparation.id)
    );
    let p = s.snapshot().unwrap().projects[0].clone();
    let limit = SetSessionLimit {
        request_id: RequestId::new(),
        expected_revision: p.revision,
        max_sessions: 3,
    };
    let changed = s.set_session_limit(p.id, limit.clone()).unwrap();
    assert_eq!(changed.max_sessions, 3);
    assert_eq!(
        s.set_session_limit(p.id, limit).unwrap().revision,
        changed.revision
    );
    assert!(s
        .set_session_limit(
            p.id,
            SetSessionLimit {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                max_sessions: 2
            }
        )
        .is_err());
    drop(s);
    let s = Store::open_test(&path).unwrap();
    assert_eq!(s.scheduler_policy(p.id).unwrap().unwrap().max_parallel, 3);
    assert_eq!(s.snapshot().unwrap().projects[0].max_sessions, 3);
}
