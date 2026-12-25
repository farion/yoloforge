use super::*;
use rusqlite::params;
use serde_json::json;
use std::path::Path;

const SERVER:&str="http://harness.invalid";
fn spec(runner:RunnerId,harness:Option<serde_json::Value>)->WorkspaceSpec {
    WorkspaceSpec {
        project_id:ProjectId::new(),branch:"factory/test".into(),base_branch:"main".into(),
        checkpoint:None,target_git:None,
        setup:Some(ProjectSetup {runner_id:runner,repository_source:"/repo".into(),
            repository_path:"/repo".into(),service_registration:"".into(),harness}),
    }
}
fn plans(spec:WorkspaceSpec)->(crate::workspace::Plan,crate::target_git::Execution) {
    (crate::workspace::Plan {
        spec:spec.clone(),repository:"/repo".into(),common_dir:"/repo/.git".into(),path:"/work".into(),
        commit:"a".repeat(40),ready:false,
    },crate::target_git::Execution {
        spec,path:"/repo".into(),before:"a".repeat(40),commit:None,tag:None,push:None,
        push_url:None,expected:None,publication:crate::target_git::PushState::Fresh,
    })
}

/// Genuine v17 journal: every domain that existed then, without the harness
/// tables and projection columns added at v18.
fn legacy_v17(path:&Path,server:&str,runner:RunnerId,
    workspace:&crate::workspace::Plan,git:&crate::target_git::Execution) {
    let mut db=Connection::open(path).unwrap();
    db.execute_batch(storage::SCHEMA_DDL).unwrap();
    db.execute("INSERT INTO identity VALUES(1,?1,?2)",params![server,runner.to_string()]).unwrap();
    db.execute_batch(checkpoints::DDL).unwrap();
    db.execute_batch(repositories::DDL).unwrap();
    db.execute_batch(crate::hosting::receipts::DDL).unwrap();
    db.execute_batch(operations::DDL).unwrap();
    db.execute_batch(observations::DDL).unwrap();
    let tx=db.transaction().unwrap();
    // Seed the pinned rows on the temporary v18 harness shape, then strip
    // exactly the harness additions so the migration below runs for real.
    tx.execute_batch(harnesses::DDL).unwrap();
    storage::save_workspace(&tx,"stream",workspace).unwrap();
    storage::save_target_git(&tx,"command",git).unwrap();
    remove_harness_schema_for_test(&tx);
    tx.execute_batch("PRAGMA user_version=17").unwrap();
    tx.commit().unwrap();
}

#[test]
fn pinned_harness_round_trips_all_supported_shapes_without_documents() {
    for harness in [None,Some(json!({})),Some(json!({"instructions":[]})),Some(json!({"mcp":{}})),
        Some(json!({"instructions":["a","原始\u{0}路径","a"],"mcp":{"servers":{}}}))] {
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path().join("journal");
        let runner=RunnerId::new();
        let journal=Journal::open(&path,SERVER,runner).unwrap();
        let (workspace,git)=plans(spec(runner,harness));
        journal.save_workspace_plan("stream",&workspace).unwrap();
        journal.save_target_git_execution("command",&git).unwrap();
        drop(journal);
        let journal=Journal::open(&path,SERVER,runner).unwrap();
        assert_eq!(storage::load_workspace(&journal.db,"stream").unwrap().unwrap().spec,workspace.spec);
        assert_eq!(storage::load_target_git(&journal.db,"command").unwrap().unwrap().spec,git.spec);
        journal.save_workspace_plan("stream",&workspace).unwrap();
        journal.save_target_git_execution("command",&git).unwrap();
        let mut changed=workspace.clone();
        changed.spec.setup.as_mut().unwrap().harness=Some(json!({"instructions":["different"]}));
        assert!(journal.save_workspace_plan("stream",&changed).is_err());
        let mut changed=git.clone();
        changed.spec.setup.as_mut().unwrap().harness=Some(json!({"instructions":["different"]}));
        assert!(journal.save_target_git_execution("command",&changed).is_err());
    }
}

#[test]
fn harness_child_failure_rolls_back_both_workspace_and_git_identity() {
    let temp=tempfile::tempdir().unwrap();
    let runner=RunnerId::new();
    let journal=Journal::open(&temp.path().join("journal"),SERVER,runner).unwrap();
    let (workspace,mut git)=plans(spec(runner,Some(json!({"instructions":["a","b"]}))));
    // Distinct specs force both saves to insert their own harness rows.
    git.spec.branch="factory/git-test".into();
    journal.db.execute_batch(
        "CREATE TEMP TRIGGER fail_harness BEFORE INSERT ON workspace_spec_harness_instructions
         WHEN NEW.position=1 BEGIN SELECT RAISE(ABORT,'injected harness failure'); END").unwrap();
    assert!(journal.save_workspace_plan("stream",&workspace).is_err());
    assert!(journal.save_target_git_execution("command",&git).is_err());
    assert!(storage::load_workspace(&journal.db,"stream").unwrap().is_none());
    assert!(storage::load_target_git(&journal.db,"command").unwrap().is_none());
}

#[test]
fn journal_17_upgrade_preserves_pinned_empty_harness_and_optional_native_configuration() {
    for harness in [None,Some(json!({}))] {
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path().join("journal");
        let runner=RunnerId::new();
        let (workspace,git)=plans(spec(runner,harness));
        legacy_v17(&path,SERVER,runner,&workspace,&git);
        let journal=Journal::open(&path,SERVER,runner).unwrap();
        assert_eq!(storage::load_workspace(&journal.db,"stream").unwrap().unwrap().spec,workspace.spec);
        assert_eq!(storage::load_target_git(&journal.db,"command").unwrap().unwrap().spec,git.spec);
    }
}
