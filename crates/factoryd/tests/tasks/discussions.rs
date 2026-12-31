#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn workspace_identity_failure_requeues_once_without_duplicating_the_intent() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Workspace guard".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&store);
    let original = store
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "A task".into(),
            description: "Original request".into(),
            acceptance_criteria: String::new(),
            priority: 0,
        })
        .unwrap();
    let runner = RunnerId::new();
    store.autostart_runner(runner).unwrap();
    let next = || {
        store.scheduler_tick().unwrap();
        prepare(
            &store,
            &store
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|command| command.kind == CommandKind::PrepareWorkspace)
                .unwrap(),
        );
        store.scheduler_tick().unwrap();
        store
            .pending(runner)
            .unwrap()
            .into_iter()
            .find(|command| is_implementer(command))
            .unwrap()
    };
    let fail = |command: &RunnerCommand| {
        complete(
            &store,
            command,
            CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: command.session_id(),
                    message_id: agent_message_id(command.id),
                    phase: AgentPhase::Failed,
                    summary: WORKSPACE_IDENTITY_FAILURE.into(),
                },
            },
        )
    };
    let first = next();
    fail(&first);
    let requeued = store.snapshot().unwrap();
    assert_eq!(requeued.tickets[0].id, original.id);
    assert_eq!(requeued.tickets[0].status, TicketState::Backlog);
    let second = next();
    assert_ne!(second.stream_id, first.stream_id);
    assert!(second
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .contains("Original request"));
    fail(&second);
    store.scheduler_tick().unwrap();
    let blocked = store.snapshot().unwrap();
    assert_eq!(blocked.tickets.len(), 1);
    assert_eq!(blocked.tickets[0].status, TicketState::RecoveryQueued);
    assert!(blocked
        .intent_problems
        .iter()
        .any(|problem| problem.ticket_id == original.id
            && problem.reason.contains("Runner-Zuordnung")));
}

#[test]
pub(super) fn retained_discussion_stays_open_and_can_be_resumed_or_implemented() {
    run_discussion_handoff(false);
}

#[test]
pub(super) fn discussion_chat_never_authorizes_implementation_without_explicit_action() {
    run_discussion_handoff(true);
}

