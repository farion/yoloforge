use super::*;

#[tokio::test]
async fn journal_wakes_other_lanes_only_after_a_changed_transaction_commits() {
    let temp = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(
        &temp.path().join("journal"),
        "http://127.0.0.1:7432",
        runner,
    )
    .unwrap();
    let command = RunnerCommand {
        intent_key: None,
        id: CommandId::new(),
        stream_id: StreamId::new(),
        runner_id: runner,
        ownership_epoch: 1,
        kind: CommandKind::CheckOpenCode,
        state: CommandState::Pending,
        result: None,
        created_unix_ms: 1,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
    };
    journal.receive(command.clone()).unwrap();
    let writer = journal.maintenance_lane().unwrap();
    let channel = journal.changed();
    let changed = channel.notified();
    tokio::pin!(changed);
    changed.as_mut().enable();
    writer
        .write(|tx| {
            tx.execute(
                "UPDATE commands SET reported=1 WHERE id=?1",
                [command.id.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    tokio::time::timeout(Duration::from_millis(50), &mut changed)
        .await
        .unwrap();
    assert!(journal.record(command.id).unwrap().unwrap().reported);
    let unchanged = channel.notified();
    tokio::pin!(unchanged);
    unchanged.as_mut().enable();
    writer.write(|_| Ok(())).unwrap();
    assert!(writer
        .write::<()>(|tx| {
            tx.execute(
                "UPDATE commands SET reported=0 WHERE id=?1",
                [command.id.to_string()],
            )?;
            anyhow::bail!("Rollback must not publish work");
        })
        .is_err());
    assert!(
        tokio::time::timeout(Duration::from_millis(20), &mut unchanged)
            .await
            .is_err()
    );
    assert!(journal.record(command.id).unwrap().unwrap().reported);
}
#[test]
fn restart_keeps_receipts_and_results_and_rejects_payload_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runner.db");
    let runner = RunnerId::new();
    let command = RunnerCommand {
        intent_key: None,
        id: CommandId::new(),
        stream_id: StreamId::new(),
        runner_id: runner,
        ownership_epoch: 1,
        kind: CommandKind::CheckOpenCode,
        state: CommandState::Pending,
        result: None,
        created_unix_ms: 1,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
    };
    let journal = Journal::open(&path, "http://127.0.0.1:7432", runner).unwrap();
    assert!(Journal::open(&path, "http://127.0.0.1:7432", runner).is_err());
    let mut record = journal.receive(command.clone()).unwrap();
    record.result = Some(OpenCodeStatus::NotConfigured.into());
    journal.save(&record).unwrap();
    drop(journal);
    let journal = Journal::open(&path, "http://127.0.0.1:7432", runner).unwrap();
    let replay = journal.receive(command.clone()).unwrap();
    assert_eq!(replay.ack_request, record.ack_request);
    assert_eq!(replay.result_request, record.result_request);
    assert_eq!(journal.unreported().unwrap().len(), 1);
    let mut changed = command;
    changed.ownership_epoch = 2;
    assert!(journal.receive(changed).is_err());
    record.reported = true;
    journal.save(&record).unwrap();
    assert!(journal.unreported().unwrap().is_empty());
    drop(journal);
    assert!(Journal::open(&path, "http://127.0.0.1:7432", RunnerId::new()).is_err());
}

#[test]
fn lost_accepted_write_journal_is_quarantined_durably_but_lost_ack_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runner.db");
    let runner = RunnerId::new();
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": runner,
        "ownership_epoch": 1, "kind": "run_agent", "state": "pending", "created_unix_ms": 1
    }))
    .unwrap();
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let original = journal.receive(command.clone()).unwrap();
    assert!(!original.recovery_required);
    command.state = CommandState::Accepted;
    let replay = journal.receive(command.clone()).unwrap();
    assert!(!replay.recovery_required);
    assert_eq!(replay.ack_request, original.ack_request);
    command.id = CommandId::new();
    assert!(journal.receive(command.clone()).unwrap().recovery_required);
    drop(journal);
    let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
    assert!(journal.receive(command.clone()).unwrap().recovery_required);
    command.id = CommandId::new();
    command.kind = CommandKind::PrepareWorkspace;
    assert!(journal.receive(command.clone()).unwrap().recovery_required);
    command.id = CommandId::new();
    command.kind = CommandKind::CheckOpenCode;
    assert!(!journal.receive(command).unwrap().recovery_required);
}
