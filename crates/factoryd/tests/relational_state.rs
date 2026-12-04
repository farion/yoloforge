//! Requires an explicitly authorized disposable TEST_DATABASE_URL.
//! These tests do not start a database or connect to a production instance.
use factoryd::database::{params, Connection};
use serde_json::json;

const MIGRATION: &str = include_str!("../postgres/071_relational_state.sql");

fn legacy() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = Connection::open_test(dir.path().join("relational-state")).unwrap();
    db.execute_batch(
        "CREATE TABLE session_closures (
            root_command_id text PRIMARY KEY, data text NOT NULL);
         CREATE TABLE input_purges (
            ticket_id text PRIMARY KEY, cleanup_cursor text);",
    )
    .unwrap();
    (dir, db)
}

fn closure() -> serde_json::Value {
    json!({
        "root_command_id":"root", "request_id":"request", "last_command_id":"last",
        "session_id":"session", "reason":"Abgeschlossen — geprüft\nzweite Zeile",
        "closed_unix_ms":1796341350013_u64
    })
}

#[test]
fn relational_state_migration_preserves_values_and_removes_json_sources() {
    let (_dir, mut db) = legacy();
    db.execute(
        "INSERT INTO session_closures VALUES($1,$2)",
        params!["root", closure().to_string()],
    )
    .unwrap();
    db.execute_batch(
        "INSERT INTO input_purges VALUES
        ('fresh',NULL),('resuming','{\"phase\":12,\"item\":299,\"after\":9876543210}')",
    )
    .unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch(MIGRATION).unwrap();
    tx.commit().unwrap();
    let values = db
        .query_row(
            "SELECT root_command_id,request_id,last_command_id,session_id,reason,closed_unix_ms
         FROM session_closures",
            [],
            |r| {
                Ok(json!({
                    "root_command_id": r.get::<_,String>(0)?,
                    "request_id": r.get::<_,String>(1)?,
                    "last_command_id": r.get::<_,String>(2)?,
                    "session_id": r.get::<_,String>(3)?,
                    "reason": r.get::<_,String>(4)?,
                    "closed_unix_ms": r.get::<_,u64>(5)?
                }))
            },
        )
        .unwrap();
    assert_eq!(values, closure());
    for (ticket, expected) in [
        ("fresh", (0, 0, 0)),
        ("resuming", (12, 299, 9876543210_u64)),
    ] {
        let actual: (u64,u64,u64) = db.query_row(
            "SELECT cleanup_phase,cleanup_item,cleanup_after FROM input_purges WHERE ticket_id=$1",
            [ticket], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
        ).unwrap();
        assert_eq!(actual, expected);
    }
    let sources: u64 = db
        .query_row(
            "SELECT count(*) FROM information_schema.columns WHERE table_schema=current_schema()
         AND ((table_name='session_closures' AND column_name='data')
           OR (table_name='input_purges' AND column_name='cleanup_cursor'))",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sources, 0);
}

#[test]
fn relational_state_migration_rolls_back_without_discarding_unknown_fields() {
    for bad_cursor in [false, true] {
        let (_dir, mut db) = legacy();
        let mut original = closure();
        if !bad_cursor {
            original["unmodeled"] = json!("must survive");
        }
        db.execute(
            "INSERT INTO session_closures VALUES($1,$2)",
            params!["root", original.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO input_purges VALUES('ticket',$1)",
            [if bad_cursor {
                r#"{"phase":1,"item":2,"after":3,"unmodeled":4}"#
            } else {
                r#"{"phase":1,"item":2,"after":3}"#
            }],
        )
        .unwrap();
        {
            let tx = db.transaction().unwrap();
            assert!(tx.execute_batch(MIGRATION).is_err());
            // Drop rolls back even when closure conversion already succeeded.
        }
        let preserved: String = db
            .query_row("SELECT data FROM session_closures", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&preserved).unwrap(),
            original
        );
        assert!(db
            .query_row("SELECT cleanup_cursor FROM input_purges", [], |r| r
                .get::<_, String>(0))
            .is_ok());
    }
}

const PURGES: &str = include_str!("../postgres/071_relational_purges.sql");

#[test]
fn purge_job_migration_preserves_order_duplicates_and_empty_jobs() {
    let (_dir, mut db) = legacy();
    db.execute_batch("CREATE TABLE input_purge_jobs(
        request_id text PRIMARY KEY,ticket_id text NOT NULL,runner_id text NOT NULL,data text NOT NULL)"
    ).unwrap();
    let commands = vec![
        json!({"id":"second","root":"root","ownership_epoch":7,"may_have_session":true}),
        json!({"id":"first","root":"root","ownership_epoch":2,"may_have_session":false}),
        json!({"id":"second","root":"root","ownership_epoch":8,"may_have_session":true}),
    ];
    for (request, values) in [("populated", commands), ("empty", vec![])] {
        let job = json!({"request_id":request,"ticket_id":"ticket","runner_id":"runner","commands":values});
        db.execute(
            "INSERT INTO input_purge_jobs VALUES($1,'ticket','runner',$2)",
            params![request, job.to_string()],
        )
        .unwrap();
    }
    let tx = db.transaction().unwrap();
    tx.execute_batch(PURGES).unwrap();
    tx.commit().unwrap();
    let mut statement = db
        .prepare(
            "SELECT command_id,ownership_epoch,may_have_session
        FROM input_purge_job_commands WHERE request_id='populated' ORDER BY position",
        )
        .unwrap();
    let commands = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u64>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        commands,
        vec![
            ("second".into(), 7, true),
            ("first".into(), 2, false),
            ("second".into(), 8, true)
        ]
    );
    let count: u64 = db
        .query_row("SELECT count(*) FROM input_purge_jobs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 2);
    assert!(db
        .prepare("SELECT data FROM input_purge_jobs")
        .unwrap()
        .query_row([], |r| r.get::<_, String>(0))
        .is_err());
}

