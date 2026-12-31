use super::*;

#[test]
pub(super) fn manual_session_preserves_the_intent_and_only_reviews_after_handoff() {
    for (changed, decision_only, fail_initial) in [
        (true, false, false),
        (false, false, false),
        (true, true, false),
        (false, false, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let project = s
            .create_project(CreateProject {
                logo: None,
                key: None,
                request_id: RequestId::new(),
                name: "Manual session".into(),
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
        let intent = s
            .create_ticket(CreateTicket {
                request_id: RequestId::new(),
                project_id: project.id,
                title: "Original request".into(),
                description: "Implement the original proposal".into(),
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
        let change_mode = |manual| SetSessionManual {
            request_id: RequestId::new(),
            manual,
        };
        let prompt = || PromptSession {
            request_id: RequestId::new(),
            prompt: "Revised goal: only decide the format".into(),
            files: vec![],
            images: vec![],
        };
        let mut empty = prompt();
        empty.prompt.clear();
        assert!(s.prompt_manual_session(first.id, empty).is_err());
        assert!(
            s.snapshot().unwrap().manual_sessions.is_empty(),
            "Rejected prompts must not take over"
        );
        let body = prompt();
        let turn = s.prompt_manual_session(first.id, body.clone()).unwrap();
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        let (receipt_kind, waiting): (String, bool) = db
            .query_row(
                "SELECT r.history_kind,h.waiting_for_previous_value FROM requests r
             JOIN history_manual_prompt_receipt h ON h.request_id=r.id WHERE r.id=$1",
                [body.request_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(receipt_kind, "ManualPromptReceipt");
        assert!(
            waiting,
            "the real prompt API must retain its deferred receipt discriminator"
        );
        assert_eq!(
            s.prompt_manual_session(first.id, body.clone()).unwrap(),
            turn
        );
        assert_eq!(s.snapshot().unwrap().manual_sessions, [first.id]);
        assert_eq!(s.snapshot().unwrap().deferred_manual_turns[0].id, turn.id);
        assert_eq!(
            s.task_payload(intent.id).unwrap().execution_command,
            Some(first.id)
        );
        assert_eq!(
            s.task_payload(intent.id).unwrap().status,
            TicketState::ImplementationStarting
        );
        assert!(s.set_session_manual(first.id, change_mode(false)).is_err());
        assert!(s.prompt_manual_session(first.id, prompt()).is_err());
        assert!(
            s.prompt_session(first.id, prompt()).is_err(),
            "Legacy clients cannot queue an Intent into a held session"
        );
        assert_eq!(
            s.pending(runner)
                .unwrap()
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            [first.id]
        );
        s.acknowledge(
            runner,
            first.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: first.ownership_epoch,
            },
        )
        .unwrap();
        s.observe_agent(
            runner,
            first.id,
            ObserveAgent {
                ownership_epoch: first.ownership_epoch,
                progress: AgentProgress {
                    session_id: first.session_id(),
                    message_id: agent_message_id(first.id),
                    phase: AgentPhase::Running,
                    summary: "OpenCode execution active".into(),
                },
            },
        )
        .unwrap();
        assert_eq!(
            s.task_payload(intent.id).unwrap().status,
            TicketState::InProgress
        );
        assert!(
            matches!(
                s.queue_session_prompt(first.id, prompt(), &[runner]),
                Err(factoryd::store::StoreError::WorkConflict)
            ),
            "Native queue must not overtake the deferred takeover prompt"
        );
        if fail_initial {
            complete(
                &s,
                &first,
                CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: first.session_id(),
                        message_id: agent_message_id(first.id),
                        phase: AgentPhase::Failed,
                        summary: "OpenCode failed before finishing".into(),
                    },
                },
            );
            s.scheduler_tick().unwrap();
            let snapshot = s.snapshot().unwrap();
            assert!(s.pending(runner).unwrap().is_empty());
            assert_eq!(
                snapshot.deferred_manual_turns[0].state,
                CommandState::Failed
            );
            assert_eq!(snapshot.tickets[0].status, TicketState::RecoveryQueued);
            assert!(snapshot
                .intent_problems
                .iter()
                .any(|p| p.ticket_id == intent.id && p.reason.contains("Jetzt implementieren")));
            assert_eq!(
                s.run_intent_action(
                    intent.id,
                    RunIntentAction {
                        request_id: RequestId::new(),
                        expected_revision: snapshot.tickets[0].revision,
                        action: IntentAction::Implement,
                    },
                    None
                )
                .unwrap()
                .status,
                TicketState::ImplementationQueued
            );
            continue;
        }
        agent_reply(
            &s,
            &first,
            &format!("{PUBLICATION_PREPARED_PREFIX}\nOriginal work"),
        );
        s.scheduler_tick().unwrap();
        assert_eq!(
            s.task_payload(intent.id).unwrap().status,
            TicketState::ImplementationStarting
        );
        assert!(
            s.pending(runner).unwrap().is_empty(),
            "A result alone must not start the chat turn"
        );
        assert!(
            s.run_intent_action(
                intent.id,
                RunIntentAction {
                    request_id: RequestId::new(),
                    expected_revision: s.task_payload(intent.id).unwrap().revision,
                    action: IntentAction::Validate,
                },
                None
            )
            .is_err(),
            "Review must not bypass a queued chat turn"
        );

        drop(s);
        let s = Store::open_test(&path).unwrap();
        assert_eq!(s.snapshot().unwrap().manual_sessions, [first.id]);
        assert_eq!(s.prompt_manual_session(first.id, body).unwrap(), turn);
        assert_eq!(s.snapshot().unwrap().deferred_manual_turns[0].id, turn.id);
        final_archive(&s, &first);
        s.scheduler_tick().unwrap();
        assert!(s.snapshot().unwrap().deferred_manual_turns.is_empty());
        assert_eq!(
            s.pending(runner)
                .unwrap()
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            [turn.id]
        );
        assert_eq!(
            s.task_payload(intent.id).unwrap().status,
            TicketState::ImplementationStarting
        );
        assert_eq!(turn.session_root(), first.id);
        assert_eq!(turn.stream_id, first.stream_id);
        let spec = turn.agent_spec.as_ref().unwrap();
        assert!(spec.manual_turn && spec.defer_publication);
        assert_eq!(spec.prompt, "Revised goal: only decide the format");
        let report = if changed {
            format!("{PUBLICATION_PREPARED_PREFIX}\nGit diff: +Format decision")
        } else {
            format!("{PUBLICATION_PREPARED_PREFIX}\n{NO_GIT_CHANGES_MARKER}\nFormat decided in conversation.")
        };
        agent_reply(&s, &turn, &report);
        final_archive(&s, &turn);
        s.scheduler_tick().unwrap();
        let snapshot = s.snapshot().unwrap();
        assert_eq!(snapshot.tickets.len(), 1);
        assert_eq!(snapshot.tickets[0].id, intent.id);
        assert_eq!(snapshot.tickets[0].description, intent.description);
        assert_eq!(snapshot.tickets[0].status, TicketState::ManualHeld);
        assert!(s.pending(runner).unwrap().is_empty());

        assert!(!s.set_session_manual(first.id, change_mode(false)).unwrap());
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let review = s.pending(runner).unwrap().pop().unwrap();
        let spec = review.agent_spec.as_ref().unwrap();
        assert_eq!(spec.role, "reviewer");
        assert!(spec.prompt.contains("Revised goal: only decide the format"));
        assert!(spec.prompt.contains(&report.lines().last().unwrap()));
        assert!(s.prompt_manual_session(first.id, prompt()).is_err());
        assert!(s
            .restart_implementation_with_prompt(intent.id, prompt())
            .is_err());
        let decision = if decision_only {
            r#"{"action":"approve_decision","no_change_reason":"The requested format decision is complete; do not publish the earlier snapshot."}"#
        } else {
            r#"{"action":"approve","no_change_reason":"Format selected as requested."}"#
        };
        agent_reply(&s, &review, decision);
        s.scheduler_tick().unwrap();
        if decision_only {
            assert_eq!(
                s.task_payload(intent.id).unwrap().status,
                TicketState::WaitingAcceptance
            );
            s.merger_tick().unwrap();
            assert!(s.pending(runner).unwrap().iter().all(|command| command
                .agent_spec
                .as_ref()
                .is_none_or(|spec| spec.role != MERGER_ROLE)));
            let accepted = s
                .run_intent_action(
                    intent.id,
                    RunIntentAction {
                        request_id: RequestId::new(),
                        expected_revision: s.task_payload(intent.id).unwrap().revision,
                        action: IntentAction::Accept,
                    },
                    None,
                )
                .unwrap();
            assert_eq!(accepted.status, TicketState::Accepted);
            let file = PromptFile::from_bytes("format.txt".into(), b"Use TSV").unwrap();
            let followup = PromptSession {
                request_id: RequestId::new(),
                prompt: "Implement TSV now".into(),
                files: vec![file.clone()],
                images: vec![],
            };
            let policy = s.scheduler_policy(project.id).unwrap().unwrap();
            let disabled = s
                .set_scheduler(
                    project.id,
                    SetScheduler {
                        request_id: RequestId::new(),
                        expected_revision: policy.revision,
                        enabled: false,
                        runner_ids: policy.runner_ids.clone(),
                        max_parallel: policy.max_parallel,
                    },
                )
                .unwrap();
            assert!(!disabled.enabled);
            let queued = s
                .restart_implementation_with_prompt(intent.id, followup.clone())
                .unwrap();
            assert_eq!(queued.status, TicketState::ImplementationQueued);
            assert_eq!(queued.id, intent.id);
            assert_eq!(queued.execution_command, None);
            assert_eq!(
                s.restart_implementation_with_prompt(intent.id, followup.clone())
                    .unwrap()
                    .revision,
                queued.revision
            );
            let active = s.scheduler_policy(project.id).unwrap().unwrap();
            assert!(active.enabled);
            assert_eq!(active.revision, Revision(disabled.revision.0 + 1));
            assert_eq!(active.runner_ids, policy.runner_ids);
            assert_eq!(active.max_parallel, policy.max_parallel);
            s.scheduler_tick().unwrap();
            let prepared = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| c.kind == CommandKind::PrepareWorkspace)
                .unwrap();
            assert_ne!(prepared.stream_id, first.stream_id);
            prepare(&s, &prepared);
            s.scheduler_tick().unwrap();
            let next = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(is_implementer)
                .unwrap();
            let spec = next.agent_spec.unwrap();
            assert!(!spec.discussion && !spec.read_only);
            assert!(spec.prompt.contains(followup.prompt.as_str()));
            assert_eq!(spec.user_prompt.as_deref(), Some(followup.prompt.as_str()));
            assert_eq!(spec.files, vec![file]);
            assert_eq!(s.snapshot().unwrap().tickets.len(), 1);
            continue;
        }
        if changed {
            let merger = s.pending(runner).unwrap().pop().unwrap();
            assert_eq!(
                merger.agent_spec.as_ref().unwrap().prompt,
                format!("{DIRECT_MERGE_PREFIX}{}", turn.id)
            );
            assert!(s.set_session_manual(first.id, change_mode(true)).is_err());
            agent_reply(
                &s,
                &merger,
                &format!("{PUBLICATION_BLOCKED_PREFIX}\n{LOCAL_PUBLICATION_OVERLAP}"),
            );
            s.merger_tick().unwrap();
            let retry = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(is_merger_recovery)
                .unwrap();
            assert!(retry
                .agent_spec
                .as_ref()
                .unwrap()
                .prompt
                .contains("Previous publication diagnostic"));
            agent_reply(
                &s,
                &retry,
                &format!("{PUBLICATION_BLOCKED_PREFIX}\n{LOCAL_PUBLICATION_OVERLAP}"),
            );
            s.merger_tick().unwrap();
            let pending = s.pending(runner).unwrap();
            assert!(
                !pending.iter().any(is_merger_recovery),
                "Retry must respect backoff: {pending:?}"
            );
            assert_eq!(
                s.task_payload(intent.id).unwrap().status,
                TicketState::IntegrationRetry
            );
            factoryd::database::Connection::open_test(&path)
                .unwrap()
                .execute(
                    "UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1",
                    [intent.id.to_string()],
                )
                .unwrap();
            s.merger_tick().unwrap();
            let merger = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(is_merger_recovery)
                .unwrap();
            assert_ne!(merger.id, retry.id);
            agent_reply(
                &s,
                &merger,
                &format!("{PUBLICATION_CONFIRMED_PREFIX}\nPublished"),
            );
            confirm_test_main_receipt(&s, &path, intent.id, project.id, turn.id, runner);
            let waiting = s.task_payload(intent.id).unwrap();
            let accepted = s
                .run_intent_action(
                    intent.id,
                    RunIntentAction {
                        request_id: RequestId::new(),
                        expected_revision: waiting.revision,
                        action: IntentAction::Accept,
                    },
                    None,
                )
                .unwrap();
            assert_eq!(accepted.status, TicketState::Accepted);
            assert_eq!(accepted.execution_command, waiting.execution_command);
            let file = PromptFile::from_bytes("notes.txt".into(), b"Prior format options").unwrap();
            let prompt = PromptSession {
                request_id: RequestId::new(),
                prompt: "Could we also support TSV?".into(),
                files: vec![file.clone()],
                images: vec![],
            };
            let reopened = s
                .reopen_discussion_with_prompt(intent.id, prompt.clone())
                .unwrap();
            assert_eq!(reopened.routing_note, DISCUSSION_OPEN_NOTE);
            assert_eq!(reopened.status, TicketState::DiscussionQueued);
            s.scheduler_tick().unwrap();
            let prepare_command = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| c.kind == CommandKind::PrepareWorkspace)
                .unwrap();
            assert_ne!(prepare_command.stream_id, first.stream_id);
            prepare(&s, &prepare_command);
            s.scheduler_tick().unwrap();
            let discussion = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| c.agent_spec.as_ref().is_some_and(|spec| spec.discussion))
                .unwrap();
            let spec = discussion.agent_spec.unwrap();
            assert!(spec.discussion && spec.read_only && !spec.defer_publication);
            assert!(spec.prompt.contains("Revised goal: only decide the format"));
            assert!(spec.prompt.ends_with(&prompt.prompt));
            assert_eq!(spec.user_prompt.as_deref(), Some(prompt.prompt.as_str()));
            assert_eq!(spec.files, vec![file]);
            assert_eq!(s.snapshot().unwrap().tickets.len(), 1);
        } else {
            assert!(!s.pending(runner).unwrap().iter().any(|cmd| cmd
                .agent_spec
                .as_ref()
                .is_some_and(|spec| spec.role == MERGER_ROLE)));
            assert_eq!(
                s.snapshot().unwrap().tickets[0].status,
                TicketState::WaitingAcceptance
            );
        }
    }
}

#[test]
pub(super) fn deleting_an_intent_with_an_open_question_hides_it_and_persists_the_stop_request() {
    check_stop_with_open_question(false);
}

#[test]
pub(super) fn cancelling_an_intent_with_an_open_question_keeps_it_in_the_archive() {
    check_stop_with_open_question(true);
}

pub(super) fn check_stop_with_open_question(keep_intent: bool) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("db");
    let s = Store::open_test(&db).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Delete active".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let intent = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Work".into(),
            description: "Wait for input".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let run = s.pending(runner).unwrap().pop().unwrap();
    s.acknowledge(
        runner,
        run.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: run.ownership_epoch,
        },
    )
    .unwrap();
    let snapshot = || QuestionSnapshot {
        family: false,
        ownership_epoch: run.ownership_epoch,
        questions: vec![ExternalQuestion {
            external_id: "request_form".into(),
            kind: QuestionKind::Form,
            payload: serde_json::json!({"id":"request_form","sessionID":run.session_id(),"title":"Continue?",
            "fields":[{"key":"answer","type":"string","required":true}]}),
        }],
    };
    let question = s
        .sync_questions(runner, run.id, snapshot())
        .unwrap()
        .pop()
        .unwrap();
    let request = RequestId::new();
    let revision = s.task_payload(intent.id).unwrap().revision;
    let stop = |s: &Store| {
        if keep_intent {
            s.update_ticket(
                intent.id,
                UpdateTicket {
                    request_id: request,
                    expected_revision: revision,
                    title: None,
                    description: None,
                    acceptance_criteria: None,
                    priority: None,
                    status: Some(TicketState::Cancelled),
                },
            )
        } else {
            s.delete_task(
                intent.id,
                DeleteTask {
                    request_id: request,
                },
            )
        }
    };
    assert_eq!(stop(&s).unwrap().status, TicketState::Cancelled);
    drop(s);
    let s = Store::open_test(&db).unwrap();
    assert_eq!(stop(&s).unwrap().status, TicketState::Cancelled);
    assert_eq!(s.task_payload(intent.id).is_ok(), keep_intent);
    assert!(s
        .sync_questions(runner, run.id, snapshot())
        .unwrap()
        .is_empty());
    assert!(s
        .answer_question(
            question.id,
            AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: serde_json::json!({"answer":"yes"}),
            }
        )
        .is_err());
    let control = s
        .runner_control(runner, run.id, run.ownership_epoch)
        .unwrap()
        .unwrap();
    assert_eq!(control.state, PauseState::Requested);
    assert_eq!(control.command_id, Some(run.id));
    assert_eq!(
        s.command_payload(run.id).unwrap().state,
        CommandState::Accepted,
        "Deleting must not fabricate proof that the runner stopped"
    );
}
