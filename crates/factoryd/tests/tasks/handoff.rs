use super::*;

#[test]
pub(super) fn recovery_only_turn_returns_to_review_but_an_interview_stays_manual() {
    for prompt in ["continue", "interviewe mich weiter"] {
        let (dir, s, ticket, first) = handoff_fixture();
        handoff_start(&s, &first);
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
            &format!("{PUBLICATION_PREPARED_PREFIX}\nInitial work"),
        );
        final_archive(&s, &first);
        let next = s
            .prompt_manual_session(
                first.id,
                PromptSession {
                    request_id: RequestId::new(),
                    prompt: prompt.into(),
                    images: vec![],
                    files: vec![],
                },
            )
            .unwrap_or_else(|error| {
                panic!(
                    "Prompt rejected: {error:?}; canonical state: {:?}",
                    s.task_payload(ticket.id).unwrap().status
                )
            });
        handoff_start(&s, &next);
        agent_reply(
            &s,
            &next,
            &format!("{PUBLICATION_PREPARED_PREFIX}\nWork retained"),
        );
        s.scheduler_tick().unwrap();
        assert!(
            s.snapshot().unwrap().manual_sessions.contains(&first.id),
            "Final archive required"
        );
        final_archive(&s, &next);
        drop(s);
        let s = Store::open_test(&dir.path().join("db")).unwrap();
        s.scheduler_tick().unwrap();
        let automatic = prompt == "continue";
        assert_eq!(
            s.snapshot().unwrap().manual_sessions.contains(&first.id),
            !automatic
        );
        assert_eq!(
            s.task_payload(ticket.id).unwrap().status,
            if automatic {
                TicketState::ValidationQueued
            } else {
                TicketState::ManualHeld
            }
        );
        s.scheduler_tick().unwrap();
        assert_eq!(
            s.snapshot().unwrap().manual_sessions.contains(&first.id),
            !automatic
        );
    }
}

#[test]
pub(super) fn between_prompt_does_not_deadlock_the_handoff_or_create_a_human_question() {
    let (_dir, s, ticket, command) = handoff_fixture();
    handoff_start(&s, &command);
    let continuation = s
        .prompt_manual_session(
            command.id,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "Please also update the tabs".into(),
                images: vec![],
                files: vec![],
            },
        )
        .unwrap();
    assert!(s
        .snapshot()
        .unwrap()
        .deferred_manual_turns
        .iter()
        .any(|c| c.id == continuation.id));
    let q = s
        .sync_questions(
            command.runner_id,
            command.id,
            handoff_question(&command, "handoff_between"),
        )
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(
        q.answer.as_ref().unwrap()["decision"],
        "once",
        "A between-prompt must not cause a rejection loop"
    );
    assert_ne!(
        s.task_payload(ticket.id).unwrap().status,
        TicketState::ImplementationNeedsReply
    );
    handoff_ack(&s, &command, &q);
    agent_reply(
        &s,
        &command,
        &format!("{PUBLICATION_PREPARED_PREFIX}\nInitial work"),
    );
    assert_eq!(
        s.task_payload(ticket.id).unwrap().status,
        TicketState::ImplementationStarting,
        "The queued follow-up takes precedence over review"
    );
    final_archive(&s, &command);
    s.scheduler_tick().unwrap();
    assert_eq!(
        s.task_payload(ticket.id).unwrap().execution_command,
        Some(continuation.id)
    );
    assert!(s
        .pending(command.runner_id)
        .unwrap()
        .iter()
        .all(|c| c.agent_spec.as_ref().is_none_or(|a| a.role != "reviewer")));
    handoff_start(&s, &continuation);
    let q = s
        .sync_questions(
            command.runner_id,
            continuation.id,
            handoff_question(&continuation, "handoff_after_between"),
        )
        .unwrap()
        .pop()
        .unwrap();
    handoff_ack(&s, &continuation, &q);
    agent_reply(
        &s,
        &continuation,
        &format!("{PUBLICATION_PREPARED_PREFIX}\nTabs updated"),
    );
    final_archive(&s, &continuation);
    s.scheduler_tick().unwrap();
    assert_eq!(
        s.task_payload(ticket.id).unwrap().status,
        TicketState::ValidationQueued
    );
}

