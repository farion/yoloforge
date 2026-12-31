use factory_core::*;
use factory_protocol::{input_purges::*, *};
use factoryd::store::{Store, StoreError};
use serde_json::json;

fn project(store: &Store) -> Project {
    let p = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: "Input purge".into(),
            repository: "/repo".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    store
        .update_profile(
            p.id,
            UpdateProfile {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                profile: ExecutionProfile {
                    provider_id: "openai".into(),
                    model_id: "test".into(),
                    ..Default::default()
                },
            },
        )
        .unwrap()
}

fn task(store: &Store, project: ProjectId, draft: bool) -> (Ticket, SubmitTask) {
    let body = SubmitTask {
        runner_selection: None,
        include_project_knowledge: Some(false),
        grill_me: None,
        edit_token: None,
        draft,
        task: SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project,
            requested_session: None,
            prompt: "Inspect this video".into(),
            images: vec![],
        },
        files: vec![
            PromptFile::from_bytes("private.mkv".into(), b"private attachment bytes").unwrap(),
        ],
    };
    (store.submit_task(body.clone()).unwrap(), body)
}

fn delete(store: &Store, ticket: &Ticket) {
    store
        .delete_task(
            ticket.id,
            DeleteTask {
                request_id: RequestId::new(),
            },
        )
        .unwrap();
}

fn complete_cleanup(store: &Store, ticket: TicketId) {
    for _ in 0..2048 {
        if store.input_purge_status(ticket).unwrap().complete {
            return;
        }
        store.advance_input_purges().unwrap();
    }
    panic!("Bounded cleanup did not finish");
}

fn executed(store: &Store, ticket: &Ticket) -> RunnerCommand {
    let runner = RunnerId::new();
    let stream = store
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: ticket.project_id,
            runner_id: runner,
            goal: "Purge test".into(),
            ticket_ids: vec![ticket.id],
        })
        .unwrap();
    let prep = store
        .enqueue(
            stream.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: stream.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
        )
        .unwrap();
    store
        .acknowledge(
            runner,
            prep.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
    store
        .complete(
            runner,
            prep.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Workspace {
                    workspace: Workspace {
                        path: "/runner/work".into(),
                        branch: stream.branch,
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
        .iter()
        .find(|value| value.id == stream.id)
        .unwrap()
        .revision;
    let command = store
        .enqueue(
            stream.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: revision,
                kind: CommandKind::RunAgent,
                prompt: Some("Inspect".into()),
            },
        )
        .unwrap();
    store
        .acknowledge(
            runner,
            command.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap()
}

fn finish(store: &Store, command: &RunnerCommand) {
    store
        .complete(
            command.runner_id,
            command.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: command.session_id(),
                        message_id: agent_message_id(command.id),
                        phase: AgentPhase::Failed,
                        summary: "Stopped test".into(),
                    },
                },
            },
        )
        .unwrap();
}

#[test]
fn draft_purge_removes_receipts_and_history_but_not_identical_foreign_attachments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("purge.state");
    let store = Store::open_test(&path).unwrap();
    let p = project(&store);
    let (ticket, body) = task(&store, p.id, true);
    let (other, _) = task(&store, p.id, true); // Same bytes, independent ownership.
    delete(&store, &ticket);
    store.advance_input_purges().unwrap();
    complete_cleanup(&store, ticket.id);
    assert!(store.input_purge_status(ticket.id).unwrap().complete);
    let replay = store.submit_task(body).unwrap();
    assert!(
        replay.files.is_empty(),
        "A cached request must never resurrect the original"
    );
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    assert_eq!(store.task_payload(other.id).unwrap().files, other.files);
    for ev in store.events(0, 500).unwrap().events {
        if ev.aggregate_id == ticket.id.to_string() {
            assert!(!ev.payload.to_string().contains(&ticket.files[0].data));
        }
    }
    let (count,): (u64,) = (db
        .query_row("SELECT count(*) FROM input_purge_jobs", [], |row| {
            row.get(0)
        })
        .unwrap(),);
    assert_eq!(count, 0);
    store.advance_input_purges().unwrap();
    assert!(store.input_purge_status(ticket.id).unwrap().complete);
}

