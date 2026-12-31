use super::*;
use crate::journal::Journal;
use rusqlite::Connection;
use std::fs;

fn fixture(root: &Path) -> Receipt {
    Receipt {
        request_id: RequestId::new(),
        identity: Identity {
            server: "http://factory.invalid".into(),
            runner: RunnerId::new(),
            review: CommandId::new(),
            destination: Destination {
                provider: Provider::Forgejo,
                api_url: "https://git.example/api/v1".into(),
                repository: "team/project".into(),
                git_remote: "git@git.example:team/project.git".into(),
            },
            repository: root.join("repository"),
            base: "main".into(),
            commit: "a".repeat(40),
            head: "review/example".into(),
        },
        push_attempted: true,
        push_connection_failed: false,
        create_attempted: true,
        url: None,
    }
}

fn seed_current(path: &Path, receipt: &Receipt) {
    let journal = Journal::open(path, &receipt.identity.server, receipt.identity.runner).unwrap();
    journal
        .receive(RunnerCommand {
            id: receipt.identity.review,
            stream_id: StreamId::new(),
            runner_id: receipt.identity.runner,
            intent_key: None,
            ownership_epoch: 1,
            kind: CommandKind::ReviewCheckpoint,
            state: CommandState::Pending,
            result: None,
            workspace_spec: None,
            agent_spec: None,
            agent_progress: None,
            created_unix_ms: 1,
        })
        .unwrap();
}

#[test]
fn current_receipts_ignore_retired_sidecars_and_reject_wrong_identity() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("runner.db");
    let mut original = fixture(temp.path());
    seed_current(&path, &original);
    let directory = temp.path().join("hosting");
    fs::create_dir(&directory).unwrap();
    let sidecar = directory.join(format!("{}.json", original.identity.review));
    let bytes = b"retired sidecar must never be read";
    fs::write(&sidecar, &bytes).unwrap();
    let db = receipts::open(&path, &original.identity.server, original.identity.runner).unwrap();
    assert!(receipts::load(&db, original.identity.review)
        .unwrap()
        .is_none());
    original.url = Some("https://git.example/team/project/pulls/4".into());
    receipts::save(&db, &original).unwrap();
    drop(db);
    let db = receipts::open(&path, &original.identity.server, original.identity.runner).unwrap();
    assert_eq!(
        receipts::load(&db, original.identity.review)
            .unwrap()
            .as_ref(),
        Some(&original)
    );
    assert_eq!(fs::read(&sidecar).unwrap(), bytes);
    assert!(receipts::open(&path, "http://other.invalid", original.identity.runner).is_err());
    assert!(receipts::open(
        &temp.path().join("missing.db"),
        &original.identity.server,
        original.identity.runner
    )
    .is_err());
    assert!(!temp.path().join("missing.db").exists());
}

#[test]
fn helpers_require_current_journals_without_migrating_or_reading_sidecars() {
    for version in [14, 35, 36, 37, crate::journal::SCHEMA_VERSION + 1] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("runner.db");
        let original = fixture(temp.path());
        seed_current(&path, &original);
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", version).unwrap();
        drop(db);
        let before = fs::read(&path).unwrap();
        let error =
            receipts::open(&path, &original.identity.server, original.identity.runner).unwrap_err();
        assert!(error.to_string().contains(&format!("schema {version}")));
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn identities_evidence_and_failed_writes_cannot_change_the_committed_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("runner.db");
    let original = fixture(temp.path());
    seed_current(&path, &original);
    let db = receipts::open(&path, &original.identity.server, original.identity.runner).unwrap();
    receipts::save(&db, &original).unwrap();
    for sql in [
        "UPDATE hosting_publications SET request_id='other'",
        "UPDATE hosting_publications SET commit_oid='other'",
        "UPDATE hosting_publications SET git_remote='other'",
        "UPDATE hosting_publications SET push_attempted=0",
        "UPDATE hosting_publications SET create_attempted=0",
        "UPDATE hosting_publications SET push_connection_failed=2",
    ] {
        assert!(db.execute(sql, []).is_err(), "{sql}");
    }
    let mut changed = original.clone();
    changed.identity.base = "different".into();
    assert!(receipts::save(&db, &changed).is_err());
    changed = original.clone();
    changed.url = Some("https://git.example/pr/4".into());
    db.execute_batch(
        "CREATE TEMP TRIGGER fail_hosting BEFORE UPDATE ON hosting_publications
        BEGIN SELECT RAISE(ABORT,'injected receipt failure'); END",
    )
    .unwrap();
    assert!(receipts::save(&db, &changed).is_err());
    assert_eq!(
        receipts::load(&db, original.identity.review)
            .unwrap()
            .as_ref(),
        Some(&original)
    );
    db.execute_batch("DROP TRIGGER fail_hosting").unwrap();
    receipts::save(&db, &changed).unwrap();
    assert!(receipts::save(&db, &original).is_err());
    assert_eq!(
        receipts::load(&db, original.identity.review)
            .unwrap()
            .as_ref(),
        Some(&changed)
    );
}
