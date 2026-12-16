//! Test-only construction of genuine journal v12-v18 baselines.
//!
//! A test must migrate from the schema that actually existed at that version.
//! Opening a current journal and lowering `PRAGMA user_version` leaves later
//! tables, columns and triggers behind, so a missing or reordered migration can
//! pass unnoticed. This helper starts from the v12 base schema and adds only
//! the domains that had already been migrated at the requested version.
use super::{checkpoints, observations, operations, repositories, storage, Record};
use crate::hosting::receipts;
use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use std::path::Path;

/// Build journal `version` (12..=18) with `record` stored in the legacy tree.
///
/// `tree` is the record tree the test wants to keep as legacy data. Domains
/// already migrated at `version` are written to their typed tables and removed
/// from the tree, exactly like the original migrations did.
pub(crate) fn legacy_journal(
    path: &Path,
    version: u32,
    server: &str,
    record: &Record,
    tree: &serde_json::Value,
) -> Result<Connection> {
    assert!((12..=18).contains(&version), "journal baseline version");
    let mut db = Connection::open(path)?;
    // Fixture migrations create the same predicate indexes as Journal::open.
    // Register their deterministic SQL functions before any schema changes.
    super::predicates::register(&db)?;
    db.execute_batch("PRAGMA foreign_keys=ON;")?;
    db.execute_batch(storage::SCHEMA_DDL)?;
    db.execute(
        "INSERT INTO identity VALUES(1,?1,?2)",
        params![
            server.trim_end_matches('/'),
            record.command.runner_id.to_string()
        ],
    )?;
    let tx = db.transaction()?;
    storage::save_legacy_record(&tx, record)?;
    let mut tree = tree.clone();
    let fields = tree
        .as_object_mut()
        .context("Legacy record tree must be an object")?;
    if version >= 13 {
        tx.execute_batch(checkpoints::DDL)?;
        checkpoints::save(&tx, record)?;
        fields.remove("checkpoint");
    }
    if version >= 14 {
        tx.execute_batch(repositories::DDL)?;
        repositories::save(&tx, record)?;
        fields.remove("repository");
    }
    if version >= 15 {
        tx.execute_batch(receipts::DDL)?;
    }
    if version >= 16 {
        tx.execute_batch(operations::DDL)?;
        operations::save(&tx, record)?;
        for field in ["container_actions", "removals", "compactions"] {
            fields.remove(field);
        }
    }
    if version >= 17 {
        tx.execute_batch(observations::DDL)?;
        observations::save(&tx, record)?;
        fields.remove("excerpt");
    }
    if version >= 18 {
        tx.execute_batch(super::harnesses::DDL)?;
    }
    storage::replace_record_nodes(&tx, &record.command.id.to_string(), &tree)?;
    tx.execute_batch(&format!("PRAGMA user_version={version}"))?;
    tx.commit()?;
    Ok(db)
}

