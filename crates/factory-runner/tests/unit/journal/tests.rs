use super::*;

#[tokio::test]
async fn journal_wakes_other_lanes_only_after_a_changed_transaction_commits() {
    let temp=tempfile::tempdir().unwrap();
    let runner=RunnerId::new();
    let journal=Journal::open(&temp.path().join("journal"),"http://127.0.0.1:7432",runner).unwrap();
    let command=RunnerCommand {
        intent_key:None,id:CommandId::new(),stream_id:StreamId::new(),runner_id:runner,
        ownership_epoch:1,kind:CommandKind::CheckOpenCode,state:CommandState::Pending,
        result:None,created_unix_ms:1,workspace_spec:None,agent_spec:None,agent_progress:None,
    };
    journal.receive(command.clone()).unwrap();
    let writer=journal.maintenance_lane().unwrap();
    let channel=journal.changed();
    let changed=channel.notified();
    tokio::pin!(changed);
    changed.as_mut().enable();
    writer.write(|tx| {
        tx.execute("UPDATE commands SET reported=1 WHERE id=?1",[command.id.to_string()])?;
        Ok(())
    }).unwrap();
    tokio::time::timeout(Duration::from_millis(50),&mut changed).await.unwrap();
    assert!(journal.record(command.id).unwrap().unwrap().reported);
    let unchanged=channel.notified();
    tokio::pin!(unchanged);
    unchanged.as_mut().enable();
    writer.write(|_|Ok(())).unwrap();
    assert!(writer.write::<()>(|tx| {
        tx.execute("UPDATE commands SET reported=0 WHERE id=?1",[command.id.to_string()])?;
        anyhow::bail!("Rollback must not publish work");
    }).is_err());
    assert!(tokio::time::timeout(Duration::from_millis(20),&mut unchanged).await.is_err());
    assert!(journal.record(command.id).unwrap().unwrap().reported);
}
#[test]
fn migrates_v1_journal_without_losing_legacy_results_and_eliminates_all_json_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runner.db");
    let runner = RunnerId::new();
    let id = CommandId::new();
    let legacy = serde_json::json!({
        "command": {"id":id,"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"check_open_code","state":"accepted",
            "result":null,"created_unix_ms":1},
        "ack_request":RequestId::new(),"result_request":RequestId::new(),
        "result":{"status":"not_configured"},"reported":false
    });
    let db = Connection::open(&path).unwrap();
    db.execute_batch("CREATE TABLE identity(id INTEGER PRIMARY KEY,server TEXT,runner TEXT); CREATE TABLE commands(id TEXT PRIMARY KEY,data TEXT); PRAGMA user_version=1;").unwrap();
    db.execute(
        "INSERT INTO identity VALUES(1,?1,?2)",
        params!["http://localhost:7432", runner.to_string()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO commands VALUES(?1,?2)",
        params![id.to_string(), legacy.to_string()],
    )
    .unwrap();
    drop(db);
    let journal = Journal::open(&path, "http://localhost:7432", runner).unwrap();
    let outbox = journal.unreported().unwrap();
    assert_eq!(outbox.len(), 1);
    let record=journal.record(outbox[0]).unwrap().unwrap();
    assert_eq!(record.result, Some(OpenCodeStatus::NotConfigured.into()));
    assert!(record.command.workspace_spec.is_none());
    let count: u64 = journal
        .db
        .query_row("SELECT COUNT(*) FROM workspaces", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    let data_cols: i64 = journal
        .db
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('commands') WHERE name='data'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(data_cols, 0);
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