#[test]
fn execution_purge_requires_runner_confirmation_and_fences_late_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("purge.state");
    let store = Store::open_test(&path).unwrap();
    let p = project(&store);
    let (ticket, _) = task(&store, p.id, false);
    let command = executed(&store, &ticket);
    store
        .report_archive(
            command.runner_id,
            command.id,
            ReportArchive {
                ownership_epoch: 1,
                batch: ArchiveBatch {
                    session_id: command.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: false,
                    messages: vec![
                        json!({"id":"original-message","type":"user","text":"Keep archive text",
                "files":[{"name":"private.mkv","uri":ticket.files[0].uri()}]}),
                    ],
                },
            },
        )
        .unwrap();
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute("INSERT INTO archive_blobs(command_id,sha256,uri,name,mime,message_id,source_revision,bytes,received,complete,captured_ms)
        VALUES($1,$2,'file:///tmp/a','a.bin','application/octet-stream','original-message',1,8,8,1,1)",
        factoryd::database::params![command.id.to_string(), "a".repeat(64)]).unwrap();
    db.execute(
        "INSERT INTO archive_blob_chunks(command_id,sha256,\"offset\",data) VALUES($1,$2,0,$3)",
        factoryd::database::params![command.id.to_string(), "a".repeat(64), b"original".to_vec()],
    )
    .unwrap();
    // Explicitly retain the same provenance used by scheduler-created executions.
    let mut tracked = ticket.clone();
    tracked.execution_command = Some(command.id);
    db.execute(
        "UPDATE tickets SET execution_command=$1 WHERE id=$2",
        factoryd::database::params![command.id.to_string(), ticket.id.to_string()],
    )
    .unwrap();
    finish(&store, &command);
    delete(&store, &tracked);
    store.advance_input_purges().unwrap();
    let jobs = store.pending_input_purges(command.runner_id).unwrap();
    assert_eq!(
        jobs.len(),
        1,
        "{:?}",
        store.input_purge_status(ticket.id).unwrap()
    );
    assert!(jobs[0]
        .commands
        .iter()
        .any(|value| value.id == command.id && value.may_have_session));
    assert!(!store.input_purge_status(ticket.id).unwrap().complete);
    assert_eq!(
        store
            .command_payload(command.id)
            .unwrap()
            .agent_spec
            .unwrap()
            .files[0]
            .data,
        ticket.files[0].data,
        "Original remains until its remote copies are confirmed deleted"
    );
    assert!(matches!(
        store.report_input_purge(
            RunnerId::new(),
            jobs[0].request_id,
            InputPurgeReport {
                complete: true,
                blocker: None,
                retryable: true
            }
        ),
        Err(StoreError::WorkConflict)
    ));
    let result = store
        .report_input_purge(
            command.runner_id,
            jobs[0].request_id,
            InputPurgeReport {
                complete: true,
                blocker: None,
                retryable: true,
            },
        )
        .unwrap();
    assert_eq!(result.ticket_id, ticket.id);
    complete_cleanup(&store, ticket.id);
    assert!(store
        .command_payload(command.id)
        .unwrap()
        .agent_spec
        .unwrap()
        .files
        .is_empty());
    let archived = store.archive(command.id, 0, None).unwrap();
    let archived_str = serde_json::to_string(&archived.entries).unwrap();
    assert!(!archived_str.contains(&ticket.files[0].data));
    assert!(archived_str.contains("Keep archive text"));
    let chunks: u64 = db
        .query_row(
            "SELECT count(*) FROM archive_blob_chunks WHERE command_id=$1",
            [command.id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(chunks, 0);
    assert!(matches!(
        store.observe_agent(
            command.runner_id,
            command.id,
            ObserveAgent {
                ownership_epoch: 1,
                progress: AgentProgress {
                    session_id: command.session_id(),
                    message_id: agent_message_id(command.id),
                    phase: AgentPhase::Running,
                    summary: "Late writer".into()
                }
            }
        ),
        Err(StoreError::WorkConflict)
    ));
    assert!(
        store
            .report_input_purge(
                command.runner_id,
                jobs[0].request_id,
                InputPurgeReport {
                    complete: true,
                    blocker: None,
                    retryable: true
                }
            )
            .unwrap()
            .complete
    );
}

#[test]
fn retired_routing_reference_does_not_lose_the_originals_owner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("purge.state");
    let store = Store::open_test(&path).unwrap();
    let p = project(&store);
    let (ticket, _) = task(&store, p.id, false);
    let command = executed(&store, &ticket);
    finish(&store, &command);
    // No execution_command on the ticket, no current task_routing row: the
    // append-only command ownership still identifies the historical copy.
    delete(&store, &ticket);
    store.advance_input_purges().unwrap();
    let jobs = store.pending_input_purges(command.runner_id).unwrap();
    assert_eq!(
        jobs.len(),
        1,
        "{:?}",
        store.input_purge_status(ticket.id).unwrap()
    );
    assert!(jobs[0].commands.iter().any(|entry| entry.id == command.id));
}