#[test]
fn v1_negative_zero_survives_typed_migration_and_disk_reopen() {
    use factory_core::*;
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("negative-zero.db");
    let runner = RunnerId::new();
    let id = CommandId::new();
    let command: RunnerCommand = serde_json::from_value(json!({
        "id":id,"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1
    })).unwrap();
    let raw = json!({
        "command":command,
        "ack_request":RequestId::new(),"result_request":RequestId::new(),
        "result":null,"reported":false,
        "question_snapshot":[{
            "external_id":"signed-zero","kind":"form",
            "payload":{"id":"signed-zero","sessionID":command.session_id(),
                "fields":[{"key":"number","type":"number","default":-0.0}]}
        }]
    });
    let original = raw.to_string();
    assert!(original.contains("\"default\":-0.0"));
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE identity(id INTEGER PRIMARY KEY,server TEXT,runner TEXT);
            CREATE TABLE commands(id TEXT PRIMARY KEY,data TEXT); PRAGMA user_version=1;").unwrap();
        db.execute("INSERT INTO identity VALUES(1,?1,?2)",params!["http://zero.invalid",runner.to_string()]).unwrap();
        db.execute("INSERT INTO commands VALUES(?1,?2)",params![id.to_string(),original]).unwrap();
    }
    // Identity rejection occurs after migrations but must roll everything back,
    // including the temporary marker and the untouched original JSON bytes.
    assert!(super::Journal::open(&path,"http://wrong.invalid",runner).is_err());
    {
        let db = Connection::open(&path).unwrap();
        assert_eq!(db.query_row("SELECT data FROM commands",[],|r|r.get::<_,String>(0)).unwrap(),original);
        assert_eq!(db.query_row("PRAGMA user_version",[],|r|r.get::<_,u32>(0)).unwrap(),1);
        assert_eq!(db.query_row("SELECT count(*) FROM sqlite_master WHERE name='command_nodes'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
    for _ in 0..2 {
        let journal = super::Journal::open(&path,"http://zero.invalid",runner).unwrap();
        let record = journal.record(id).unwrap().unwrap();
        let payload = &record.question_snapshot.as_ref().unwrap()[0].payload;
        assert_eq!(payload["fields"][0]["default"].as_f64().unwrap().to_bits(),(-0.0f64).to_bits());
        assert!(serde_json::to_string(payload).unwrap().contains("\"default\":-0.0"));
        assert_eq!(journal.db.query_row("PRAGMA user_version",[],|r|r.get::<_,u32>(0)).unwrap(),super::SCHEMA_VERSION);
        assert_eq!(journal.db.query_row("SELECT count(*) FROM sqlite_master WHERE name='command_nodes'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
}

#[test]
fn legacy_tree_without_float_marker_remains_readable_and_rewrite_is_atomic() {
    use factory_core::*;
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old-tree.db");
    let record: Record = serde_json::from_value(json!({
        "command":{"id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"check_open_code","state":"pending","created_unix_ms":1},
        "ack_request":RequestId::new(),"result_request":RequestId::new(),"result":null,"reported":false
    })).unwrap();
    let mut raw = serde_json::to_value(&record).unwrap();
    raw["legacy_float"] = json!(0.0);
    let mut db = legacy_journal(&path,12,"http://zero.invalid",&record,&raw).unwrap();
    db.execute_batch("ALTER TABLE command_nodes DROP COLUMN float_negative_zero").unwrap();
    let key = record.command.id.to_string();
    assert_eq!(storage::load_record_value(&db,&key).unwrap().unwrap().to_string(),raw.to_string());
    let mut changed = raw.clone();
    changed["legacy_float"] = json!(-0.0);
    {
        let tx = db.transaction().unwrap();
        storage::replace_record_nodes(&tx,&key,&changed).unwrap();
        tx.rollback().unwrap();
    }
    assert_eq!(db.query_row("SELECT count(*) FROM pragma_table_info('command_nodes') WHERE name='float_negative_zero'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    assert_eq!(storage::load_record_value(&db,&key).unwrap().unwrap().to_string(),raw.to_string());
    let tx = db.transaction().unwrap();
    storage::replace_record_nodes(&tx,&key,&changed).unwrap();
    tx.commit().unwrap();
    drop(db);
    let db = Connection::open(&path).unwrap();
    let loaded = storage::load_record_value(&db,&key).unwrap().unwrap();
    assert_eq!(loaded["legacy_float"].as_f64().unwrap().to_bits(),(-0.0f64).to_bits());
    assert_eq!(loaded.to_string(),changed.to_string());
}

/// Typed domain rows that existed before a migration attempt. Comparing this
/// snapshot after rollback proves earlier migrations were not discarded.
pub(super) fn typed_domain_rows(db: &Connection) -> Vec<(String, i64)> {
    let mut stmt = db
        .prepare(
            "SELECT name FROM sqlite_master WHERE type='table'
             AND name IN ('checkpoint_operations','repositories','operation_receipts',
                          'hosting_publications','session_observations') ORDER BY name",
        )
        .unwrap();
    let names = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    names
        .into_iter()
        .map(|name| {
            let count = db
                .query_row(&format!("SELECT count(*) FROM {name}"), [], |r| r.get(0))
                .unwrap();
            (name, count)
        })
        .collect()
}
