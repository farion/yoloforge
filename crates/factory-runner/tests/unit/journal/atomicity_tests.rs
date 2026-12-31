use super::*;
use factory_protocol::input_purges::{InputPurgeCommand, InputPurgeJob};

const SERVER: &str = "http://factory.invalid";

#[test]
fn cancelled_initial_prompt_survives_restart_without_cancelling_other_commands() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let current = command(runner);
    let queued = command(runner);
    journal.receive(current.clone()).unwrap();
    journal.receive(queued.clone()).unwrap();
    journal.cancel_initial_prompt(current.id).unwrap();
    journal.cancel_initial_prompt(current.id).unwrap();
    drop(journal);
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    assert!(journal.initial_prompt_cancelled(current.id).unwrap());
    assert!(!journal.initial_prompt_cancelled(queued.id).unwrap());
    assert_eq!(journal.record(queued.id).unwrap().unwrap().command, queued);
}

#[test]
fn session_interrupt_turn_fence_survives_restart_and_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let command = command(runner);
    journal.receive(command.clone()).unwrap();
    let request = RequestId::new();
    assert_eq!(
        journal
            .pin_session_interrupt(command.id, request, Some(100.0))
            .unwrap(),
        Some(100.0)
    );
    assert_eq!(
        journal
            .pin_session_interrupt(command.id, request, Some(200.0))
            .unwrap(),
        Some(100.0)
    );
    drop(journal);
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    assert_eq!(
        journal
            .pin_session_interrupt(command.id, request, None)
            .unwrap(),
        Some(100.0)
    );
    assert_eq!(
        journal
            .pin_session_interrupt(command.id, request, Some(300.0))
            .unwrap(),
        Some(100.0)
    );
    assert_eq!(
        journal
            .pin_session_interrupt(command.id, RequestId::new(), Some(300.0))
            .unwrap(),
        Some(300.0)
    );
    let idle = RequestId::new();
    assert_eq!(
        journal
            .pin_session_interrupt(command.id, idle, None)
            .unwrap(),
        None
    );
    assert_eq!(
        journal
            .pin_session_interrupt(command.id, idle, Some(400.0))
            .unwrap(),
        None,
        "An ESC observed at idle must not stop a later turn"
    );
}

fn command(runner_id: RunnerId) -> RunnerCommand {
    RunnerCommand {
        id: CommandId::new(),
        intent_key: None,
        stream_id: StreamId::new(),
        runner_id,
        ownership_epoch: 1,
        kind: CommandKind::CheckOpenCode,
        state: CommandState::Pending,
        result: None,
        created_unix_ms: 1,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
    }
}

#[test]
fn writer_reserves_database_before_reading_and_releases_on_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let journal = Journal::open(&path, SERVER, RunnerId::new()).unwrap();
    let mut competitor = Connection::open(&path).unwrap();
    competitor.busy_timeout(Duration::ZERO).unwrap();
    let error = journal
        .write::<()>(|tx| {
            // Even before the first SELECT, another connection cannot acquire the
            // writer slot. A deferred transaction would let it invalidate our
            // snapshot and fail later during read-to-write promotion.
            let error = competitor
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap_err();
            assert_eq!(
                error.sqlite_error_code(),
                Some(rusqlite::ErrorCode::DatabaseBusy)
            );
            let owner: String =
                tx.query_row("SELECT server FROM identity", [], |row| row.get(0))?;
            assert_eq!(owner, SERVER);
            anyhow::bail!("injected write failure")
        })
        .unwrap_err();
    assert!(error.to_string().contains("injected write failure"));
    assert!(journal.db.is_autocommit());
    assert!(journal.writes.try_lock().is_ok());
    competitor
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap()
        .commit()
        .unwrap();
    journal.write(|_| Ok(())).unwrap();
}

#[test]
fn parallel_lanes_serialize_writes_without_blocking_readers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let original = journal.receive(command(runner)).unwrap();
    let reader = journal.maintenance_lane().unwrap();
    let lanes: Vec<_> = (0..4)
        .map(|_| journal.maintenance_lane().unwrap())
        .collect();
    for lane in &lanes {
        assert!(Arc::ptr_eq(&journal.writes, &lane.writes));
    }
    // Readers still see the committed snapshot while a writer is active.
    journal
        .write(|tx| {
            assert!(journal.writes.try_lock().is_err());
            tx.execute(
                "UPDATE commands SET reported=1 WHERE id=?1",
                [original.command.id.to_string()],
            )?;
            assert!(!reader.record(original.command.id)?.unwrap().reported);
            Ok(())
        })
        .unwrap();
    assert!(
        reader
            .record(original.command.id)
            .unwrap()
            .unwrap()
            .reported
    );

    let barrier = Arc::new(std::sync::Barrier::new(lanes.len()));
    let jobs: Vec<_> = lanes
        .into_iter()
        .map(|lane| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                for _ in 0..8 {
                    let mut record = lane.receive(command(runner)).unwrap();
                    record.result = Some(OpenCodeStatus::NotConfigured.into());
                    record.reported = true;
                    lane.save(&record).unwrap();
                    assert!(lane.record(record.command.id).unwrap().unwrap().reported);
                }
            })
        })
        .collect();
    for job in jobs {
        job.join().unwrap();
    }
    let count: u32 = journal
        .db
        .query_row(
            "SELECT COUNT(*) FROM commands WHERE reported=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 33);
}

