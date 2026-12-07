use super::legacy_fixtures_tests::legacy_journal;
use super::{checkpoints, storage, Journal, Record};
use crate::checkpoint::Plan;
use factory_core::*;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::Path;

const SERVER: &str = "http://checkpoint-test.invalid";

fn example() -> Record {
    let command = CommandId::new();
    let stream = StreamId::new();
    let ticket = TicketId::new();
    let context = CheckpointContext {
        project_id: ProjectId::new(),
        stream_id: stream,
        goal: "original\0λ".into(),
        ticket_ids: vec![ticket, ticket],
        branch: "work/original".into(),
        predecessor_checkpoint: Some(CheckpointImport {
            command_id: CommandId::new(),
            commit: "a".repeat(40),
            bundle_sha256: "b".repeat(64),
            bundle_bytes: u64::MAX,
        }),
        profile: ExecutionProfile {
            toolchain: "Rust".into(),
            start_command: "cargo run".into(),
            test_command: "cargo test".into(),
            provider_id: "provider".into(),
            model_id: "model".into(),
            context_planning: Some(ContextPlanning {
                tokenizer: ContextTokenizer::O200kBase,
                knowledge_tokens: 16384,
            }),
        },
        knowledge: "knowledge\0λ".into(),
        archives_may_be_incomplete: true,
    };
    let proof = RemovalProof {
        runtime: RuntimeRef {
            container_id: "c".repeat(64),
            started_at: "original-start".into(),
        },
        daemon_id: "daemon".into(),
        observed_unix_ms: u64::MAX,
    };
    let plan = Plan {
        spec: CheckpointSpec {
            command_id: command,
            source_commands: vec![command, command],
            stopped_runtimes: vec![proof.clone(), proof],
            context: serde_json::to_value(context).unwrap().to_string(),
            committed_only: true,
            project_result: Some(ProjectCheckpointOrigin {
                runner_id: RunnerId::new(),
                repository: "factory:managed".into(),
                repository_path: "C:\\source\\λ".into(),
                base_branch: "main".into(),
            }),
        },
        workspace: Workspace {
            path: "/workspace/λ".into(),
            branch: "work/original".into(),
            base_commit: "d".repeat(40),
        },
        directory: "/checkpoint/λ".into(),
        parent: "d".repeat(40),
        tree: "e".repeat(40),
        commit: "f".repeat(40),
        artifact: Some(GitCheckpoint {
            commit: "f".repeat(40),
            parent: "d".repeat(40),
            tree: "e".repeat(40),
            bundle_path: "/checkpoint/λ/checkpoint.bundle".into(),
            bundle_sha256: "a".repeat(64),
            bundle_bytes: u64::MAX,
            manifest_path: "/checkpoint/λ/manifest.json".into(),
        }),
    };
    serde_json::from_value(json!({
        "command": {
            "id": command, "stream_id": stream, "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "checkpoint", "state": "accepted",
            "created_unix_ms": 1
        },
        "ack_request": RequestId::new(), "result_request": RequestId::new(),
        "result": null, "reported": false, "checkpoint": plan
    }))
    .unwrap()
}

fn legacy(path: &Path, record: &Record, raw: &Value) {
    legacy_journal(path, 12, SERVER, record, raw).unwrap();
}

