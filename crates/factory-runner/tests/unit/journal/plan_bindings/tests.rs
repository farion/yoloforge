use super::super::{command_inputs, harnesses, storage};
use factory_core::*;
use rusqlite::{params, Connection};
use serde_json::json;

fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(storage::SCHEMA_DDL).unwrap();
    db.execute_batch(harnesses::DDL).unwrap();
    db.execute_batch(command_inputs::DDL).unwrap();
    db.execute_batch("PRAGMA user_version=18;").unwrap();
    db
}

fn spec(harness: Option<serde_json::Value>, resume: bool) -> WorkspaceSpec {
    WorkspaceSpec {
        project_id: ProjectId::new(),
        branch: "factory/test".into(),
        base_branch: "main".into(),
        checkpoint: Some(CheckpointImport {
            command_id: CommandId::new(),
            commit: "a".repeat(40),
            bundle_sha256: "b".repeat(64),
            bundle_bytes: 42,
        }),
        setup: Some(ProjectSetup {
            runner_id: RunnerId::new(),
            repository_source: "/repo".into(),
            repository_path: "/repo".into(),
            service_registration: "registration".into(),
            harness,
        }),
        target_git: Some(TargetGitPlan {
            resume,
            commit: true,
            commit_message: Some("message".into()),
            tag: Some(TargetTag::Named { name: "v1".into() }),
            push: true,
            remote: Some("origin".into()),
        }),
    }
}

fn workspace(spec: WorkspaceSpec, path: &str) -> crate::workspace::Plan {
    crate::workspace::Plan {
        spec,
        repository: "/repo".into(),
        common_dir: "/repo/.git".into(),
        path: path.into(),
        commit: "c".repeat(40),
        ready: true,
    }
}

fn execution(spec: WorkspaceSpec, path: &str) -> crate::target_git::Execution {
    crate::target_git::Execution {
        spec,
        path: path.into(),
        before: "d".repeat(40),
        commit: Some("e".repeat(40)),
        tag: Some("v1".into()),
        push: Some(("origin".into(), "refs/heads/main".into())),
        push_url: Some("https://example.invalid/repo".into()),
        expected: Some("f".repeat(40)),
        publication: crate::target_git::PushState::Retryable {
            baseline: Some("g".repeat(40)),
        },
    }
}

fn migrate(db: &mut Connection) {
    let tx = db.transaction().unwrap();
    super::migrate(&tx).unwrap();
    tx.commit().unwrap();
}

