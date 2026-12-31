use super::{Journal, Record};
use crate::managed::Plan;
use factory_core::*;
use serde_json::json;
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
            "ownership_epoch": 1, "kind": "prepare_workspace", "state": "accepted", "created_unix_ms": 1,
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
    })).unwrap()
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