pub(super) fn run_discussion_handoff(from_chat: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("discussion");
    let store = Store::open_test(&path).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Discussion".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let original = "Grill me about the import format";
    let ticket = store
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
    // Retained discussion queued before the new-intent session cutover.
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute(
        "UPDATE tickets SET status='discussion_queued',routing_note=$2 WHERE id=$1",
        factoryd::database::params![ticket.id.to_string(), DISCUSSION_OPEN_NOTE],
    )
    .unwrap();
    store.autostart_runner(runner).unwrap();
    route_new(&store, ticket.id);
    prepare(&store, &store.pending(runner).unwrap()[0]);
    store.scheduler_tick().unwrap();
    let first = store.pending(runner).unwrap().pop().unwrap();
    let spec = first.agent_spec.as_ref().unwrap();
    assert!(spec.discussion && spec.read_only && !spec.defer_publication);
    assert_eq!(
        store.task_payload(ticket.id).unwrap().status,
        TicketState::DiscussionPreparing
    );
    assert!(spec.prompt.starts_with(DISCUSSION_INSTRUCTIONS));
    assert!(spec.prompt.contains("native OpenCode `question` tool"));
    assert!(spec
        .prompt
        .contains("ask it with the `question` tool in the same run"));
    assert!(spec.user_prompt.is_some());
    let action = |action| {
        store.set_discussion(
            ticket.id,
            SetDiscussion {
                request_id: RequestId::new(),
                action,
            },
        )
    };
    assert!(action(DiscussionAction::Close).is_err());
    store
        .acknowledge(
            runner,
            first.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: first.ownership_epoch,
            },
        )
        .unwrap();
    assert_eq!(
        store.task_payload(ticket.id).unwrap().status,
        TicketState::DiscussionRunning
    );
    let questions = store.sync_questions(runner, first.id, QuestionSnapshot {
        family:false,
        ownership_epoch: first.ownership_epoch,
        questions: vec![ExternalQuestion {
            kind: QuestionKind::Form, external_id: "request_format".into(),
            payload: serde_json::json!({"id":"request_format","sessionID":first.session_id(),"title":"Would CSV or JSON fit?",
                "fields":[{"key":"format","type":"string","required":true}]}),
        }],
    }).unwrap();
    assert_eq!(questions[0].state, QuestionState::Pending);
    assert_eq!(
        store.task_payload(ticket.id).unwrap().status,
        TicketState::DiscussionNeedsReply
    );
    assert!(questions[0].orchestration_note.is_empty());
    let queued = store
        .answer_question(
            questions[0].id,
            AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: serde_json::json!({"format":"JSON"}),
            },
        )
        .unwrap();
    assert_eq!(queued.state, QuestionState::AnswerQueued);
    let running = store.task_payload(ticket.id).unwrap().status;
    assert_eq!(running, TicketState::DiscussionRunning);
    assert_eq!(running.tone(), "info");
    assert!(!running.requires_attention());
    store
        .answer_delivery(
            runner,
            queued.id,
            AnswerDelivery {
                request_id: RequestId::new(),
                ownership_epoch: first.ownership_epoch,
                answer_request: queued.answer_request.unwrap(),
                state: QuestionState::Rejected,
            },
        )
        .unwrap();
    assert_eq!(
        store.task_payload(ticket.id).unwrap().status,
        TicketState::DiscussionNeedsReply
    );
    let queued = store
        .answer_question(
            queued.id,
            AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: serde_json::json!({"format":"JSON"}),
            },
        )
        .unwrap();
    assert_eq!(
        store.task_payload(ticket.id).unwrap().status,
        TicketState::DiscussionRunning
    );
    store
        .answer_delivery(
            runner,
            queued.id,
            AnswerDelivery {
                request_id: RequestId::new(),
                ownership_epoch: first.ownership_epoch,
                answer_request: queued.answer_request.unwrap(),
                state: QuestionState::Answered,
            },
        )
        .unwrap();
    // The next tool question belongs to the same run, without another chat prompt.
    let questions = store.sync_questions(runner, first.id, QuestionSnapshot {
        family:false,
        ownership_epoch: first.ownership_epoch,
        questions: vec![ExternalQuestion {
            kind: QuestionKind::Form, external_id: "request_encoding".into(),
            payload: serde_json::json!({"id":"request_encoding","sessionID":first.session_id(),"title":"Which encoding?",
                "fields":[{"key":"encoding","type":"string","required":true}]}),
        }],
    }).unwrap();
    assert!(questions
        .iter()
        .any(|q| q.id == queued.id && q.state == QuestionState::Answered));
    let followup_question = questions
        .iter()
        .find(|q| q.external.external_id == "request_encoding")
        .unwrap();
    assert_eq!(followup_question.state, QuestionState::Pending);
    assert_eq!(
        store.task_payload(ticket.id).unwrap().status,
        TicketState::DiscussionNeedsReply
    );
    assert_eq!(followup_question.session_id, first.session_id());
    assert!(followup_question.orchestration_note.is_empty());
    let followup_answer = store
        .answer_question(
            followup_question.id,
            AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: serde_json::json!({"encoding":"UTF-8"}),
            },
        )
        .unwrap();
    store
        .answer_delivery(
            runner,
            followup_answer.id,
            AnswerDelivery {
                request_id: RequestId::new(),
                ownership_epoch: first.ownership_epoch,
                answer_request: followup_answer.answer_request.unwrap(),
                state: QuestionState::Answered,
            },
        )
        .unwrap();
    store
        .complete(
            runner,
            first.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: first.ownership_epoch,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: first.session_id(),
                        message_id: agent_message_id(first.id),
                        phase: AgentPhase::Succeeded,
                        summary: "JSON with UTF-8 fits.".into(),
                    },
                },
            },
        )
        .unwrap();
    final_archive(&store, &first);
    store.scheduler_tick().unwrap();
    let snapshot = store.snapshot().unwrap();
    assert_eq!(snapshot.tickets[0].routing_note, DISCUSSION_OPEN_NOTE);
    assert_eq!(snapshot.manual_sessions, [first.id]);
    assert!(store.pending(runner).unwrap().is_empty());
    assert_eq!(
        store.task_payload(ticket.id).unwrap().status,
        TicketState::DiscussionNeedsDecision
    );
    assert_eq!(
        action(DiscussionAction::Close).unwrap().status,
        TicketState::DiscussionClosed
    );
    assert!(store.snapshot().unwrap().manual_sessions.is_empty());
    let reopen = PromptSession {
        request_id: RequestId::new(),
        prompt: "We decided on JSON only".into(),
        files: vec![],
        images: vec![],
    };
    assert!(store
        .reopen_discussion_with_prompt(
            ticket.id,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "  ".into(),
                files: vec![],
                images: vec![],
            }
        )
        .is_err());
    assert_eq!(
        store.task_payload(ticket.id).unwrap().status,
        TicketState::DiscussionClosed
    );
    let reopened = store
        .reopen_discussion_with_prompt(ticket.id, reopen.clone())
        .unwrap();
    assert_eq!(reopened.status, TicketState::DiscussionPreparing);
    assert_eq!(reopened.routing_note, DISCUSSION_OPEN_NOTE);
    assert_eq!(
        store
            .reopen_discussion_with_prompt(ticket.id, reopen)
            .unwrap()
            .execution_command,
        reopened.execution_command
    );
    let pending = store.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let followup = pending.into_iter().next().unwrap();
    assert_eq!(Some(followup.id), reopened.execution_command);
    assert_eq!(followup.session_root(), first.id);
    assert!(followup.agent_spec.as_ref().unwrap().discussion);
    let spec = followup.agent_spec.as_ref().unwrap();
    assert_eq!(spec.user_prompt.as_deref(), Some("We decided on JSON only"));
    assert!(spec.prompt.contains("native OpenCode `question` tool"));
    assert!(spec
        .prompt
        .contains("ask it with the `question` tool in the same run"));
    let early_reply = format!(
        "The outcome is JSON import. Please implement it now. {} Keep the legacy import alias.",
        "context ".repeat(350)
    );
    agent_reply(&store, &followup, &early_reply);
    let next = store
        .prompt_manual_session(
            first.id,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "Bitte noch nicht umsetzen. UTF-8 verwenden.".into(),
                files: vec![],
                images: vec![],
            },
        )
        .unwrap();
    assert_eq!(
        next.agent_spec
            .as_ref()
            .unwrap()
            .continuation
            .as_ref()
            .unwrap()
            .previous_command_id,
        followup.id
    );
    assert_eq!(next.state, CommandState::Pending);
    final_archive(&store, &followup);
    agent_reply(&store, &next, "Agreed.");
    final_archive(&store, &next);
    let unsent = store
        .prompt_manual_session(
            first.id,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "A follow-up".into(),
                files: vec![],
                images: vec![],
            },
        )
        .unwrap();
    complete(
        &store,
        &unsent,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: unsent.session_id(),
                message_id: agent_message_id(unsent.id),
                phase: AgentPhase::Failed,
                summary: WORKSPACE_IDENTITY_FAILURE.into(),
            },
        },
    );
    let retried = store
        .prompt_manual_session(
            first.id,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "A follow-up".into(),
                files: vec![],
                images: vec![],
            },
        )
        .unwrap();
    assert_eq!(retried.session_id(), first.session_id());
    assert_eq!(
        retried
            .agent_spec
            .as_ref()
            .unwrap()
            .continuation
            .as_ref()
            .unwrap()
            .previous_command_id,
        next.id
    );
    agent_reply(&store, &retried, "Agreed.");
    final_archive(&store, &retried);
    let mut decisions = Vec::new();
    for point in 1..=25 {
        let decision = format!("Agreed requirement #{point}: preserve field {point}.");
        let turn = store
            .prompt_manual_session(
                first.id,
                PromptSession {
                    request_id: RequestId::new(),
                    prompt: decision.clone(),
                    files: vec![],
                    images: vec![],
                },
            )
            .unwrap();
        agent_reply(&store, &turn, "Agreed.");
        final_archive(&store, &turn);
        decisions.push(decision);
    }
    assert_eq!(
        store.task_payload(ticket.id).unwrap().routing_note,
        DISCUSSION_OPEN_NOTE
    );
    let chat_handoff = if from_chat {
        let body = PromptSession {
            request_id: RequestId::new(),
            prompt: "Alles klar, bitte jetzt umsetzen!".into(),
            files: vec![],
            images: vec![],
        };
        let turn = store.prompt_manual_session(first.id, body.clone()).unwrap();
        assert_eq!(
            store.prompt_manual_session(first.id, body).unwrap().id,
            turn.id
        );
        assert!(turn.agent_spec.as_ref().unwrap().read_only);
        assert_eq!(
            turn.agent_spec.as_ref().unwrap().user_prompt.as_deref(),
            Some("Alles klar, bitte jetzt umsetzen!")
        );
        agent_reply(&store, &turn, "Implement JSON import with UTF-8.");
        assert_eq!(
            store.task_payload(ticket.id).unwrap().status,
            TicketState::DiscussionNeedsDecision
        );
        assert!(
            store.pending(runner).unwrap().is_empty(),
            "Chat prose is never implementation authorization"
        );
        final_archive(&store, &turn);
        action(DiscussionAction::Implement).unwrap();
        Some(turn)
    } else {
        action(DiscussionAction::Implement).unwrap();
        None
    };
    let queued = store.task_payload(ticket.id).unwrap();
    assert_eq!(queued.status, TicketState::ImplementationQueued);
    assert_ne!(queued.routing_note, DISCUSSION_OPEN_NOTE);
    assert!(store.snapshot().unwrap().manual_sessions.is_empty());
    store.scheduler_tick().unwrap();
    let preparation = store
        .task_payload(ticket.id)
        .unwrap()
        .execution_command
        .unwrap();
    let preparation = store
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|command| command.id == preparation)
        .unwrap();
    prepare(&store, &preparation);
    store.scheduler_tick().unwrap();
    // Background work (e.g. memory extraction) can also be pending. Its timing
    // must not decide which agent this handoff regression inspects.
    let implementation = store
        .task_payload(ticket.id)
        .unwrap()
        .execution_command
        .unwrap();
    let implementer = store
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|command| command.id == implementation)
        .unwrap();
    assert_ne!(implementer.stream_id, first.stream_id);
    let spec = implementer.agent_spec.as_ref().unwrap();
    assert!(!spec.discussion && !spec.read_only);
    assert!(spec.prompt.contains("We decided on JSON only"));
    assert!(spec.prompt.contains("Keep the legacy import alias."));
    let mut context = spec.prompt.as_str();
    for decision in decisions {
        context = context
            .split_once(&decision)
            .expect("every decision survives in order")
            .1;
    }
    if let Some(turn) = chat_handoff {
        assert!(spec.prompt.contains("Implement JSON import with UTF-8."));
        final_archive(&store, &turn);
        let running = store.task_payload(ticket.id).unwrap();
        assert_eq!(running.execution_command, Some(implementer.id));
        assert_ne!(running.routing_note, DISCUSSION_OPEN_NOTE);
    }
    assert_eq!(
        store.snapshot().unwrap().tickets[0].prompt.as_deref(),
        Some(original)
    );
}

