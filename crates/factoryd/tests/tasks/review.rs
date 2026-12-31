use super::*;

#[test]
pub(super) fn reviewer_requeues_the_same_intent_and_session_ahead_of_new_work() {
    reviewer_requeues_remaining_work(false);
}

#[test]
pub(super) fn interrupted_snapshot_resumes_before_review_on_the_same_worktree() {
    reviewer_requeues_remaining_work(true);
}

pub(super) fn reviewer_requeues_remaining_work(interrupted: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Validation".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    s.set_session_limit(
        project.id,
        SetSessionLimit {
            request_id: RequestId::new(),
            expected_revision: project.revision,
            max_sessions: 1,
        },
    )
    .unwrap();
    configure_models(&s);
    let create = |s: &Store, text: &str, priority| {
        s.create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: text.into(),
            description: text.into(),
            acceptance_criteria: String::new(),
            priority,
        })
        .unwrap()
    };
    let intent = create(&s, "Implement all three steps", 1);
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let first = s.pending(runner).unwrap().pop().unwrap();
    assert!(first.agent_spec.as_ref().unwrap().defer_publication);
    let sample = |s: &Store, command: &RunnerCommand, revision, text: &str| {
        s.report_excerpt(
            command.runner_id,
            command.id,
            ReportExcerpt {
                ownership_epoch: command.ownership_epoch,
                excerpt: SessionExcerpt {
                    session_title: None,
                    session_id: command.session_id(),
                    revision: Revision(revision),
                    captured_unix_ms: revision,
                    older_omitted: false,
                    messages: vec![],
                    activity: Some(text.into()),
                },
            },
        )
        .unwrap();
    };
    let evidence = if interrupted {
        SESSION_STOPPED_PREFIX
    } else {
        NO_GIT_CHANGES_MARKER
    };
    agent_reply(&s, &first, &format!("{PUBLICATION_PREPARED_PREFIX}\n{evidence}\n\nAgentenergebnis:\nI implemented step one."));
    sample(&s, &first, 1, "Implementer response");
    assert_eq!(
        s.desktop_snapshot().unwrap().intent_session_activity[&intent.id],
        "Implementer response"
    );
    assert!(s.snapshot().unwrap().intent_session_activity.is_empty());
    let current = |s: &Store, id| {
        s.snapshot()
            .unwrap()
            .tickets
            .into_iter()
            .find(|t| t.id == id)
            .unwrap()
    };
    if interrupted {
        assert_eq!(current(&s, intent.id).status, TicketState::RecoveryQueued);
        let failed = s
            .snapshot()
            .unwrap()
            .commands
            .into_iter()
            .find(|c| c.id == first.id)
            .unwrap();
        assert_eq!(
            failed.state,
            CommandState::Failed,
            "A snapshot must not turn an interruption into success"
        );
        assert!(resumable_interrupted_implementation(&failed));
        s.scheduler_tick().unwrap();
        assert!(!s
            .pending(runner)
            .unwrap()
            .iter()
            .any(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer")));
        final_archive(&s, &first);
        factoryd::database::Connection::open_test(&path)
            .unwrap()
            .execute(
                "UPDATE commands SET created_ms=1 WHERE id=$1",
                [first.id.to_string()],
            )
            .unwrap();
        drop(s);
        let s = Store::open_test(&path).unwrap();
        s.scheduler_tick().unwrap();
        let resumed = s
            .pending(runner)
            .unwrap()
            .into_iter()
            .find(|c| is_intent_recovery(c))
            .expect("Automatically continue after restart");
        assert_eq!(resumed.workspace_spec, first.workspace_spec);
        assert_eq!(resumed.session_id(), first.session_id());
        assert_eq!(
            resumed
                .agent_spec
                .as_ref()
                .unwrap()
                .continuation
                .as_ref()
                .unwrap()
                .previous_command_id,
            first.id
        );
        assert_eq!(current(&s, intent.id).execution_command, Some(resumed.id));
        assert!(!implementation_complete(&resumed));
        agent_reply(
            &s,
            &resumed,
            &format!("{PUBLICATION_PREPARED_PREFIX}\nAll steps implemented and tested."),
        );
        assert_eq!(current(&s, intent.id).status, TicketState::ValidationQueued);
        return;
    }
    assert_eq!(current(&s, intent.id).status, TicketState::ValidationQueued);
    let owner = s
        .snapshot()
        .unwrap()
        .streams
        .into_iter()
        .find(|w| w.id == first.stream_id)
        .unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let review = s.pending(runner).unwrap().pop().unwrap();
    let spec = review.agent_spec.as_ref().unwrap();
    assert_eq!(spec.role, "reviewer");
    assert_eq!(spec.review_of, Some(intent.id));
    assert!(spec.read_only && spec.images.is_empty() && spec.files.is_empty());
    assert!(spec.prompt.contains("Implement all three steps"));
    assert!(spec.prompt.contains("I implemented step one."));
    assert!(spec
        .prompt
        .contains("auch bei bereits zuvor fehlgeschlagenen Tests"));
    assert!(spec.prompt.contains("Review policy: evidenced-defects-v1"));
    assert!(spec.prompt.contains(
        "Verlange keine vorsorglichen Prüfungen oder Wiederholungen erfolgreicher Tests"
    ));
    assert!(spec
        .prompt
        .contains("Fehlende oder gekürzte Ausschnitte rechtfertigen keine Nacharbeit"));
    assert!(spec.prompt.contains(&format!(
        "\"runner_reports_unchanged_git_tree\":{}",
        !interrupted
    )));
    assert!(
        !spec
            .prompt
            .contains("implementer_stopped_without_final_response"),
        "Interrupted executions are recovered before Review, not offered as review evidence"
    );
    assert!(!s
        .desktop_snapshot()
        .unwrap()
        .intent_session_activity
        .contains_key(&intent.id));
    agent_reply(
        &s,
        &review,
        r#"{"action":"rework","problem":"Steps two and three are missing.","evidence":"The Implementer reports only step one complete.","followup":"Implement steps two and three."}"#,
    );
    final_archive(&s, &review);
    sample(&s, &review, 1, "Review in progress");
    assert_eq!(
        s.desktop_snapshot().unwrap().intent_session_activity[&intent.id],
        "Review in progress"
    );
    sample(&s, &review, 2, "Review update");
    assert_eq!(
        s.desktop_snapshot().unwrap().intent_session_activity[&intent.id],
        "Review update"
    );
    s.scheduler_tick().unwrap();
    assert_eq!(current(&s, intent.id).status, TicketState::ReworkQueued);
    assert!(
        s.pending(runner).unwrap().is_empty(),
        "Do not resume before the final archive"
    );
    final_archive(&s, &first);
    assert!(
        s.continue_agent(
            first.stream_id,
            ContinueAgent {
                request_id: RequestId::new(),
                expected_revision: owner.revision,
                previous_command_id: first.id,
                prompt: "Unrelated work".into(),
            }
        )
        .is_err(),
        "Only the queued Reviewer handoff may resume this session"
    );
    let fresh = create(&s, "A high-priority new intent", 3);
    drop(s);
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let rework = &pending[0];
    assert_eq!(rework.stream_id, first.stream_id);
    assert_eq!(rework.workspace_spec, first.workspace_spec);
    assert_eq!(rework.session_id(), first.session_id());
    assert_eq!(
        rework
            .agent_spec
            .as_ref()
            .unwrap()
            .continuation
            .as_ref()
            .unwrap()
            .previous_command_id,
        first.id
    );
    assert!(rework
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .contains("Implement steps two and three."));
    assert!(rework
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .contains("call the question tool"));
    assert_eq!(current(&s, intent.id).execution_command, Some(rework.id));
    assert_eq!(current(&s, fresh.id).execution_command, None);
    assert!(rework.agent_spec.as_ref().unwrap().defer_publication);
    agent_reply(
        &s,
        rework,
        &format!("{PUBLICATION_PREPARED_PREFIX}\nI implemented steps two and three."),
    );
    s.scheduler_tick().unwrap();
    let reviewer = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer"))
        .unwrap();
    let spec = reviewer.agent_spec.as_ref().unwrap();
    assert_eq!(reviewer.session_id(), review.session_id());
    assert_eq!(
        spec.continuation.as_ref().unwrap().previous_command_id,
        review.id
    );
    assert_eq!(spec.review_source, Some(rework.id));
    assert!(spec.read_only);
    let prompt = &spec.prompt;
    assert!(
        prompt.contains("I implemented step one.")
            && prompt.contains("I implemented steps two and three.")
    );
    agent_reply(
        &s,
        &reviewer,
        r#"{"action":"rework","followup":"The visible diff is incomplete. Check the draft preview call sites and repeat the UI tests."}"#,
    );
    final_archive(&s, &reviewer);
    s.scheduler_tick().unwrap();
    let retried = current(&s, intent.id);
    assert_eq!(retried.status, TicketState::ValidationQueued);
    assert_eq!(
        retried.execution_command,
        Some(rework.id),
        "A request merely to check/test must retry only the Reviewer, not the Implementer"
    );
    factoryd::database::Connection::open_test(&path)
        .unwrap()
        .execute(
            "UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1 AND step='review'",
            [intent.id.to_string()],
        )
        .unwrap();
    s.scheduler_tick().unwrap();
    let new_review = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer"))
        .unwrap();
    assert_ne!(new_review.id, reviewer.id);
    assert_eq!(new_review.session_id(), review.session_id());
    assert_eq!(
        new_review
            .agent_spec
            .as_ref()
            .unwrap()
            .continuation
            .as_ref()
            .unwrap()
            .previous_command_id,
        reviewer.id
    );
    assert!(s
        .snapshot()
        .unwrap()
        .commands
        .iter()
        .any(|c| c.id == reviewer.id));
    let current_project = s
        .snapshot()
        .unwrap()
        .projects
        .into_iter()
        .find(|p| p.id == project.id)
        .unwrap();
    s.update_profile(
        project.id,
        UpdateProfile {
            request_id: RequestId::new(),
            expected_revision: current_project.revision,
            profile: ExecutionProfile {
                provider_id: String::new(),
                model_id: String::new(),
                ..current_project.profile
            },
        },
    )
    .unwrap();
    agent_reply(&s, &new_review, r#"{"action":"approve"}"#);
    s.scheduler_tick().unwrap();
    let publication = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| direct_merge_source(c).is_some())
        .unwrap();
    assert_eq!(direct_merge_source(&publication), Some(rework.id));
    assert_eq!(publication.workspace_spec, rework.workspace_spec);
    assert_eq!(
        current(&s, intent.id).status,
        TicketState::IntegrationQueued
    );
    agent_reply(&s, &publication, PUBLICATION_CONFIRMED_PREFIX);
    assert_eq!(
        current(&s, intent.id).status,
        TicketState::TargetMainPending,
        "A Runner publication alone cannot invent the Factory integration record"
    );
    let history = s.task_history(intent.id, None).unwrap();
    assert!(history
        .entries
        .iter()
        .any(|e| e.message.contains("Nacharbeit")));
    assert!(history
        .entries
        .iter()
        .any(|e| e.command_state == Some(CommandState::Succeeded)
            && e.command_id == Some(new_review.id)));
    assert!(!history
        .entries
        .iter()
        .any(|e| e.message == "Reviewer hat die Erfüllung anhand des Textes bestätigt"));
    for command in [first.id, rework.id, reviewer.id, new_review.id] {
        assert!(
            history
                .entries
                .iter()
                .any(|e| e.command_id == Some(command)),
            "Missing {command}"
        );
        assert!(!s
            .task_history(fresh.id, None)
            .unwrap()
            .entries
            .iter()
            .any(|e| e.command_id == Some(command)));
    }
}

pub(super) fn decide(s: &Store, c: &RunnerCommand, text: &str) {
    assert_eq!(c.agent_spec.as_ref().unwrap().role, "orchestrator");
    assert!(c.agent_spec.as_ref().unwrap().read_only);
    complete(
        s,
        c,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: c.session_id(),
                message_id: agent_message_id(c.id),
                phase: AgentPhase::Succeeded,
                summary: text.into(),
            },
        },
    );
}