#[test]
fn purge_job_migration_rejects_unknown_command_fields_without_loss() {
    let (_dir, mut db) = legacy();
    db.execute_batch("CREATE TABLE input_purge_jobs(
        request_id text PRIMARY KEY,ticket_id text NOT NULL,runner_id text NOT NULL,data text NOT NULL)"
    ).unwrap();
    let original = json!({"request_id":"request","ticket_id":"ticket","runner_id":"runner",
        "commands":[{"id":"command","root":"root","ownership_epoch":1,
            "may_have_session":true,"unmodeled":"retain"}]})
    .to_string();
    db.execute(
        "INSERT INTO input_purge_jobs VALUES('request','ticket','runner',$1)",
        [&original],
    )
    .unwrap();
    {
        let tx = db.transaction().unwrap();
        assert!(tx.execute_batch(PURGES).is_err());
    }
    let retained: String = db
        .query_row("SELECT data FROM input_purge_jobs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(retained, original);
}

#[test]
fn runtime_binding_migration_preserves_identity_and_refuses_unknown_native_fields() {
    let migration = include_str!("../postgres/071_relational_bindings.sql");
    for unsupported in [false, true] {
        let (_dir, mut db) = legacy();
        db.execute_batch(
            "CREATE TABLE runtime_bindings(command_id text PRIMARY KEY,data text NOT NULL)",
        )
        .unwrap();
        let mut original = json!({"command_id":"command","stream_id":"stream","runner_id":"runner",
            "ownership_epoch":19,"runtime":{"container_id":"a".repeat(64),"started_at":"2026-12-04T12:34:56Z"},
            "daemon_id":"daemon","endpoint":"http://127.0.0.1:1234","workspace":"/work/ä"});
        if unsupported {
            original["runtime"]["unmodeled"] = json!("preserve");
        }
        db.execute(
            "INSERT INTO runtime_bindings VALUES('command',$1)",
            [original.to_string()],
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        if unsupported {
            assert!(tx.execute_batch(migration).is_err());
            drop(tx);
            let retained: String = db
                .query_row("SELECT data FROM runtime_bindings", [], |r| r.get(0))
                .unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&retained).unwrap(),
                original
            );
        } else {
            tx.execute_batch(migration).unwrap();
            tx.commit().unwrap();
            let identity=db.query_row("SELECT command_id,stream_id,runner_id,ownership_epoch,
                container_id,started_at,daemon_id,endpoint,workspace FROM runtime_bindings",[],
                |r|Ok(json!({
                    "command_id":r.get::<_,String>(0)?,"stream_id":r.get::<_,String>(1)?,
                    "runner_id":r.get::<_,String>(2)?,"ownership_epoch":r.get::<_,u64>(3)?,
                    "runtime":{"container_id":r.get::<_,String>(4)?,"started_at":r.get::<_,String>(5)?},
                    "daemon_id":r.get::<_,String>(6)?,"endpoint":r.get::<_,String>(7)?,
                    "workspace":r.get::<_,String>(8)?
                }))).unwrap();
            assert_eq!(identity, original);
        }
    }
}