fn fail_detail_insert(db: &Connection) {
    // Fail after the command identity and earlier domains have succeeded.
    // The archive cursor is written for every record, so this injects at the
    // same late point without the removed command_nodes tree.
    // TEMP triggers are fault injection on this connection, not schema objects.
    db.execute_batch(
        "CREATE TEMP TRIGGER fail_detail BEFORE INSERT ON archive_cursors
         BEGIN SELECT RAISE(ABORT, 'injected detail failure'); END;",
    )
    .unwrap();
}

#[test]
fn failed_receive_leaves_no_header_or_partial_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let cmd = command(runner);
    fail_detail_insert(&journal.db);
    let error = journal.receive(cmd.clone()).unwrap_err();
    assert!(error.to_string().contains("injected detail failure"));
    assert!(journal.db.is_autocommit());
    assert!(journal.record(cmd.id).unwrap().is_none());
    let commands: i64 = journal
        .db
        .query_row("SELECT COUNT(*) FROM commands", [], |row| row.get(0))
        .unwrap();
    assert_eq!(commands, 0);
    let archive: i64 = journal
        .db
        .query_row("SELECT COUNT(*) FROM archive_cursors", [], |row| row.get(0))
        .unwrap();
    assert_eq!(archive, 0);
    drop(journal);
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    assert!(journal.record(cmd.id).unwrap().is_none());
    let received = journal.receive(cmd.clone()).unwrap();
    assert_eq!(received.command, cmd);
}

#[test]
fn failed_save_preserves_previous_header_and_all_details_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let original = journal.receive(command(runner)).unwrap();
    let mut changed = original.clone();
    changed.result = Some(OpenCodeStatus::NotConfigured.into());
    changed.reported = true;
    changed.recovery_required = true;
    fail_detail_insert(&journal.db);
    assert!(journal
        .save(&changed)
        .unwrap_err()
        .to_string()
        .contains("injected detail failure"));
    assert!(journal.db.is_autocommit());
    drop(journal);
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let loaded = journal.record(original.command.id).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&loaded).unwrap(),
        serde_json::to_value(&original).unwrap()
    );
    let header: (bool, bool) = journal
        .db
        .query_row(
            "SELECT reported,recovery_required FROM commands WHERE id=?1",
            [original.command.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(header, (false, false));
    journal.save(&changed).unwrap();
    assert_eq!(
        serde_json::to_value(journal.record(original.command.id).unwrap().unwrap()).unwrap(),
        serde_json::to_value(changed).unwrap(),
    );
}

#[test]
fn save_rejects_identity_changes_instead_of_diverging_header_and_details() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&dir.path().join("journal.db"), SERVER, runner).unwrap();
    let original = journal.receive(command(runner)).unwrap();
    for field in 0..4 {
        let mut changed = original.clone();
        match field {
            0 => changed.command.stream_id = StreamId::new(),
            1 => changed.command.runner_id = RunnerId::new(),
            2 => changed.command.ownership_epoch += 1,
            _ => changed.command.kind = CommandKind::RunAgent,
        }
        assert!(journal
            .save(&changed)
            .unwrap_err()
            .to_string()
            .contains("journal identity"));
        assert_eq!(
            serde_json::to_value(journal.record(original.command.id).unwrap().unwrap()).unwrap(),
            serde_json::to_value(&original).unwrap(),
        );
    }
}