#[test]
pub(super) fn agent_handoff_releases_the_secured_snapshot_without_waiting_for_archive_upload() {
    for manual in [false, true] {
        let (dir, s, ticket, first) = handoff_fixture();
        let command = if manual {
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
                &format!("{PUBLICATION_PREPARED_PREFIX}\nInitial work"),
            );
            final_archive(&s, &first);
            s.prompt_manual_session(
                first.id,
                PromptSession {
                    request_id: RequestId::new(),
                    prompt: "Commit, then hand over to the Factory".into(),
                    images: vec![],
                    files: vec![],
                },
            )
            .unwrap()
        } else {
            first.clone()
        };
        assert!(agent_can_handoff(&command));
        handoff_start(&s, &command);
        let input = handoff_question(&command, "handoff_one");
        let question = s
            .sync_questions(command.runner_id, command.id, input.clone())
            .unwrap()
            .pop()
            .unwrap();
        let replay = s
            .sync_questions(command.runner_id, command.id, input.clone())
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(replay.id, question.id);
        assert_eq!(
            s.events(0, 500)
                .unwrap()
                .events
                .iter()
                .filter(|e| e.kind == "session.handoff_requested")
                .count(),
            1
        );
        assert!(s
            .sync_questions(RunnerId::new(), command.id, input.clone())
            .is_err());
        let mut stale = input.clone();
        stale.ownership_epoch += 1;
        assert!(s
            .sync_questions(command.runner_id, command.id, stale)
            .is_err());
        s.scheduler_tick().unwrap();
        assert_eq!(
            s.task_payload(ticket.id).unwrap().status,
            TicketState::InProgress
        );
        handoff_ack(&s, &command, &question);
        drop(s);
        let s = Store::open_test(&dir.path().join("db")).unwrap();
        assert_eq!(s.snapshot().unwrap().manual_sessions, [first.id]);
        agent_reply(
            &s,
            &command,
            &format!("{PUBLICATION_PREPARED_PREFIX}\nCommitted and tested"),
        );
        s.scheduler_tick().unwrap();
        assert_eq!(
            s.task_payload(ticket.id).unwrap().status,
            TicketState::ValidationQueued,
            "The secured snapshot releases Review before remote archive delivery"
        );
        assert!(s.snapshot().unwrap().manual_sessions.is_empty());
        for prep in s
            .pending(command.runner_id)
            .unwrap()
            .iter()
            .filter(|c| c.kind == CommandKind::PrepareWorkspace)
        {
            prepare(&s, prep);
        }
        s.scheduler_tick().unwrap();
        let pending = s.pending(command.runner_id).unwrap();
        let reviews: Vec<_> = pending
            .iter()
            .filter(|c| {
                c.agent_spec.as_ref().is_some_and(|spec| {
                    spec.role == "reviewer" && spec.review_source == Some(command.id)
                })
            })
            .collect();
        assert_eq!(reviews.len(), 1);
        let reviewer = reviews[0];
        handoff_start(&s, reviewer);
        assert_eq!(
            s.task_payload(ticket.id).unwrap().status,
            TicketState::Validating
        );
        final_archive(&s, &command);
        s.scheduler_tick().unwrap();
        assert_eq!(
            s.task_payload(ticket.id).unwrap().status,
            TicketState::Validating
        );
        assert!(pending.iter().all(|c| c
            .agent_spec
            .as_ref()
            .is_none_or(|spec| spec.role != MERGER_ROLE)));
        assert!(
            s.sync_questions(command.runner_id, command.id, input)
                .is_err(),
            "Completed calls cannot replay a handoff"
        );
        agent_reply(
            &s,
            reviewer,
            r#"{"action":"rework","problem":"Required step missing.","evidence":"Only the initial change is present.","followup":"Implement the remaining step."}"#,
        );
        assert_eq!(
            s.task_payload(ticket.id).unwrap().status,
            TicketState::ValidationFinalizing
        );
        final_archive(&s, reviewer);
        s.scheduler_tick().unwrap();
        assert!(s
            .events(0, 500)
            .unwrap()
            .events
            .iter()
            .any(|event| event.kind == "validation.rework_queued"
                && event.aggregate_id == ticket.id.to_string()));
    }
}

