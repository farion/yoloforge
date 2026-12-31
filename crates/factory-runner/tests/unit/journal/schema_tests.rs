use super::*;
use rusqlite::types::Value;
use std::collections::BTreeMap;

const SERVER: &str = "http://schema.invalid";

// 36 differs from 37 only by measurement storage and the two import columns.
// Seed historical data through the current typed writer, never an old codec.
pub(super) fn prepare_supported(journal: &Journal, version: u32) {
    assert!(matches!(version, 36..=41));
    journal
        .db
        .execute_batch("ALTER TABLE identity DROP COLUMN last_registration;")
        .unwrap();
    if version == 40 {
        journal
            .db
            .execute_batch("ALTER TABLE chat_checkout_turns DROP COLUMN unfinished_contents;")
            .unwrap();
    } else if version < 40 {
        journal
            .db
            .execute_batch("DROP TABLE chat_checkout_turns;")
            .unwrap();
    }
    if version < 39 {
        journal
            .db
            .execute_batch(
                "ALTER TABLE command_inputs DROP COLUMN agent_reasoning_variant;
            ALTER TABLE checkpoint_operations DROP COLUMN reasoning_variant;",
            )
            .unwrap();
    }
    if version == 36 {
        journal
            .db
            .execute_batch(
                "DROP TABLE statistics_local_files;
            DROP TABLE statistics_local_states; DROP TABLE statistics_discovery;
            ALTER TABLE statistics_sessions DROP COLUMN import_error;
            ALTER TABLE statistics_sessions DROP COLUMN import_registration;",
            )
            .unwrap();
    }
    journal
        .db
        .pragma_update(None, "user_version", version)
        .unwrap();
}

fn version(db: &Connection) -> u32 {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap()
}

fn layout(db: &Connection) -> BTreeMap<String, Vec<String>> {
    let names = db
        .prepare(
            "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%'
        ORDER BY name",
        )
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    names
        .into_iter()
        .map(|name| {
            let columns = db
                .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
                .unwrap()
                .query_map([&name], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            (name, columns)
        })
        .collect()
}

fn contents(
    db: &Connection,
    tables: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<Vec<Value>>> {
    tables
        .iter()
        .map(|(name, columns)| {
            let names = columns
                .iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(",");
            let mut stmt = db
                .prepare(&format!("SELECT {names} FROM \"{name}\" ORDER BY rowid"))
                .unwrap();
            let rows = stmt
                .query_map([], |row| {
                    (0..columns.len())
                        .map(|index| row.get(index))
                        .collect::<rusqlite::Result<Vec<Value>>>()
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            (name.clone(), rows)
        })
        .collect()
}

#[test]
fn fresh_schema_is_current_without_old_initialization_or_conversion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, &format!("{SERVER}/"), runner).unwrap();
    assert_eq!(version(&journal.db), SCHEMA_VERSION);
    let tables = layout(&journal.db);
    for (name, column) in [
        ("identity", "last_registration"),
        ("chat_checkout_turns", "unfinished_contents"),
        ("command_inputs", "agent_reasoning_variant"),
        ("checkpoint_operations", "reasoning_variant"),
    ] {
        assert!(
            tables[name].iter().any(|field| field == column),
            "{name}.{column}"
        );
    }
    for name in tables.keys() {
        assert!(
            !name.ends_with("_v19")
                && name != "command_nodes"
                && name != "workspace_harness_instructions"
                && name != "git_harness_instructions",
            "{name}"
        );
    }
    assert_eq!(
        journal
            .db
            .query_row("SELECT server FROM identity", [], |r| r.get::<_, String>(0))
            .unwrap(),
        SERVER
    );
    assert_eq!(
        journal
            .db
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, u32>(
                0
            ))
            .unwrap(),
        0
    );
}

#[test]
fn unsupported_versions_are_rejected_before_lock_wal_or_schema_mutation() {
    for old in (1..36).chain([SCHEMA_VERSION + 1, 65535, i32::MAX as u32]) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE original(value BLOB); INSERT INTO original VALUES(X'00ff');
            PRAGMA journal_mode=DELETE;",
        )
        .unwrap();
        db.pragma_update(None, "user_version", old).unwrap();
        drop(db);
        let before = std::fs::read(&path).unwrap();
        let error = Journal::open(&path, SERVER, RunnerId::new())
            .err()
            .unwrap()
            .to_string();
        assert!(
            error.contains(if old > SCHEMA_VERSION {
                "too new"
            } else {
                "unsupported"
            }),
            "{old}: {error}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), before, "{old}");
        assert!(!path.with_extension("lock").exists());
        assert!(!std::path::PathBuf::from(format!("{}-wal", path.display())).exists());
        assert!(!std::path::PathBuf::from(format!("{}-shm", path.display())).exists());
    }
}