#[test]
fn ambiguous_legacy_copy_needs_explicit_attribution_before_a_native_session_can_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("purge.state");
    let store = Store::open_test(&path).unwrap();
    let p = project(&store);
    let (ticket, _) = task(&store, p.id, false);
    let command = executed(&store, &ticket);
    finish(&store, &command);
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute(
        "DELETE FROM intent_input_commands WHERE command_id=$1",
        [command.id.to_string()],
    )
    .unwrap();
    // Simulate an old routing retry with neither an intent key nor a surviving reference.
    db.execute(
        "UPDATE commands SET intent_key=NULL WHERE id=$1",
        [command.id.to_string()],
    )
    .unwrap();
    delete(&store, &ticket);
    store.advance_input_purges().unwrap();
    let status = store.input_purge_status(ticket.id).unwrap();
    assert!(
        !status.complete
            && status
                .blocker
                .unwrap()
                .contains("nicht eindeutig zugeordnet")
    );
    assert!(store
        .pending_input_purges(command.runner_id)
        .unwrap()
        .is_empty());
    assert!(store
        .confirm_input_purge_scope(
            ticket.id,
            ConfirmInputPurgeScope {
                request_id: RequestId::new(),
                commands: vec![command.id],
            }
        )
        .unwrap());
    store.advance_input_purges().unwrap();
    assert_eq!(
        store.pending_input_purges(command.runner_id).unwrap().len(),
        1
    );
}

#[test]
fn shared_session_is_retained_and_explains_how_to_release_the_reference() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("purge.state");
    let store = Store::open_test(&path).unwrap();
    let p = project(&store);
    let (ticket, _) = task(&store, p.id, false);
    let (other, _) = task(&store, p.id, true);
    let command = executed(&store, &ticket);
    finish(&store, &command);
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    for task in [&ticket, &other] {
        db.execute(
            "UPDATE tickets SET execution_command=$1 WHERE id=$2",
            factoryd::database::params![command.id.to_string(), task.id.to_string()],
        )
        .unwrap();
    }
    delete(&store, &ticket);
    store.advance_input_purges().unwrap();
    let status = store.input_purge_status(ticket.id).unwrap();
    assert!(!status.complete);
    assert!(
        status.blocker.as_ref().unwrap().contains("anderen Intent"),
        "{status:?}"
    );
    assert!(status.solution.unwrap().contains("unabhängigen Session"));
    assert!(store
        .pending_input_purges(command.runner_id)
        .unwrap()
        .is_empty());
    assert_eq!(
        store
            .command_payload(command.id)
            .unwrap()
            .agent_spec
            .unwrap()
            .files[0]
            .data,
        ticket.files[0].data
    );
    let checked: u64 = db
        .query_row(
            "SELECT checked_ms FROM input_purges WHERE ticket_id=$1",
            [ticket.id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    store.advance_input_purges().unwrap();
    let again: u64 = db
        .query_row(
            "SELECT checked_ms FROM input_purges WHERE ticket_id=$1",
            [ticket.id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        again, checked,
        "Blocked jobs must not rescan unchanged history on every tick"
    );
}

#[test]
fn large_history_cleanup_is_batched_restart_safe_and_preserves_receipt_fencing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("batch-purge");
    let store = Store::open_test(&path).unwrap();
    let p = project(&store);
    let (ticket, body) = task(&store, p.id, true);
    let mut rev = ticket.revision;
    for i in 0..300 {
        let updated = store
            .submit_task(SubmitTask {
                runner_selection: None,
                include_project_knowledge: Some(false),
                grill_me: None,
                edit_token: None,
                draft: true,
                task: SaveTask {
                    request_id: RequestId::new(),
                    id: Some(ticket.id),
                    expected_revision: rev,
                    project_id: p.id,
                    requested_session: None,
                    prompt: format!("Inspect this video {i}"),
                    images: vec![],
                },
                files: ticket.files.clone(),
            })
            .unwrap();
        rev = updated.revision;
    }
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    delete(&store, &ticket);
    store.advance_input_purges().unwrap();
    let status = store.input_purge_status(ticket.id).unwrap();
    assert!(
        !status.complete,
        "Do not hold the writer for an entire large history"
    );
    assert!(status.blocker.unwrap().contains("begrenzten Schritten"));
    let cursor: (u64, u64, u64) = db
        .query_row(
            "SELECT cleanup_phase,cleanup_item,cleanup_after FROM input_purges WHERE ticket_id=$1",
            [ticket.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_ne!(cursor, (0, 0, 0));
    // An unrelated user action can commit between batches.
    let other = project(&store);
    assert_ne!(other.id, p.id);
    drop(store);
    let store = Store::open_test(&path).unwrap();
    let resumed: (u64, u64, u64) = db
        .query_row(
            "SELECT cleanup_phase,cleanup_item,cleanup_after FROM input_purges WHERE ticket_id=$1",
            [ticket.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        resumed, cursor,
        "Restart must retain the exact relational checkpoint"
    );
    complete_cleanup(&store, ticket.id);
    assert!(store.input_purge_status(ticket.id).unwrap().complete);
    assert!(store.submit_task(body).unwrap().files.is_empty());
    let remaining: u64 = db
        .query_row(
            "SELECT count(*) FROM events
        WHERE aggregate_id=$1 AND has_attachment",
            [ticket.id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0);
}
