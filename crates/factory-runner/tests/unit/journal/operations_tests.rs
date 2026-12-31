use super::*;
const SERVER: &str = "http://operations.invalid";

fn example(journal: &Journal, runner: RunnerId) -> Record {
    let mut record = journal
        .receive(RunnerCommand {
            id: CommandId::new(),
            stream_id: StreamId::new(),
            runner_id: runner,
            intent_key: None,
            ownership_epoch: 1,
            kind: CommandKind::RunAgent,
            state: CommandState::Pending,
            result: None,
            workspace_spec: None,
            agent_spec: None,
            agent_progress: None,
            created_unix_ms: 1,
        })
        .unwrap();
    record.container_actions.insert(
        RequestId::new(),
        crate::containment::Attempt {
            action: ControlAction::Pause,
        },
    );
    let runtime = RuntimeRef {
        container_id: "container\0original".into(),
        started_at: "原始".into(),
    };
    record.removals.insert(
        RequestId::new(),
        crate::containment::RemovalAttempt {
            runtime: runtime.clone(),
            proof: Some(RemovalProof {
                runtime,
                daemon_id: "daemon\0original".into(),
                observed_unix_ms: u64::MAX,
            }),
        },
    );
    for state in [
        CompactionState::Requested,
        CompactionState::Admitted,
        CompactionState::Running,
        CompactionState::Succeeded,
        CompactionState::Failed,
        CompactionState::Rejected,
        CompactionState::Unknown,
        CompactionState::Aborted,
    ] {
        let id = RequestId::new();
        record.compactions.insert(
            id,
            crate::compaction::Receipt {
                request: Compaction {
                    request_id: id,
                    command_id: record.command.id,
                    session_id: "session\0".into(),
                    message_id: compaction_message_id(id),
                    reason: "keep\nall\0bytes".into(),
                    revision: Revision(u64::MAX),
                    state: CompactionState::Requested,
                    summary: "Original request summary".into(),
                },
                attempted: true,
                state,
            },
        );
    }
    record
}

#[test]
fn current_operations_preserve_all_variants_original_scalars_and_recovery_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("runner.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let record = example(&journal, runner);
    journal.save(&record).unwrap();
    drop(journal);
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    let restored = journal.record(record.command.id).unwrap().unwrap();
    assert_eq!(restored.container_actions, record.container_actions);
    assert_eq!(restored.removals, record.removals);
    assert_eq!(restored.compactions, record.compactions);
    journal.save(&restored).unwrap();
    drop(journal);
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    assert_eq!(
        journal
            .record(record.command.id)
            .unwrap()
            .unwrap()
            .compactions,
        record.compactions
    );
    assert_eq!(
        journal
            .db
            .query_row("SELECT count(*) FROM operation_receipts", [], |r| r
                .get::<_, u32>(0))
            .unwrap(),
        10
    );
    let detail: String = journal
        .db
        .query_row(
            "EXPLAIN QUERY PLAN SELECT request_id FROM operation_receipts WHERE command_id=?1",
            [record.command.id.to_string()],
            |r| r.get(3),
        )
        .unwrap();
    assert!(detail.contains("operation_receipts_command"), "{detail}");
}

#[test]
fn immutable_evidence_stale_saves_and_cross_command_request_reuse_are_rejected_atomically() {
    let temp = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&temp.path().join("runner.db"), SERVER, runner).unwrap();
    let original = example(&journal, runner);
    journal.save(&original).unwrap();
    let mut changed = original.clone();
    changed.removals.clear();
    assert!(journal.save(&changed).is_err());
    changed = original.clone();
    changed
        .compactions
        .values_mut()
        .next()
        .unwrap()
        .request
        .reason = "changed".into();
    assert!(journal.save(&changed).is_err());
    changed = original.clone();
    changed
        .compactions
        .values_mut()
        .find(|r| r.state == CompactionState::Succeeded)
        .unwrap()
        .state = CompactionState::Unknown;
    assert!(journal.save(&changed).is_err());
    changed = original.clone();
    changed.command.id = CommandId::new();
    changed.compactions.clear();
    assert!(journal.save(&changed).is_err());
    assert!(journal.record(changed.command.id).unwrap().is_none());
    for sql in [
        "UPDATE operation_receipts SET kind='unknown'",
        "UPDATE operation_receipts SET control_action=NULL WHERE kind='container_control'",
        "UPDATE operation_receipts SET compaction_attempted=0 WHERE kind='compaction'",
        "UPDATE operation_receipts SET proof_daemon=NULL WHERE kind='runtime_removal'",
        "UPDATE operation_receipts SET compaction_revision='18446744073709551616' WHERE kind='compaction'",
        "UPDATE operation_receipts SET compaction_revision='00' WHERE kind='compaction'",
    ] {assert!(journal.db.execute(sql,[]).is_err(),"{sql}");}
    changed = original.clone();
    changed.container_actions.insert(
        RequestId::new(),
        crate::containment::Attempt {
            action: ControlAction::Resume,
        },
    );
    journal
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_operation BEFORE INSERT ON operation_receipts
        BEGIN SELECT RAISE(ABORT,'injected receipt failure'); END",
        )
        .unwrap();
    assert!(journal.save(&changed).is_err());
    assert_eq!(
        journal
            .record(original.command.id)
            .unwrap()
            .unwrap()
            .container_actions,
        original.container_actions
    );
}