#[test]
fn v12_checkpoint_migration_preserves_exact_inputs_and_has_one_authority() {
    for unknown in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let record = example();
        let mut raw = serde_json::to_value(&record).unwrap();
        // Unknown unrelated data must never be silently dropped by decoding
        // the rest of the record into today's Rust type. The v12 checkpoint
        // migration keeps it in the tree; the final v19 identity migration
        // refuses and rolls back instead of discarding it.
        if unknown {
            raw["future_unrelated"] = json!({"retained": [1, null, "λ"]});
        }
        legacy(&path, &record, &raw);
        if unknown {
            assert!(Journal::open(&path, SERVER, record.command.runner_id).is_err());
            let db = Connection::open(&path).unwrap();
            assert_eq!(
                db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                12
            );
            assert_eq!(
                storage::load_record_value(&db, &record.command.id.to_string())
                    .unwrap()
                    .unwrap(),
                raw
            );
            assert_eq!(
                db.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name='checkpoint_operations'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0
            );
            continue;
        }
        let journal = Journal::open(&path, SERVER, record.command.runner_id).unwrap();
        let saved = journal.record(record.command.id).unwrap().unwrap();
        assert_eq!(
            serde_json::to_value(saved).unwrap(),
            serde_json::to_value(&record).unwrap()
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
        let projections: i64 = journal
            .db
            .query_row(
                "SELECT count(*) FROM pragma_table_info('commands') WHERE name IN \
                 ('has_result','agent_role','agent_workspace_path','result_agent_phase','archive_finished')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(projections, 0);
        assert_eq!(
            journal
                .db
                .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            super::SCHEMA_VERSION
        );
        let violations: i64 = journal
            .db
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(violations, 0);
        drop(journal);
        let journal = Journal::open(&path, SERVER, record.command.runner_id).unwrap();
        assert_eq!(
            serde_json::to_value(
                journal
                    .record(record.command.id)
                    .unwrap()
                    .unwrap()
                    .checkpoint
            )
            .unwrap(),
            serde_json::to_value(&record.checkpoint).unwrap()
        );
    }
}

#[test]
fn unsupported_checkpoint_contracts_roll_back_migration_and_keep_original_data() {
    for location in [
        "plan",
        "spec",
        "origin",
        "workspace",
        "artifact",
        "proof",
        "runtime",
        "context",
        "predecessor",
        "profile",
        "planning",
        "stream",
        "git",
        "encoding",
        "result_only",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let record = example();
        let mut raw = serde_json::to_value(&record).unwrap();
        if matches!(
            location,
            "context" | "predecessor" | "profile" | "planning" | "stream" | "encoding"
        ) {
            let mut context: Value =
                serde_json::from_str(raw["checkpoint"]["spec"]["context"].as_str().unwrap())
                    .unwrap();
            match location {
                "stream" => context["stream_id"] = json!(StreamId::new()),
                "predecessor" => {
                    context["predecessor_checkpoint"]["unknown"] = json!("preserve me")
                }
                "profile" => context["profile"]["unknown"] = json!("preserve me"),
                "planning" => {
                    context["profile"]["context_planning"]["unknown"] = json!("preserve me")
                }
                "encoding" => {}
                _ => context["unknown"] = json!("preserve me"),
            }
            raw["checkpoint"]["spec"]["context"] = json!(format!(
                "{}{}",
                if location == "encoding" { " " } else { "" },
                context
            ));
        } else if location == "result_only" {
            raw["result"] = json!({"checkpoint": raw["checkpoint"]["artifact"].clone()});
            raw["result"]["checkpoint"]["unknown"] = json!("preserve me");
            raw["checkpoint"] = Value::Null;
        } else if location == "git" {
            raw["checkpoint"]["artifact"]["commit"] = json!("conflicting commit");
        } else {
            let plan = &mut raw["checkpoint"];
            let target = match location {
                "spec" => &mut plan["spec"],
                "origin" => &mut plan["spec"]["project_result"],
                "workspace" => &mut plan["workspace"],
                "artifact" => &mut plan["artifact"],
                "proof" => &mut plan["spec"]["stopped_runtimes"][0],
                "runtime" => &mut plan["spec"]["stopped_runtimes"][0]["runtime"],
                _ => plan,
            };
            target["unknown"] = json!({"preserve": "original"});
        }
        legacy(&path, &record, &raw);
        assert!(
            Journal::open(&path, SERVER, record.command.runner_id).is_err(),
            "{location}"
        );
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            12
        );
        assert_eq!(
            storage::load_record_value(&db, &record.command.id.to_string())
                .unwrap()
                .unwrap(),
            raw,
            "{location}"
        );
        let tables: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='checkpoint_operations'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0, "{location}");
    }
}

#[test]
fn checkpoint_constraints_and_immutable_save_reject_conflicting_states() {
    let dir = tempfile::tempdir().unwrap();
    let record = example();
    let journal = Journal::open(
        &dir.path().join("journal.db"),
        SERVER,
        record.command.runner_id,
    )
    .unwrap();
    journal.save(&record).unwrap();
    let id = record.command.id.to_string();
    for sql in [
        "UPDATE checkpoint_operations SET origin_runner=NULL WHERE command_id=?1",
        "UPDATE checkpoint_operations SET bundle_path=NULL WHERE command_id=?1",
        "UPDATE checkpoint_operations SET predecessor_bytes='18446744073709551616' WHERE command_id=?1",
        "UPDATE checkpoint_operations SET knowledge_tokens='01' WHERE command_id=?1",
        "UPDATE checkpoint_operations SET committed_only=2 WHERE command_id=?1",
        "UPDATE checkpoint_proofs SET observed_ms='-1' WHERE command_id=?1",
        "UPDATE checkpoint_sources SET position=-1 WHERE command_id=?1",
    ] {
        assert!(journal.db.execute(sql, [&id]).is_err(), "{sql}");
    }
    assert!(journal
        .db
        .execute(
            "INSERT INTO checkpoint_tickets VALUES(?1,0,?2)",
            params![CommandId::new().to_string(), TicketId::new().to_string()],
        )
        .is_err());
    let mut stale = record.clone();
    stale.checkpoint = None;
    assert!(journal.save(&stale).is_err());
    let mut conflicting = record.clone();
    conflicting
        .checkpoint
        .as_mut()
        .unwrap()
        .spec
        .source_commands
        .reverse();
    conflicting
        .checkpoint
        .as_mut()
        .unwrap()
        .spec
        .source_commands
        .push(CommandId::new());
    assert!(journal.save(&conflicting).is_err());
    conflicting = record.clone();
    conflicting.checkpoint.as_mut().unwrap().artifact = None;
    assert!(journal.save(&conflicting).is_err());
    assert_eq!(
        serde_json::to_value(checkpoints::load(&journal.db, record.command.id).unwrap()).unwrap(),
        serde_json::to_value(record.checkpoint).unwrap()
    );
}