pub(super) fn route_new(s: &Store, task: TicketId) {
    for _ in 0..5 {
        s.scheduler_tick().unwrap();
        let snap = s.snapshot().unwrap();
        if snap
            .streams
            .iter()
            .any(|stream| stream.ticket_ids.contains(&task))
        {
            return;
        }
        let pending = || {
            snap.commands
                .iter()
                .filter(|c| c.state == CommandState::Pending)
        };
        let c = pending()
            .find(|c| {
                snap.streams
                    .iter()
                    .any(|s| s.id == c.stream_id && s.goal == "Orchestrator")
            })
            .or_else(|| pending().next())
            .unwrap();
        if c.kind == CommandKind::PrepareWorkspace {
            prepare(s, c);
        } else if c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer") {
            agent_reply(s, c, r#"{"action":"approve"}"#);
        } else {
            decide(s, c, r#"{"intent_title":"Independent task"}"#);
        }
    }
    panic!("routing did not assign task");
}

pub(super) fn approve_review(s: &Store, runner: RunnerId) {
    s.scheduler_tick().unwrap();
    for preparation in s
        .pending(runner)
        .unwrap()
        .iter()
        .filter(|c| c.kind == CommandKind::PrepareWorkspace)
    {
        prepare(s, preparation);
    }
    s.scheduler_tick().unwrap();
    let review = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer"))
        .unwrap();
    agent_reply(s, &review, r#"{"action":"approve"}"#);
    s.scheduler_tick().unwrap();
}

pub(super) fn finish_publication(s: &Store, runner: RunnerId) {
    if let Some(publication) = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| direct_merge_source(c).is_some())
    {
        agent_reply(s, &publication, PUBLICATION_CONFIRMED_PREFIX);
    }
}
