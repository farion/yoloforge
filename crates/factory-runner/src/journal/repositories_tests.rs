use super::legacy_fixtures_tests::legacy_journal;
use super::{storage, Journal, Record};
use crate::managed::Plan;
use factory_core::*;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{fs, path::Path};

const SERVER: &str = "http://repository-test.invalid";

fn example(root: &Path) -> Record {
    let id = CommandId::new();
    let project = ProjectId::new();
    let path = root
        .join(".repositories")
        .join(project.to_string())
        .join(id.to_string());
    fs::create_dir_all(&path).unwrap();
    let plan = Plan {
        source: "factory:managed".into(),
        branch: "main".into(),
        path,
        attempted: true,
        ready: true,
        create_local: false,
    };
    serde_json::from_value(json!({
        "command": {
            "id": id, "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "prepare_workspace", "state": "accepted",
            "created_unix_ms": 1,
            "workspace_spec": {
                "project_id": project, "branch": "work/test", "base_branch": "main",
                "setup": {
                    "runner_id": RunnerId::new(), "repository_source": "factory:managed",
                    "repository_path": "", "service_registration": "", "harness": null
                }
            }
        },
        "ack_request": RequestId::new(), "result_request": RequestId::new(),
        "result": null, "reported": false, "repository": plan
    }))
    .unwrap()
}

fn raw_record(record: &Record) -> Value {
    let mut raw = serde_json::to_value(record).unwrap();
    raw.as_object_mut().unwrap().remove("checkpoint");
    raw
}

fn old_database(path: &Path, record: &Record, raw: &Value) {
    legacy_journal(path, 13, SERVER, record, raw).unwrap();
}