#[test]
fn failed_checkpoint_child_insert_rolls_back_header_plan_and_all_lists() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let record = example();
    let journal = Journal::open(&path, SERVER, record.command.runner_id).unwrap();
    journal
        .db
        .execute_batch(
            "CREATE TEMP TRIGGER fail_checkpoint_proof BEFORE INSERT ON checkpoint_proofs
         WHEN NEW.position=1 BEGIN SELECT RAISE(ABORT,'injected checkpoint failure'); END;",
        )
        .unwrap();
    assert!(journal
        .save(&record)
        .unwrap_err()
        .to_string()
        .contains("injected checkpoint failure"));
    drop(journal);
    let journal = Journal::open(&path, SERVER, record.command.runner_id).unwrap();
    assert!(journal.record(record.command.id).unwrap().is_none());
    for table in [
        "checkpoint_operations",
        "checkpoint_sources",
        "checkpoint_tickets",
        "checkpoint_proofs",
    ] {
        let count: i64 = journal
            .db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0, "{table}");
    }
    journal.save(&record).unwrap();
    assert!(journal
        .record(record.command.id)
        .unwrap()
        .unwrap()
        .checkpoint
        .is_some());
}

#[test]
fn later_migration_conflict_also_rolls_back_already_converted_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let mut first = example();
    first.command.id = "00000000-0000-0000-0000-000000000001".parse().unwrap();
    first.checkpoint.as_mut().unwrap().spec.command_id = first.command.id;
    let mut second = first.clone();
    second.command.id = "00000000-0000-0000-0000-000000000002".parse().unwrap();
    second.checkpoint.as_mut().unwrap().spec.command_id = second.command.id;
    let first_raw = serde_json::to_value(&first).unwrap();
    legacy(&path, &first, &first_raw);
    let mut second_raw = serde_json::to_value(&second).unwrap();
    second_raw["checkpoint"]["unknown"] = json!("preserve this original");
    {
        let mut db = Connection::open(&path).unwrap();
        let tx = db.transaction().unwrap();
        storage::save_legacy_record(&tx, &second).unwrap();
        storage::replace_record_nodes(&tx, &second.command.id.to_string(), &second_raw).unwrap();
        tx.commit().unwrap();
    }
    assert!(Journal::open(&path, SERVER, first.command.runner_id).is_err());
    let db = Connection::open(&path).unwrap();
    for (record, raw) in [(&first, first_raw), (&second, second_raw)] {
        assert_eq!(
            storage::load_record_value(&db, &record.command.id.to_string())
                .unwrap()
                .unwrap(),
            raw
        );
    }
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        12
    );
}

#[test]
fn v1_upgrade_preserves_checkpoint_and_refuses_unmodeled_record_attributes() {
    for unknown in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let record = example();
        let mut raw = serde_json::to_value(&record).unwrap();
        if unknown {
            raw["unknown_historical_state"] = json!({"must": "survive"});
        }
        let original = raw.to_string();
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE identity(id INTEGER PRIMARY KEY,server TEXT,runner TEXT);
                 CREATE TABLE commands(id TEXT PRIMARY KEY,data TEXT);
                 PRAGMA user_version=1;",
            ).unwrap();
            db.execute("INSERT INTO identity VALUES(1,?1,?2)", params![SERVER, record.command.runner_id.to_string()]).unwrap();
            db.execute("INSERT INTO commands VALUES(?1,?2)", params![record.command.id.to_string(), original]).unwrap();
        }
        let opened = Journal::open(&path, SERVER, record.command.runner_id);
        if unknown {
            assert!(opened.is_err());
            let db = Connection::open(&path).unwrap();
            let saved: String = db.query_row("SELECT data FROM commands WHERE id=?1", [record.command.id.to_string()], |r| r.get(0)).unwrap();
            assert_eq!(saved, original);
            assert_eq!(db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0)).unwrap(), 1);
        } else {
            let journal = opened.unwrap();
            assert_eq!(
                serde_json::to_value(journal.record(record.command.id).unwrap().unwrap()).unwrap(),
                serde_json::to_value(&record).unwrap()
            );
            assert_eq!(
                serde_json::to_value(journal.record(record.command.id).unwrap().unwrap().checkpoint).unwrap(),
                serde_json::to_value(&record.checkpoint).unwrap()
            );
            assert_eq!(
                journal
                    .db
                    .query_row(
                        "SELECT count(*) FROM sqlite_master WHERE name='command_nodes'",
                        [],
                        |r| r.get::<_, i64>(0)
                    )
                    .unwrap(),
                0
            );
            assert_eq!(
                journal
                    .db
                    .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                super::SCHEMA_VERSION
            );
        }
    }
}
