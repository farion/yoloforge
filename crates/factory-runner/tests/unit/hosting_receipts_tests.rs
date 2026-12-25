use super::*;
use crate::journal::{legacy_fixtures_tests::legacy_journal, Journal, Record};
use rusqlite::Connection;
use std::fs;

fn fixture(root: &Path) -> Receipt {
    Receipt {
        request_id: RequestId::new(),
        identity: Identity {
            server: "http://factory.invalid".into(), runner: RunnerId::new(), review: CommandId::new(),
            destination: Destination { provider: Provider::Forgejo, api_url: "https://git.example/api/v1".into(),
                repository: "team/project".into(), git_remote: "git@git.example:team/project.git".into() },
            repository: root.join("repository"), base: "main".into(), commit: "a".repeat(40),
            head: "review/example".into(),
        },
        push_attempted: true, push_connection_failed: false, create_attempted: true, url: None,
    }
}

fn legacy_record(receipt: &Receipt) -> Record {
    serde_json::from_value(json!({
        "command": {
            "id": receipt.identity.review, "stream_id": StreamId::new(),
            "runner_id": receipt.identity.runner, "ownership_epoch": 1,
            "kind": "review_checkpoint", "state": "pending", "created_unix_ms": 1
        },
        "ack_request": RequestId::new(), "result_request": RequestId::new(),
        "result": null, "reported": false
    })).unwrap()
}

fn seed_legacy(path: &Path, receipt: &Receipt) {
    let record = legacy_record(receipt);
    let tree = serde_json::to_value(&record).unwrap();
    legacy_journal(path, 14, &receipt.identity.server, &record, &tree).unwrap();
}

fn seed_current(path: &Path, receipt: &Receipt) {
    let journal = Journal::open(path,&receipt.identity.server,receipt.identity.runner).unwrap();
    journal.receive(RunnerCommand {
        id: receipt.identity.review, stream_id: StreamId::new(), runner_id: receipt.identity.runner,
        intent_key: None, ownership_epoch: 1, kind: CommandKind::ReviewCheckpoint,
        state: CommandState::Pending, result: None, workspace_spec: None,
        agent_spec: None, agent_progress: None, created_unix_ms: 1,
    }).unwrap();
}

#[test]
fn migration_preserves_uncertain_attempts_and_originals_without_a_runtime_sidecar_fallback() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("runner.db");
    let mut original = fixture(temp.path());
    seed_legacy(&path,&original);
    let directory = temp.path().join("hosting");
    fs::create_dir(&directory).unwrap();
    let sidecar = directory.join(format!("{}.json",original.identity.review));
    let bytes = serde_json::to_vec_pretty(&original).unwrap();
    fs::write(&sidecar,&bytes).unwrap();
    let journal = Journal::open(&path,&original.identity.server,original.identity.runner).unwrap();
    assert_eq!(receipts::load(&journal.db,original.identity.review).unwrap().as_ref(),Some(&original));
    assert_eq!(fs::read(&sidecar).unwrap(),bytes);
    drop(journal);
    fs::write(&sidecar,b"retired, must not be read").unwrap();
    let db = receipts::open(&path,&original.identity.server,original.identity.runner).unwrap();
    original.url = Some("https://git.example/team/project/pulls/4".into());
    receipts::save(&db,&original).unwrap();
    drop(db);
    let db = receipts::open(&path,&original.identity.server,original.identity.runner).unwrap();
    assert_eq!(receipts::load(&db,original.identity.review).unwrap().as_ref(),Some(&original));
    assert!(receipts::open(&path,"http://other.invalid",original.identity.runner).is_err());
    assert!(receipts::open(&temp.path().join("missing.db"),&original.identity.server,original.identity.runner).is_err());
    assert!(!temp.path().join("missing.db").exists());
}

#[test]
fn unsupported_or_orphaned_sidecars_and_active_publishers_roll_back_upgrade() {
    for mode in ["unknown","identity","orphan","locked"] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("runner.db");
        let original = fixture(temp.path());
        seed_legacy(&path,&original);
        let directory = temp.path().join("hosting");
        fs::create_dir(&directory).unwrap();
        let sidecar = directory.join(format!("{}.json",original.identity.review));
        let mut raw = serde_json::to_value(&original).unwrap();
        if mode=="unknown" { raw["identity"]["destination"]["future"] = json!("preserve"); }
        if mode=="identity" { raw["identity"]["review"] = json!(CommandId::new()); }
        if mode=="orphan" {
            Connection::open(&path).unwrap().execute("DELETE FROM commands",[]).unwrap();
        }
        let bytes = serde_json::to_vec(&raw).unwrap();
        fs::write(&sidecar,&bytes).unwrap();
        let lock = OpenOptions::new().create(true).truncate(false).read(true).write(true)
            .open(sidecar.with_extension("lock")).unwrap();
        if mode=="locked" { lock.try_lock_exclusive().unwrap(); }
        assert!(Journal::open(&path,&original.identity.server,original.identity.runner).is_err(),"{mode}");
        let db = Connection::open(&path).unwrap();
        assert_eq!(db.query_row("PRAGMA user_version",[],|r|r.get::<_,u32>(0)).unwrap(),14);
        assert_eq!(db.query_row("SELECT count(*) FROM sqlite_master WHERE name='hosting_publications'",[],
            |r|r.get::<_,u32>(0)).unwrap(),0);
        assert_eq!(fs::read(&sidecar).unwrap(),bytes);
    }
}

#[test]
fn identities_evidence_and_failed_writes_cannot_change_the_committed_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("runner.db");
    let original = fixture(temp.path());
    seed_current(&path,&original);
    let db = receipts::open(&path,&original.identity.server,original.identity.runner).unwrap();
    receipts::save(&db,&original).unwrap();
    for sql in [
        "UPDATE hosting_publications SET request_id='other'",
        "UPDATE hosting_publications SET commit_oid='other'",
        "UPDATE hosting_publications SET git_remote='other'",
        "UPDATE hosting_publications SET push_attempted=0",
        "UPDATE hosting_publications SET create_attempted=0",
        "UPDATE hosting_publications SET push_connection_failed=2",
    ] { assert!(db.execute(sql,[]).is_err(),"{sql}"); }
    let mut changed = original.clone();
    changed.identity.base = "different".into();
    assert!(receipts::save(&db,&changed).is_err());
    changed = original.clone();
    changed.url = Some("https://git.example/pr/4".into());
    db.execute_batch("CREATE TEMP TRIGGER fail_hosting BEFORE UPDATE ON hosting_publications
        BEGIN SELECT RAISE(ABORT,'injected receipt failure'); END").unwrap();
    assert!(receipts::save(&db,&changed).is_err());
    assert_eq!(receipts::load(&db,original.identity.review).unwrap().as_ref(),Some(&original));
    db.execute_batch("DROP TRIGGER fail_hosting").unwrap();
    receipts::save(&db,&changed).unwrap();
    assert!(receipts::save(&db,&original).is_err());
    assert_eq!(receipts::load(&db,original.identity.review).unwrap().as_ref(),Some(&changed));
}