#[test]
fn migration_replaces_tree_and_sidecar_with_one_shared_repository_authority() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let path = root.join("runner.db");
    let record = example(&root);
    let plan = record.repository.as_ref().unwrap();
    crate::workspace::git(&plan.path, &["init", "--bare"]).unwrap();
    let file = plan.path.parent().unwrap().join("binding.json");
    let original = serde_json::to_vec_pretty(plan).unwrap();
    fs::write(&file, &original).unwrap();
    let raw = raw_record(&record);
    old_database(&path, &record, &raw);
    let journal = Journal::open(&path, SERVER, record.command.runner_id).unwrap();
    assert_eq!(
        journal
            .record(record.command.id)
            .unwrap()
            .unwrap()
            .repository
            .as_ref(),
        Some(plan)
    );
    let nodes: i64 = journal
        .db
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name='command_nodes'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(nodes, 0);
    assert_eq!(fs::read(&file).unwrap(), original);
    let resolved = crate::managed::resolve_legacy(
        &path,
        SERVER,
        record.command.runner_id,
        record.command.workspace_spec.as_ref().unwrap(),
        &root,
    )
    .unwrap();
    assert_eq!(resolved.as_deref(), Some(plan.path.as_path()));
    assert!(crate::managed::resolve_legacy(
        &path,
        "http://wrong-server.invalid",
        record.command.runner_id,
        record.command.workspace_spec.as_ref().unwrap(),
        &root,
    )
    .is_err());
    assert!(crate::managed::resolve_legacy(
        &path,
        SERVER,
        RunnerId::new(),
        record.command.workspace_spec.as_ref().unwrap(),
        &root,
    )
    .is_err());
    let missing = root.join("missing.db");
    assert!(crate::managed::resolve_legacy(
        &missing,
        SERVER,
        record.command.runner_id,
        record.command.workspace_spec.as_ref().unwrap(),
        &root,
    )
    .is_err());
    assert!(!missing.exists());
    let moved = root.join("temporarily-moved-repository");
    fs::rename(plan.path.parent().unwrap(), &moved).unwrap();
    assert!(crate::managed::resolve_legacy(
        &path, SERVER, record.command.runner_id,
        record.command.workspace_spec.as_ref().unwrap(), &root,
    ).is_err(), "A recorded but missing repository must not be treated as an unused project");
    fs::rename(&moved, plan.path.parent().unwrap()).unwrap();
    // The old file is now retired, not a second read authority or fallback.
    fs::write(&file, b"not consulted after migration").unwrap();
    assert_eq!(
        crate::managed::resolve(
            &journal.db,
            record.command.workspace_spec.as_ref().unwrap(),
            &root
        )
        .unwrap(),
        plan.path
    );
    let mut next = record.clone();
    next.command.id = CommandId::new();
    journal.save(&next).unwrap();
    assert_eq!(
        journal
            .db
            .query_row("SELECT count(*) FROM repositories", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        journal.record(next.command.id).unwrap().unwrap().repository,
        record.repository
    );
    drop(journal);
    let journal = Journal::open(&path, SERVER, record.command.runner_id).unwrap();
    assert_eq!(
        Journal::repository_binding(&journal.db, plan.path.parent().unwrap())
            .unwrap()
            .as_ref(),
        Some(plan)
    );
    let mut stmt = journal.db.prepare(
        "EXPLAIN QUERY PLAN SELECT path FROM repositories WHERE binding_directory=?1 AND bound=1",
    ).unwrap();
    let details = stmt
        .query_map([plan.path.parent().unwrap().to_str().unwrap()], |r| {
            r.get::<_, String>(3)
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert!(
        details
            .iter()
            .any(|d| d.contains("repository_bound_directory")),
        "{details:?}"
    );
}

#[test]
fn unrelated_record_attributes_are_refused_instead_of_dropped_after_repository_migration() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let path = root.join("runner.db");
    let record = example(&root);
    let mut raw = raw_record(&record);
    raw["unrelated_future"] = json!({"keep": ["original", null]});
    old_database(&path, &record, &raw);
    assert!(Journal::open(&path, SERVER, record.command.runner_id).is_err());
    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        13
    );
    assert_eq!(
        storage::load_record_value(&db, &record.command.id.to_string())
            .unwrap()
            .unwrap(),
        raw
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name='repositories'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn conflicts_and_unknown_attributes_roll_back_the_whole_repository_migration() {
    for kind in [
        "record",
        "sidecar",
        "source",
        "progress",
        "orphan",
        "aliased_path",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let path = root.join("runner.db");
        let mut record = example(&root);
        let file = record
            .repository
            .as_ref()
            .unwrap()
            .path
            .parent()
            .unwrap()
            .join("binding.json");
        let mut binding = serde_json::to_value(record.repository.as_ref().unwrap()).unwrap();
        if kind == "orphan" {
            record.repository.as_mut().unwrap().ready = false;
            binding["path"] = json!(file.parent().unwrap().join(CommandId::new().to_string()));
        }
        let mut raw = raw_record(&record);
        match kind {
            "record" => raw["repository"]["unknown"] = json!({"retain": "original"}),
            "sidecar" => binding["unknown"] = json!({"retain": "original"}),
            "source" => binding["source"] = json!("different"),
            "progress" => binding["attempted"] = json!(false),
            "aliased_path" => {
                raw["repository"]["path"] = json!(record
                    .repository
                    .as_ref()
                    .unwrap()
                    .path
                    .to_str()
                    .unwrap()
                    .replace(".repositories", ".repositories/."))
            }
            _ => {}
        }
        let original = serde_json::to_vec(&binding).unwrap();
        fs::write(&file, &original).unwrap();
        old_database(&path, &record, &raw);
        assert!(
            Journal::open(&path, SERVER, record.command.runner_id).is_err(),
            "{kind}"
        );
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            13
        );
        assert_eq!(
            storage::load_record_value(&db, &record.command.id.to_string())
                .unwrap()
                .unwrap(),
            raw
        );
        assert_eq!(fs::read(&file).unwrap(), original);
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='repositories'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
}

#[test]
fn binding_and_progress_are_atomic_unique_and_immutable_in_the_database() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let mut record = example(&root);
    record.repository.as_mut().unwrap().attempted = false;
    record.repository.as_mut().unwrap().ready = false;
    let journal = Journal::open(&root.join("runner.db"), SERVER, record.command.runner_id).unwrap();
    journal.save(&record).unwrap();
    let before = record.clone();
    record.repository.as_mut().unwrap().attempted = true;
    record.repository.as_mut().unwrap().ready = true;
    journal
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_binding BEFORE UPDATE OF bound ON repositories
         WHEN NEW.bound=1 BEGIN SELECT RAISE(ABORT,'injected binding failure'); END;",
        )
        .unwrap();
    assert!(journal.bind_repository(&record).is_err());
    assert_eq!(
        journal
            .record(record.command.id)
            .unwrap()
            .unwrap()
            .repository,
        before.repository
    );
    journal
        .db
        .execute_batch("DROP TRIGGER fail_binding")
        .unwrap();
    journal.bind_repository(&record).unwrap();
    assert!(!record
        .repository
        .as_ref()
        .unwrap()
        .path
        .parent()
        .unwrap()
        .join("binding.json")
        .exists());
    assert!(journal.save(&before).is_err());
    let mut stale = record.clone();
    stale.repository = None;
    assert!(journal.save(&stale).is_err());
    for sql in [
        "UPDATE repositories SET source='changed'",
        "UPDATE repositories SET path='changed'",
        "UPDATE repositories SET create_local=1",
        "UPDATE repositories SET branch='changed'",
        "UPDATE repositories SET binding_directory='changed'",
        "UPDATE repositories SET attempted=0",
        "UPDATE repositories SET ready=0",
        "UPDATE repositories SET bound=0",
        "UPDATE repositories SET ready=2",
        "UPDATE commands SET repository_path=NULL",
        "UPDATE commands SET repository_path='different'",
        "DELETE FROM repositories",
    ] {
        assert!(journal.db.execute(sql, []).is_err(), "{sql}");
    }
    let mut competing = record.clone();
    competing.command.id = CommandId::new();
    competing.repository.as_mut().unwrap().path = record
        .repository
        .as_ref()
        .unwrap()
        .path
        .parent()
        .unwrap()
        .join(competing.command.id.to_string());
    assert!(journal.bind_repository(&competing).is_err());
    assert!(journal.record(competing.command.id).unwrap().is_none());
    assert_eq!(
        journal
            .db
            .query_row("SELECT count(*) FROM repositories", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        journal
            .record(record.command.id)
            .unwrap()
            .unwrap()
            .repository,
        record.repository
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_orphan_sidecar_is_a_blocker_not_an_implicit_import() {
    use clap::Parser;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let original = example(&root);
    let plan = original.repository.as_ref().unwrap();
    let file = plan.path.parent().unwrap().join("binding.json");
    let bytes = serde_json::to_vec(plan).unwrap();
    fs::write(&file, &bytes).unwrap();
    let journal =
        Journal::open(&root.join("runner.db"), SERVER, original.command.runner_id).unwrap();
    let mut record = journal.receive(original.command.clone()).unwrap();
    let args = crate::Args::parse_from([
        "factory-runner",
        "--id",
        &original.command.runner_id.to_string(),
        "--name",
        "test",
        "--workspace-root",
        root.to_str().unwrap(),
    ]);
    let error = crate::managed::ensure_repository(&journal, &mut record, &args)
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("migrate or restore"),
        "{error:#}"
    );
    assert!(journal
        .record(record.command.id)
        .unwrap()
        .unwrap()
        .repository
        .is_none());
    assert_eq!(fs::read(&file).unwrap(), bytes);
}

#[test]
fn migration_keeps_failed_attempts_and_selects_only_the_evidenced_ready_repository() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let path = root.join("runner.db");
    let mut failed = example(&root);
    let directory = failed
        .repository
        .as_ref()
        .unwrap()
        .path
        .parent()
        .unwrap()
        .to_owned();
    failed.command.id = "00000000-0000-0000-0000-000000000001".parse().unwrap();
    failed.repository.as_mut().unwrap().path = directory.join(failed.command.id.to_string());
    failed.repository.as_mut().unwrap().ready = false;
    let mut ready = failed.clone();
    ready.command.id = "00000000-0000-0000-0000-000000000002".parse().unwrap();
    ready.repository.as_mut().unwrap().path = directory.join(ready.command.id.to_string());
    ready.repository.as_mut().unwrap().ready = true;
    let original = serde_json::to_vec(ready.repository.as_ref().unwrap()).unwrap();
    fs::write(directory.join("binding.json"), &original).unwrap();
    old_database(&path, &failed, &raw_record(&failed));
    {
        let mut db = Connection::open(&path).unwrap();
        let tx = db.transaction().unwrap();
        storage::save_legacy_record(&tx, &ready).unwrap();
        storage::replace_record_nodes(&tx, &ready.command.id.to_string(), &raw_record(&ready))
            .unwrap();
        tx.commit().unwrap();
    }
    let journal = Journal::open(&path, SERVER, ready.command.runner_id).unwrap();
    assert_eq!(
        journal
            .record(failed.command.id)
            .unwrap()
            .unwrap()
            .repository,
        failed.repository
    );
    assert_eq!(
        Journal::repository_binding(&journal.db, &directory).unwrap(),
        ready.repository
    );
    assert_eq!(
        journal
            .db
            .query_row("SELECT count(*) FROM repositories", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(fs::read(directory.join("binding.json")).unwrap(), original);
}

#[test]
fn conflicting_copies_are_not_merged_by_migration_order() {
    for first_ready in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let path = root.join("runner.db");
        let mut first = example(&root);
        first.command.id = "00000000-0000-0000-0000-000000000001".parse().unwrap();
        let plan = first.repository.as_mut().unwrap();
        plan.path = plan
            .path
            .parent()
            .unwrap()
            .join(first.command.id.to_string());
        plan.ready = first_ready;
        let mut second = first.clone();
        second.command.id = "00000000-0000-0000-0000-000000000002".parse().unwrap();
        second.repository.as_mut().unwrap().ready = !first_ready;
        old_database(&path, &first, &raw_record(&first));
        {
            let mut db = Connection::open(&path).unwrap();
            let tx = db.transaction().unwrap();
            storage::save_legacy_record(&tx, &second).unwrap();
            storage::replace_record_nodes(
                &tx,
                &second.command.id.to_string(),
                &raw_record(&second),
            )
            .unwrap();
            tx.commit().unwrap();
        }
        assert!(Journal::open(&path, SERVER, first.command.runner_id).is_err());
        let db = Connection::open(&path).unwrap();
        for record in [&first, &second] {
            assert_eq!(
                storage::load_record_value(&db, &record.command.id.to_string())
                    .unwrap()
                    .unwrap(),
                raw_record(record)
            );
        }
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            13
        );
    }
}

#[test]
fn checkpoint_repository_layouts_and_legacy_defaults_migrate_without_changing_original_files() {
    for layout in [".r", ".checkpoint-repositories", "nested"] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let path = root.join("runner.db");
        let mut record = example(&root);
        let spec = record.command.workspace_spec.as_mut().unwrap();
        let import = CheckpointImport {
            command_id: CommandId::new(), commit: "a".repeat(40),
            bundle_sha256: "b".repeat(64), bundle_bytes: 123,
        };
        let directory = root.join(".repositories").join(spec.project_id.to_string())
            .join("imports").join(import.command_id.to_string());
        fs::create_dir_all(&directory).unwrap();
        spec.setup.as_mut().unwrap().repository_source = CHECKPOINT_REPOSITORY.into();
        spec.checkpoint = Some(import);
        let plan = record.repository.as_mut().unwrap();
        plan.source = CHECKPOINT_REPOSITORY.into();
        plan.path = match layout {
            ".r" => root.join(layout).join(record.command.id.to_string().replace('-', "")),
            ".checkpoint-repositories" => root.join(layout).join(record.command.id.to_string()),
            _ => directory.join(record.command.id.to_string()),
        };
        fs::create_dir_all(&plan.path).unwrap();
        let mut binding = serde_json::to_value(&plan).unwrap();
        binding.as_object_mut().unwrap().remove("create_local");
        let original = serde_json::to_vec_pretty(&binding).unwrap();
        fs::write(directory.join("binding.json"), &original).unwrap();
        let mut raw = raw_record(&record);
        raw["repository"].as_object_mut().unwrap().remove("create_local");
        old_database(&path, &record, &raw);
        let journal = Journal::open(&path, SERVER, record.command.runner_id).unwrap();
        assert_eq!(Journal::repository_binding(&journal.db, &directory).unwrap(), record.repository);
        assert_eq!(fs::read(directory.join("binding.json")).unwrap(), original);
    }
}

#[cfg(unix)]
#[test]
fn migration_refuses_symlinked_binding_files_without_reading_or_replacing_them() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let path = root.join("runner.db");
    let record = example(&root);
    let plan = record.repository.as_ref().unwrap();
    let original = serde_json::to_vec(plan).unwrap();
    let target = root.join("unrelated-original");
    fs::write(&target, &original).unwrap();
    let link = plan.path.parent().unwrap().join("binding.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    old_database(&path, &record, &raw_record(&record));
    assert!(Journal::open(&path, SERVER, record.command.runner_id).is_err());
    assert!(fs::symlink_metadata(link).unwrap().file_type().is_symlink());
    assert_eq!(fs::read(target).unwrap(), original);
    let db = Connection::open(path).unwrap();
    assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), 13);
}