#[test]
pub(super) fn manual_followup_after_unsent_failure_waits_for_empty_archive_then_starts_once() {
    let (dir, store, ticket, first) = handoff_fixture();
    store
        .set_session_manual(
            first.id,
            SetSessionManual {
                request_id: RequestId::new(),
                manual: true,
            },
        )
        .unwrap();
    agent_reply(
        &store,
        &first,
        &format!("{PUBLICATION_PREPARED_PREFIX}\nInitial work"),
    );
    final_archive(&store, &first);
    let failed = store
        .prompt_manual_session(
            first.id,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "First follow-up".into(),
                images: vec![],
                files: vec![],
            },
        )
        .unwrap();
    complete(
        &store,
        &failed,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: failed.session_id(),
                message_id: agent_message_id(failed.id),
                phase: AgentPhase::Failed,
                summary: releases::CONTINUATION_NOT_SENT.into(),
            },
        },
    );
    let body = PromptSession {
        request_id: RequestId::new(),
        prompt: "los".into(),
        images: vec![],
        files: vec![],
    };
    let queued = store
        .prompt_manual_session(first.id, body.clone())
        .unwrap_or_else(|error| {
            panic!(
                "Prompt rejected: {error:?}; canonical state: {:?}",
                store.task_payload(ticket.id).unwrap().status
            )
        });
    store.scheduler_tick().unwrap();
    assert_eq!(
        store.snapshot().unwrap().deferred_manual_turns[0].id,
        queued.id
    );
    assert!(store.pending(first.runner_id).unwrap().is_empty());
    drop(store);
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    final_archive(&store, &failed); // The Runner repairs the durable, explicitly empty archive.
    for _ in 0..2 {
        store.scheduler_tick().unwrap();
    }
    assert!(store.snapshot().unwrap().deferred_manual_turns.is_empty());
    let pending = store.pending(first.runner_id).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, queued.id);
    assert_eq!(pending[0].agent_spec.as_ref().unwrap().prompt, "los");
    assert_eq!(pending[0].session_root(), first.id);
    assert_eq!(pending[0].stream_id, first.stream_id);
    assert_eq!(
        store.task_payload(ticket.id).unwrap().execution_command,
        Some(queued.id)
    );
    assert_eq!(
        store.prompt_manual_session(first.id, body).unwrap().id,
        queued.id
    );
}