#[test]
pub(super) fn newer_input_supersedes_a_handoff_and_missing_snapshot_or_receipt_is_actionable() {
    for outcome in [
        "new_input",
        "missing_snapshot",
        "missing_receipt",
        "failed_turn",
    ] {
        let (_dir, s, ticket, command) = handoff_fixture();
        handoff_start(&s, &command);
        let question = s
            .sync_questions(
                command.runner_id,
                command.id,
                handoff_question(&command, "handoff_one"),
            )
            .unwrap()
            .pop()
            .unwrap();
        if outcome != "missing_receipt" {
            handoff_ack(&s, &command, &question);
        }
        if outcome == "new_input" {
            s.queue_session_prompt(
                command.id,
                PromptSession {
                    request_id: RequestId::new(),
                    prompt: "Wait, first change the implementation".into(),
                    images: vec![],
                    files: vec![],
                },
                &[command.runner_id],
            )
            .unwrap();
            let queued = s
                .poll_session_prompt_queue(
                    command.runner_id,
                    command.id,
                    SessionPromptQueuePoll {
                        ownership_epoch: command.ownership_epoch,
                        after: 0,
                        seal: false,
                    },
                )
                .unwrap()
                .unwrap();
            s.poll_session_prompt_queue(
                command.runner_id,
                command.id,
                SessionPromptQueuePoll {
                    ownership_epoch: command.ownership_epoch,
                    after: queued.sequence,
                    seal: true,
                },
            )
            .unwrap();
        }
        if outcome == "failed_turn" {
            complete(
                &s,
                &command,
                CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: command.session_id(),
                        message_id: agent_message_id(command.id),
                        phase: AgentPhase::Failed,
                        summary: "Tests failed".into(),
                    },
                },
            );
        } else {
            let report = if outcome == "missing_snapshot" {
                "No review snapshot"
            } else {
                PUBLICATION_PREPARED_PREFIX
            };
            agent_reply(&s, &command, report);
        }
        final_archive(&s, &command);
        s.scheduler_tick().unwrap();
        let current = s.task_payload(ticket.id).unwrap();
        if outcome == "new_input" {
            assert_eq!(current.status, TicketState::ManualHeld);
            assert!(!current.routing_note.contains("Übergabe angefordert"));
        } else if outcome == "missing_receipt" {
            assert_eq!(current.status, TicketState::HandoffPending);
        } else {
            assert_eq!(current.status, TicketState::HandoffBlocked);
            assert!(
                current.routing_note.contains(if outcome == "failed_turn" {
                    "Jetzt implementieren"
                } else {
                    "Session fortsetzen"
                }),
                "{}",
                current.routing_note
            );
            assert!(s
                .desktop_snapshot()
                .unwrap()
                .intent_problems
                .iter()
                .any(|p| p.ticket_id == ticket.id));
        }
        assert!(!s.snapshot().unwrap().manual_sessions.is_empty());
        assert!(s.pending(command.runner_id).unwrap().iter().all(|c| c
            .agent_spec
            .as_ref()
            .is_none_or(|spec| spec.role != "reviewer")));
        if outcome == "failed_turn" {
            let retry = s
                .run_intent_action(
                    ticket.id,
                    RunIntentAction {
                        request_id: RequestId::new(),
                        expected_revision: current.revision,
                        action: IntentAction::Implement,
                    },
                    None,
                )
                .unwrap();
            assert_eq!(
                retry.status,
                TicketState::ImplementationQueued,
                "The suggested recovery action must actually work"
            );
        }
    }
}

#[test]
pub(super) fn agent_handoff_rejects_foreign_targets_and_cannot_be_overridden_as_a_permission_grant()
{
    let (_dir, s, _ticket, command) = handoff_fixture();
    handoff_start(&s, &command);
    let mut input = handoff_question(&command, "forged_handoff");
    input.questions[0].payload["metadata"]["factory_handoff"] =
        serde_json::json!({"intent_id":TicketId::new()});
    let q = s
        .sync_questions(command.runner_id, command.id, input)
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(q.answer.as_ref().unwrap()["decision"], "reject");
    assert!(s.snapshot().unwrap().manual_sessions.is_empty());
    s.answer_delivery(
        command.runner_id,
        q.id,
        AnswerDelivery {
            request_id: RequestId::new(),
            ownership_epoch: command.ownership_epoch,
            answer_request: q.answer_request.unwrap(),
            state: QuestionState::Rejected,
        },
    )
    .unwrap();
    assert!(s
        .answer_question(
            q.id,
            AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: serde_json::json!({"decision":"always"})
            }
        )
        .is_err());
}

#[test]
pub(super) fn agent_handoff_is_not_available_to_other_roles_read_only_or_legacy_commands() {
    for mode in [
        "legacy",
        "reviewer",
        "merger",
        "direct",
        "discussion",
        "read_only",
    ] {
        let (dir, s, _ticket, mut command) = handoff_fixture();
        let spec = command.agent_spec.as_mut().unwrap();
        match mode {
            "legacy" => {
                spec.factory_handoff = false;
            }
            "discussion" => {
                spec.discussion = true;
            }
            "read_only" => {
                spec.read_only = true;
            }
            role => {
                spec.role = role.into();
            }
        }
        if mode == "legacy" {
            let wire = serde_json::to_value(&command).unwrap();
            assert!(wire["agent_spec"].get("factory_handoff").is_none());
            command = serde_json::from_value(wire).unwrap();
            assert!(!command.agent_spec.as_ref().unwrap().factory_handoff);
        }
        let db = factoryd::database::Connection::open_test(&dir.path().join("db")).unwrap();
        let spec = command.agent_spec.as_ref().unwrap();
        db.execute("UPDATE command_agents SET factory_handoff=$1,discussion=$2,read_only=$3,role=$4 WHERE command_id=$5",
            factoryd::database::params![spec.factory_handoff,spec.discussion,spec.read_only,spec.role,command.id.to_string()]).unwrap();
        handoff_start(&s, &command);
        let q = s
            .sync_questions(
                command.runner_id,
                command.id,
                handoff_question(&command, "wrong_role"),
            )
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(q.answer.as_ref().unwrap()["decision"], "reject", "{mode}");
        assert!(s.snapshot().unwrap().manual_sessions.is_empty(), "{mode}");
    }
}