#[test]
fn failed_purge_save_preserves_manifest_proofs_and_completion_together() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let first = CommandId::new();
    let second = CommandId::new();
    let original = crate::input_purges::Receipt {
        job: InputPurgeJob {
            request_id: RequestId::new(),
            ticket_id: TicketId::new(),
            runner_id: runner,
            commands: vec![
                InputPurgeCommand {
                    id: first,
                    root: first,
                    ownership_epoch: 1,
                    may_have_session: true,
                },
                InputPurgeCommand {
                    id: second,
                    root: second,
                    ownership_epoch: 2,
                    may_have_session: true,
                },
            ],
        },
        verified_roots: [first].into_iter().collect(),
        complete: false,
    };
    journal.save_input_purge_receipt(&original).unwrap();
    let changed = crate::input_purges::Receipt {
        job: original.job.clone(),
        verified_roots: [first, second].into_iter().collect(),
        complete: true,
    };
    journal
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_proof BEFORE INSERT ON input_purge_receipt_verified
         BEGIN SELECT RAISE(ABORT, 'injected proof failure'); END;",
        )
        .unwrap();
    assert!(journal
        .save_input_purge_receipt(&changed)
        .unwrap_err()
        .to_string()
        .contains("injected proof failure"));
    assert!(journal.db.is_autocommit());
    drop(journal);
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let saved = journal
        .input_purge_receipt(original.job.request_id)
        .unwrap()
        .unwrap();
    assert_eq!(saved.job, original.job);
    assert_eq!(saved.verified_roots, original.verified_roots);
    assert!(!saved.complete);
    journal.save_input_purge_receipt(&changed).unwrap();
    let saved = journal
        .input_purge_receipt(original.job.request_id)
        .unwrap()
        .unwrap();
    assert_eq!(saved.verified_roots, changed.verified_roots);
    assert!(saved.complete);
    for field in 0..3 {
        let mut changed_job = original.job.clone();
        match field {
            0 => changed_job.ticket_id = TicketId::new(),
            1 => changed_job.runner_id = RunnerId::new(),
            _ => changed_job.commands.reverse(),
        }
        let invalid = crate::input_purges::Receipt {
            job: changed_job,
            verified_roots: Default::default(),
            complete: false,
        };
        assert!(journal
            .save_input_purge_receipt(&invalid)
            .unwrap_err()
            .to_string()
            .contains("different immutable manifest"));
        let saved = journal
            .input_purge_receipt(original.job.request_id)
            .unwrap()
            .unwrap();
        assert_eq!(saved.job, original.job);
        assert_eq!(saved.verified_roots, changed.verified_roots);
        assert!(saved.complete);
    }
}

#[test]
fn concurrent_reader_sees_only_committed_record_versions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let original = journal.receive(command(runner)).unwrap();
    let reader = Connection::open(&path).unwrap();
    let mut changed = original.clone();
    changed.result = Some(OpenCodeStatus::NotConfigured.into());
    let tx = journal.db.unchecked_transaction().unwrap();
    storage::save_record_in(&tx, &changed, true).unwrap();
    let read = || {
        storage::load_record_by_str(&reader, &original.command.id.to_string())
            .unwrap()
            .unwrap()
    };
    assert!(read().result.is_none());
    tx.commit().unwrap();
    assert_eq!(read().result, changed.result);
}

#[test]
fn process_exit_before_commit_preserves_the_previous_record() {
    const CHILD_PATH: &str = "FACTORY_ATOMICITY_CHILD_PATH";
    const CHILD_RUNNER: &str = "FACTORY_ATOMICITY_CHILD_RUNNER";
    const CHILD_COMMAND: &str = "FACTORY_ATOMICITY_CHILD_COMMAND";
    if let Some(path) = std::env::var_os(CHILD_PATH) {
        let runner = std::env::var(CHILD_RUNNER).unwrap().parse().unwrap();
        let id = std::env::var(CHILD_COMMAND).unwrap().parse().unwrap();
        let journal = Journal::open(Path::new(&path), SERVER, runner).unwrap();
        let mut record = journal.record(id).unwrap().unwrap();
        record.result = Some(OpenCodeStatus::NotConfigured.into());
        record.reported = true;
        // A tiny cache also exercises rollback of pages spilled before commit.
        journal.db.execute_batch("PRAGMA cache_size=1;").unwrap();
        let tx = journal.db.unchecked_transaction().unwrap();
        storage::save_record_in(&tx, &record, true).unwrap();
        // Deliberately skip Transaction::drop and every other Rust destructor.
        // A normal scope exit would only prove explicit rollback, not recovery.
        std::process::exit(73);
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let original = journal.receive(command(runner)).unwrap();
    drop(journal);
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "journal::atomicity_tests::process_exit_before_commit_preserves_the_previous_record",
            "--nocapture",
        ])
        .env(CHILD_PATH, &path)
        .env(CHILD_RUNNER, runner.to_string())
        .env(CHILD_COMMAND, original.command.id.to_string())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(73), "{output:?}");
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    assert_eq!(
        serde_json::to_value(journal.record(original.command.id).unwrap().unwrap()).unwrap(),
        serde_json::to_value(&original).unwrap(),
    );
    assert!(journal.unreported().unwrap().is_empty());
    let header: bool = journal
        .db
        .query_row(
            "SELECT reported FROM commands WHERE id=?1",
            [original.command.id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!header);
    let outcomes: i64 = journal
        .db
        .query_row(
            "SELECT COUNT(*) FROM command_outcomes WHERE command_id=?1 AND source='local'",
            [original.command.id.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(outcomes, 0);
    let integrity: String = journal
        .db
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
}