#[test]
fn schema_zero_requires_a_truly_empty_database() {
    for ddl in [
        "CREATE TABLE original(value BLOB);",
        "CREATE VIEW original AS SELECT 1;",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(ddl).unwrap();
        drop(db);
        let before = std::fs::read(&path).unwrap();
        let error = Journal::open(&path, SERVER, RunnerId::new())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("schema 0 is not empty"), "{error}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(!path.with_extension("lock").exists());
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty");
    drop(Connection::open(&path).unwrap());
    assert_eq!(
        version(&Journal::open(&path, SERVER, RunnerId::new()).unwrap().db),
        SCHEMA_VERSION
    );
}

#[test]
fn existing_identity_is_checked_before_upgrade_or_wal() {
    for old in [36, 37, 38, 39, 40] {
        for wrong_server in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("journal");
            let runner = RunnerId::new();
            let db = Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE identity(id INTEGER PRIMARY KEY,server TEXT,runner TEXT);",
            )
            .unwrap();
            db.execute(
                "INSERT INTO identity VALUES(1,?1,?2)",
                params![SERVER, runner.to_string()],
            )
            .unwrap();
            db.pragma_update(None, "user_version", old).unwrap();
            drop(db);
            let before = std::fs::read(&path).unwrap();
            let error = Journal::open(
                &path,
                if wrong_server { "http://other" } else { SERVER },
                if wrong_server {
                    runner
                } else {
                    RunnerId::new()
                },
            )
            .err()
            .unwrap()
            .to_string();
            assert!(error.contains("different runner or server"), "{error}");
            assert_eq!(std::fs::read(&path).unwrap(), before);
            assert!(!path.with_extension("lock").exists());
        }
    }
}

#[test]
fn bridge_preserves_every_original_cell_statistics_cursor_and_terminal_receipt() {
    for old in 36..=41 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let runner = RunnerId::new();
        let journal = Journal::open(&path, SERVER, runner).unwrap();
        let mut record = journal
            .receive(RunnerCommand {
                id: CommandId::new(),
                stream_id: StreamId::new(),
                runner_id: runner,
                intent_key: None,
                ownership_epoch: u64::MAX,
                kind: CommandKind::CheckOpenCode,
                state: CommandState::Succeeded,
                result: None,
                workspace_spec: None,
                agent_spec: None,
                agent_progress: None,
                created_unix_ms: u64::MAX,
            })
            .unwrap();
        record.result = Some(OpenCodeStatus::NotConfigured.into());
        record.reported = true;
        record.archive.finished = true;
        record.target_git_started = true;
        journal.save(&record).unwrap();
        journal
            .db
            .execute(
                "INSERT INTO statistics_sessions VALUES('session',?1,'parent',?2,?2,?2,
            'children',?2,'original/path',?2,1,'original error','registration')",
                params![
                    record.command.id.to_string(),
                    executions::unsigned(u64::MAX)
                ],
            )
            .unwrap();
        journal
            .db
            .execute(
                "INSERT INTO session_interrupt_attempts VALUES(?1,?2,3.5)",
                params![RequestId::new().to_string(), record.command.id.to_string()],
            )
            .unwrap();
        journal
            .db
            .execute(
                "INSERT INTO cancelled_initial_prompts VALUES(?1)",
                [record.command.id.to_string()],
            )
            .unwrap();
        journal
            .db
            .execute(
                "INSERT INTO failed_inbox_cancellations VALUES(?1)",
                [record.command.id.to_string()],
            )
            .unwrap();
        if old == 37 {
            journal.db.execute_batch("INSERT INTO statistics_local_states VALUES('hash',0,X'00000000');
                INSERT INTO statistics_local_files VALUES('scope','file','order',1,'hash','order',1,'hash','revision');
                UPDATE statistics_discovery SET after_rowid=123;").unwrap();
        }
        prepare_supported(&journal, old);
        let tables = layout(&journal.db);
        let before = contents(&journal.db, &tables);
        let original = serde_json::to_value(&record).unwrap();
        drop(journal);
        for _ in 0..2 {
            let journal = Journal::open(&path, SERVER, runner).unwrap();
            assert_eq!(version(&journal.db), SCHEMA_VERSION);
            assert_eq!(contents(&journal.db, &tables), before);
            assert_eq!(
                serde_json::to_value(journal.record(record.command.id).unwrap().unwrap()).unwrap(),
                original
            );
            assert!(journal.unreported().unwrap().is_empty());
            assert!(journal.initial_prompt_cancelled(record.command.id).unwrap());
            assert_eq!(
                journal
                    .session_interrupt_generation(record.command.id)
                    .unwrap(),
                1
            );
        }
    }
}

#[test]
fn replacement_registration_is_bound_to_the_exclusively_locked_journal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, SERVER, runner).unwrap();
    assert_eq!(journal.previous_registration().unwrap(), None);
    let id = RegistrationId::new();
    journal.remember_registration(id).unwrap();
    assert!(Journal::open(&path, SERVER, runner).is_err());
    drop(journal);
    assert!(Journal::open(&path, SERVER, RunnerId::new()).is_err());
    assert_eq!(
        Journal::open(&path, SERVER, runner)
            .unwrap()
            .previous_registration()
            .unwrap(),
        Some(id)
    );
}

#[test]
fn failed_bridge_ddl_rolls_back_without_advancing_the_fence() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE identity(id INTEGER PRIMARY KEY,server TEXT,runner TEXT);
        CREATE TABLE statistics_local_files(original BLOB);
        INSERT INTO statistics_local_files VALUES(X'00ff'); PRAGMA user_version=36;",
    )
    .unwrap();
    db.execute(
        "INSERT INTO identity VALUES(1,?1,?2)",
        params![SERVER, RunnerId::new().to_string()],
    )
    .unwrap();
    let tables = layout(&db);
    let before = contents(&db, &tables);
    {
        let tx = db.transaction().unwrap();
        assert!(schema::install(&tx, 36, SERVER, RunnerId::new()).is_err());
    }
    assert_eq!(version(&db), 36);
    assert_eq!(layout(&db), tables);
    assert_eq!(contents(&db, &tables), before);
}