fn columns(db: &Connection, table: &str) -> Vec<String> {
    let mut statement = db.prepare(&format!("PRAGMA table_info({table})")).unwrap();
    statement
        .query_map([], |row| row.get(1))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn spec_ids(db: &Connection, stream: &str, git: &str) -> (String, String) {
    db.query_row(
        "SELECT (SELECT spec_id FROM workspaces WHERE stream_id=?1),
            (SELECT spec_id FROM target_git_executions WHERE id=?2)",
        params![stream, git],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap()
}

#[test]
fn migration_binds_shared_versions_and_preserves_operation_facts() {
    let mut db = database();
    let shared = spec(
        Some(json!({"instructions":["AGENTS.md","原始\u{0}路径"],"mcp":{"servers":{}}})),
        false,
    );
    let workspace = workspace(shared.clone(), "/work");
    let execution = execution(shared, "/repo");
    {
        let tx = db.transaction().unwrap();
        storage::save_workspace_legacy(&tx, "stream/1", &workspace).unwrap();
        storage::save_target_git_legacy(&tx, "command/1", &execution).unwrap();
        tx.commit().unwrap();
    }

    migrate(&mut db);

    // No command record exists: the historical version is retained.
    let versions: i64 = db
        .query_row("SELECT COUNT(*) FROM workspace_specs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(versions, 1);
    let (workspace_spec, git_spec) = spec_ids(&db, "stream/1", "command/1");
    assert_eq!(workspace_spec, git_spec);

    let loaded_workspace = storage::load_workspace_v19(&db, "stream/1").unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&loaded_workspace).unwrap(),
        serde_json::to_value(&workspace).unwrap()
    );
    let loaded_git = storage::load_target_git_v19(&db, "command/1").unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&loaded_git).unwrap(),
        serde_json::to_value(&execution).unwrap()
    );

    // Operation columns remain; every duplicated spec column is gone.
    for column in ["repository", "common_dir", "path", "commit_oid", "ready", "spec_id"] {
        assert!(columns(&db, "workspaces").contains(&column.to_string()), "{column}");
    }
    for column in ["project_id", "branch", "base_branch", "checkpoint_command",
        "checkpoint_commit", "checkpoint_sha256", "checkpoint_bytes", "setup_runner",
        "setup_source", "setup_path", "setup_registration", "setup_harness_enabled",
        "git_present", "git_resume", "git_commit", "git_commit_message", "git_tag_kind",
        "git_tag_name", "git_push", "git_remote",
        "harness_instructions_present", "harness_mcp_present", "harness_servers_present"] {
        assert!(!columns(&db, "workspaces").contains(&column.to_string()), "{column}");
        assert!(!columns(&db, "target_git_executions").contains(&column.to_string()), "{column}");
    }
    for column in ["path","before_oid","commit_oid","tag","push_remote","push_ref","push_url",
        "expected","pub_state","pub_baseline","spec_id"] {
        assert!(columns(&db, "target_git_executions").contains(&column.to_string()), "{column}");
    }
    let harness_tables: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table'
             AND name IN ('workspace_harness_instructions','git_harness_instructions')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(harness_tables, 0);
}

#[test]
fn normalized_git_resume_plan_keeps_its_own_version() {
    let mut db = database();
    let received = spec(None, true);
    let mut normalized = received.clone();
    normalized.target_git.as_mut().unwrap().resume = false;
    let workspace = workspace(received, "/work");
    let execution = execution(normalized, "/repo");
    {
        let tx = db.transaction().unwrap();
        storage::save_workspace_legacy(&tx, "stream/2", &workspace).unwrap();
        storage::save_target_git_legacy(&tx, "command/2", &execution).unwrap();
        tx.commit().unwrap();
    }

    migrate(&mut db);

    let versions: i64 = db
        .query_row("SELECT COUNT(*) FROM workspace_specs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(versions, 2);
    let (workspace_spec, git_spec) = spec_ids(&db, "stream/2", "command/2");
    assert_ne!(workspace_spec, git_spec);
    assert!(storage::load_workspace_v19(&db, "stream/2")
        .unwrap()
        .unwrap()
        .spec
        .target_git
        .unwrap()
        .resume);
    assert!(!storage::load_target_git_v19(&db, "command/2")
        .unwrap()
        .unwrap()
        .spec
        .target_git
        .unwrap()
        .resume);
}

#[test]
fn dispatch_uses_legacy_columns_before_19_and_spec_binding_afterwards() {
    let mut db = database();
    let plan = workspace(spec(Some(json!({"instructions":["AGENTS.md"]})), false), "/work");
    {
        let tx = db.transaction().unwrap();
        storage::save_workspace(&tx, "stream/3", &plan).unwrap();
        tx.commit().unwrap();
    }
    assert!(columns(&db, "workspaces").contains(&"project_id".to_string()));

    migrate(&mut db);
    db.execute_batch("PRAGMA user_version=19").unwrap();
    assert!(!columns(&db, "workspaces").contains(&"project_id".to_string()));

    let tx = db.transaction().unwrap();
    storage::save_workspace(&tx, "stream/3", &plan).unwrap();
    let mut changed = plan.clone();
    changed.spec.branch = "other".into();
    assert!(storage::save_workspace(&tx, "stream/3", &changed).is_err());
    tx.rollback().unwrap();

    let loaded = storage::load_workspace(&db, "stream/3").unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&loaded).unwrap(),
        serde_json::to_value(&plan).unwrap()
    );
}
