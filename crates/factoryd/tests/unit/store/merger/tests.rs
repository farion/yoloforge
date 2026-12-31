use super::*;
use factory_protocol::models::{
    FactoryModelSettings, ModelAccess, ModelSelection, RoleModels, SetFactoryModels,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum MergerBlock {
    OldPreflight,
    Uncommitted,
    TargetOverlap,
}

#[test]
fn conflict_enqueues_once_with_merger_model_but_dirty_target_does_not() {
    check_merger_recovery(true, MergerBlock::OldPreflight);
}

#[test]
fn unsuccessful_merger_recovery_does_not_queue_again() {
    check_merger_recovery(false, MergerBlock::OldPreflight);
}

#[test]
fn unpublished_merger_gets_one_recovery_run() {
    check_merger_recovery(true, MergerBlock::Uncommitted);
}

#[test]
fn committed_merger_with_overlapping_target_edits_is_not_rerun() {
    check_merger_recovery(false, MergerBlock::TargetOverlap);
}

fn check_merger_recovery(success: bool, block: MergerBlock) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("factory.db")).unwrap();
    let runner = RunnerId::new();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: "Merger test".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let selection = |name: &str| ModelSelection {
        access_id: format!("factory-{name}"),
        model_id: name.into(),
    };
    store
        .set_factory_models(SetFactoryModels {
            request_id: RequestId::new(),
            settings: FactoryModelSettings {
                reasoning: Default::default(),
                revision: Revision(0),
                default_model: Some(selection("worker")),
                roles: RoleModels {
                    merger: Some(selection("merge")),
                    ..Default::default()
                },
                accesses: ["worker", "merge"]
                    .into_iter()
                    .map(|name| ModelAccess {
                        details: Default::default(),
                        id: format!("factory-{name}"),
                        name: name.into(),
                        models: vec![name.into()],
                        transports: Default::default(),
                    })
                    .collect(),
            },
        })
        .unwrap();
    let mut sources = Vec::new();
    for reason in [PUBLICATION_BLOCKED_PREFIX, PUBLICATION_CONFLICT_PREFIX] {
        let mut ticket = store
            .submit_task(SubmitTask {
                runner_selection: None,
                include_project_knowledge: Some(false),
                grill_me: None,
                task: SaveTask {
                    request_id: RequestId::new(),
                    id: None,
                    expected_revision: Revision(0),
                    project_id: project.id,
                    requested_session: None,
                    prompt: "Implement change".into(),
                    images: vec![],
                },
                draft: false,
                edit_token: None,
                files: vec![],
            })
            .unwrap();
        let owner = store
            .create_stream(CreateStream {
                request_id: RequestId::new(),
                project_id: project.id,
                goal: "Work".into(),
                runner_id: runner,
                ticket_ids: vec![ticket.id],
            })
            .unwrap();
        let enqueue = |revision, kind, prompt| {
            store
                .enqueue(
                    owner.id,
                    EnqueueCommand {
                        request_id: RequestId::new(),
                        expected_revision: revision,
                        kind,
                        prompt,
                    },
                )
                .unwrap()
        };
        let finish = |cmd: &RunnerCommand, result| {
            store
                .acknowledge(
                    runner,
                    cmd.id,
                    AckCommand {
                        request_id: RequestId::new(),
                        ownership_epoch: 1,
                    },
                )
                .unwrap();
            if cmd.kind == CommandKind::RunAgent {
                store
                    .report_archive(
                        runner,
                        cmd.id,
                        ReportArchive {
                            ownership_epoch: 1,
                            batch: ArchiveBatch {
                                session_id: cmd.session_id(),
                                revision: 1,
                                captured_unix_ms: 1,
                                final_scan_complete: true,
                                messages: vec![],
                            },
                        },
                    )
                    .unwrap();
            }
            store
                .complete(
                    runner,
                    cmd.id,
                    CommandResult {
                        request_id: RequestId::new(),
                        ownership_epoch: 1,
                        result,
                    },
                )
                .unwrap()
        };
        let prepare = enqueue(owner.revision, CommandKind::PrepareWorkspace, None);
        finish(
            &prepare,
            CommandOutput::Workspace {
                workspace: Workspace {
                    branch: owner.branch.clone(),
                    path: format!("/work/{}", owner.id),
                    base_commit: "a".repeat(40),
                },
            },
        );
        let revision = store
            .snapshot()
            .unwrap()
            .streams
            .iter()
            .find(|s| s.id == owner.id)
            .unwrap()
            .revision;
        let work = enqueue(revision, CommandKind::RunAgent, Some("Work".into()));
        ticket.execution_command = Some(work.id);
        store
            .0
            .get()
            .unwrap()
            .execute(
                "UPDATE tickets SET execution_command=$1 WHERE id=$2",
                params![work.id.to_string(), ticket.id.to_string()],
            )
            .unwrap();
        finish(
            &work,
            CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: work.session_id(),
                    message_id: agent_message_id(work.id),
                    phase: AgentPhase::Succeeded,
                    summary: format!("{reason}\nOriginal result retained"),
                },
            },
        );
        sources.push((ticket.id, work));
    }
    store.merger_tick().unwrap();
    store.merger_tick().unwrap();
    let pending = store.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let merge = &pending[0];
    {
        let mut db = store.0.get().unwrap();
        let tx = db.transaction().unwrap();
        let other = super::super::work::stream(&tx, sources[0].1.stream_id).unwrap();
        assert_ne!(other.id, merge.stream_id);
        let second = Store::enqueue_with_pins(
            &tx,
            other.id,
            &EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: other.revision,
                kind: CommandKind::RunAgent,
                prompt: Some(format!("{DIRECT_MERGE_PREFIX}{}", sources[0].1.id)),
            },
            None,
            MERGER_ROLE,
            None,
            Some((&Default::default(), &McpProfile::default())),
            None,
            true,
            None,
        );
        assert!(matches!(second, Err(StoreError::WorkConflict)));
    }
    let spec = merge.agent_spec.as_ref().unwrap();
    assert_eq!(spec.role, MERGER_ROLE);
    assert_eq!(spec.profile.provider_id, "factory-merge");
    assert!(!spec.read_only);
    assert!(spec
        .prompt
        .starts_with(&format!("{MERGE_PARENT_PREFIX}{}", sources[1].1.id)));
    assert!(spec.prompt.lines().any(|line| line == MERGER_POLICY_MARKER));
    assert!(spec
        .prompt
        .contains("Treat the pinned target as the current authoritative baseline"));
    assert!(spec
        .prompt
        .contains("use the question tool and wait for the answer"));
    assert_eq!(
        store.task_payload(sources[0].0).unwrap().status,
        TicketState::RecoveryQueued
    );
    let blocked = store.task_payload(sources[0].0).unwrap();
    let problems = store.desktop_snapshot().unwrap().intent_problems;
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].ticket_id, blocked.id);
    let mut confirmation = ReconcilePublication {
        request_id: RequestId::new(),
        expected_revision: blocked.revision,
        command_id: sources[0].1.id,
        base_branch: "wrong-branch".into(),
        integrated_snapshot: "b".repeat(40),
        target_commit: "c".repeat(40),
    };
    assert!(store
        .reconcile_publication(blocked.id, confirmation.clone())
        .is_err());
    confirmation.request_id = RequestId::new();
    confirmation.base_branch = "main".into();
    assert!(
        store
            .reconcile_publication(blocked.id, confirmation)
            .is_err(),
        "A caller-supplied commit is not a registered target-main receipt"
    );
    let snapshot = store.snapshot().unwrap();
    assert_eq!(snapshot.intent_problems[0].ticket_id, blocked.id);
    let reconciled = snapshot
        .commands
        .iter()
        .find(|c| c.id == sources[0].1.id)
        .unwrap();
    assert!(command_publication_blocked(reconciled));
    assert!(command_publication_unconfirmed(reconciled));
    store
        .update_ticket(
            blocked.id,
            UpdateTicket {
                request_id: RequestId::new(),
                expected_revision: blocked.revision,
                title: None,
                description: None,
                acceptance_criteria: None,
                priority: None,
                status: Some(TicketState::Cancelled),
            },
        )
        .unwrap();
    assert_eq!(
        store.task_payload(sources[1].0).unwrap().execution_command,
        Some(merge.id)
    );
    // Fill the only regular session slot on a different stream.
    let mut occupant = sources[0].1.clone();
    occupant.id = CommandId::new();
    occupant.state = CommandState::Accepted;
    {
        let mut db = store.0.get().unwrap();
        let tx = db.transaction().unwrap();
        super::command_storage::insert(&tx, &occupant).unwrap();
        tx.execute(
            "UPDATE projects SET max_sessions=1 WHERE id=$1",
            [project.id.to_string()],
        )
        .unwrap();
        tx.commit().unwrap();
    }
    store
        .acknowledge(
            runner,
            merge.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: merge.ownership_epoch,
            },
        )
        .unwrap();
    store
        .0
        .get()
        .unwrap()
        .execute(
            "DELETE FROM commands WHERE id=$1",
            [occupant.id.to_string()],
        )
        .unwrap();
    if block != MergerBlock::OldPreflight {
        store
            .report_archive(
                runner,
                merge.id,
                ReportArchive {
                    ownership_epoch: merge.ownership_epoch,
                    batch: ArchiveBatch {
                        session_id: merge.session_id(),
                        revision: 1,
                        captured_unix_ms: 1,
                        final_scan_complete: true,
                        messages: vec![],
                    },
                },
            )
            .unwrap();
    }
    store
        .complete(
            runner,
            merge.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: merge.ownership_epoch,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: merge.session_id(),
                        message_id: agent_message_id(merge.id),
                        phase: if block == MergerBlock::OldPreflight { AgentPhase::Failed } else { AgentPhase::Succeeded },
                        summary: match block {
                            MergerBlock::OldPreflight => "Merger konnte nicht starten: Projektordner enthaelt eigene Aenderungen; nichts ueberschrieben".into(),
                            MergerBlock::Uncommitted => format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: {MERGER_UNCOMMITTED_RESULT}\n\nAgentenergebnis:\nMerge paused."),
                            MergerBlock::TargetOverlap => format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: Lokale Aenderungen ueberschneiden sich\n\nAgentenergebnis:\nResolution committed."),
                        },
                    },
                },
            },
        )
        .unwrap();
    assert_eq!(
        store.task_payload(sources[1].0).unwrap().status,
        TicketState::RecoveryQueued
    );
    store.merger_tick().unwrap();
    store.merger_tick().unwrap();
    let pending = store.pending(runner).unwrap();
    if block == MergerBlock::TargetOverlap {
        assert!(pending.is_empty());
        assert_eq!(
            store.task_payload(sources[1].0).unwrap().execution_command,
            Some(merge.id)
        );
        return;
    }
    assert_eq!(pending.len(), 1);
    let retry = &pending[0];
    assert_ne!(retry.id, merge.id);
    assert_eq!(retry.workspace_spec, merge.workspace_spec);
    assert!(is_merger_recovery(retry));
    assert!(retry
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .starts_with(&format!("{MERGE_PARENT_PREFIX}{}", sources[1].1.id)));
    assert_eq!(
        store.task_payload(sources[1].0).unwrap().execution_command,
        Some(retry.id)
    );
    assert!(store
        .require_merger_support(runner, retry.id, retry.ownership_epoch, true, false, true)
        .is_err());
    store
        .acknowledge(
            runner,
            retry.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: retry.ownership_epoch,
            },
        )
        .unwrap();
    store.complete(runner, retry.id, CommandResult {
        request_id: RequestId::new(), ownership_epoch: retry.ownership_epoch,
        result: CommandOutput::Agent { agent: AgentProgress {
            session_id: retry.session_id(), message_id: agent_message_id(retry.id),
            phase: if success { AgentPhase::Succeeded } else { AgentPhase::Failed },
            summary: if success { format!("{PUBLICATION_CONFIRMED_PREFIX}\nPublished") }
                else { "Merger konnte nicht starten: Projektordner enthaelt eigene Aenderungen; nichts ueberschrieben".into() },
        }},
    }).unwrap();
    assert_eq!(
        store.task_payload(sources[1].0).unwrap().status,
        if success {
            TicketState::TargetMainPending
        } else {
            TicketState::RecoveryQueued
        }
    );
    store.merger_tick().unwrap();
    assert!(store.pending(runner).unwrap().is_empty());
    if !success {
        let blocked = store.task_payload(sources[1].0).unwrap();
        assert!(
            store
                .update_ticket(
                    blocked.id,
                    UpdateTicket {
                        request_id: RequestId::new(),
                        expected_revision: blocked.revision,
                        title: None,
                        description: None,
                        acceptance_criteria: None,
                        priority: None,
                        status: Some(TicketState::Done),
                    }
                )
                .is_err(),
            "Public updates cannot manufacture completion"
        );
        let done = store
            .update_ticket(
                blocked.id,
                UpdateTicket {
                    request_id: RequestId::new(),
                    expected_revision: blocked.revision,
                    title: None,
                    description: None,
                    acceptance_criteria: None,
                    priority: None,
                    status: Some(TicketState::Cancelled),
                },
            )
            .unwrap();
        assert_eq!(done.status, TicketState::Cancelled);
        assert_eq!(done.execution_command, Some(retry.id));
        assert_eq!(
            store
                .snapshot()
                .unwrap()
                .commands
                .iter()
                .find(|c| c.id == retry.id)
                .unwrap()
                .state,
            CommandState::Failed
        );
        store.merger_tick().unwrap();
        assert!(store.pending(runner).unwrap().is_empty());

        let source = &sources[1].1;
        let mut earlier = store
            .create_ticket(CreateTicket {
                request_id: RequestId::new(),
                project_id: project.id,
                title: "Earlier conflict".into(),
                description: "Keep this prompt".into(),
                acceptance_criteria: String::new(),
                priority: 1,
            })
            .unwrap();
        let relink = |ticket: &mut Ticket, status| {
            let mut db = store.0.get().unwrap();
            let tx = db.transaction().unwrap();
            let mut stream = super::super::work::stream(&tx, source.stream_id).unwrap();
            if !stream.ticket_ids.contains(&ticket.id) {
                stream.ticket_ids.push(ticket.id);
                tx.execute(
                    "INSERT INTO stream_tickets(stream_id,ticket_id) VALUES($1,$2)",
                    params![stream.id.to_string(), ticket.id.to_string()],
                )
                .unwrap();
                super::super::work::save_stream(&tx, &mut stream, StreamState::Blocked).unwrap();
            }
            ticket.status = status;
            ticket.execution_command = Some(source.id);
            super::super::scheduler::save_ticket(&tx, ticket).unwrap();
            tx.commit().unwrap();
        };
        relink(&mut earlier, TicketState::IntegrationCheckoutBlocked);
        let request = ReturnIntentToDraft {
            request_id: RequestId::new(),
            expected_revision: earlier.revision,
            previous_command: source.id,
        };
        assert!(store
            .return_intent_to_draft(earlier.id, request.clone())
            .is_err());
        let mut other = done.clone();
        relink(&mut other, TicketState::InProgress);
        assert!(
            store
                .return_intent_to_draft_with_mergers(earlier.id, request.clone(), &[runner])
                .is_err(),
            "Never retire a workspace with another open executed intent"
        );
        other.execution_command = Some(retry.id);
        other.status = TicketState::Cancelled;
        {
            let mut db = store.0.get().unwrap();
            let tx = db.transaction().unwrap();
            super::super::scheduler::save_ticket(&tx, &mut other).unwrap();
            tx.commit().unwrap();
        }
        store.merger_tick().unwrap();
        assert_eq!(
            store.task_payload(earlier.id).unwrap().status,
            TicketState::IntegrationCheckoutBlocked
        );
        assert!(
            store
                .intent_context(earlier.id, None)
                .unwrap()
                .problem
                .is_none(),
            "Automatic Merger recovery must not request a generic user decision"
        );
        let request = ReturnIntentToDraft {
            expected_revision: store.task_payload(earlier.id).unwrap().revision,
            ..request
        };
        let reset = store
            .return_intent_to_draft_with_mergers(earlier.id, request, &[runner])
            .unwrap();
        assert_eq!(reset.merger_commands, vec![merge.id, retry.id]);
        assert!(!store.task_payload(earlier.id).unwrap().draft);
        assert!(store.confirm_draft_reset(runner, reset.request_id).is_err());
        let draft = store
            .confirm_draft_reset_with_mergers(runner, reset.request_id, true)
            .unwrap();
        assert!(
            draft.draft && draft.execution_command.is_none() && draft.requested_session.is_none()
        );
        assert_eq!(draft.description, earlier.description);
        assert_eq!(
            store.task_payload(done.id).unwrap().execution_command,
            Some(retry.id)
        );
        assert!(store
            .task_history(earlier.id, None)
            .unwrap()
            .entries
            .iter()
            .all(|entry| entry.command_id.is_none()));
    }
}
