use super::{checkpoints, Journal, Record};
use crate::checkpoint::Plan;
use factory_core::*;
use rusqlite::params;
use serde_json::json;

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
            reasoning_variant: Some("high".into()),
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
            "ownership_epoch": 1, "kind": "checkpoint", "state": "accepted", "created_unix_ms": 1
        },
        "ack_request": RequestId::new(), "result_request": RequestId::new(),
        "result": null, "reported": false, "checkpoint": plan
    }))
    .unwrap()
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
    ] { assert!(journal.db.execute(sql, [&id]).is_err(), "{sql}"); }
    assert!(journal
        .db
        .execute(
            "INSERT INTO checkpoint_tickets VALUES(?1,0,?2)",
            params![CommandId::new().to_string(), TicketId::new().to_string()]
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
        assert_eq!(
            journal
                .db
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0,
            "{table}"
        );
    }
    journal.save(&record).unwrap();
    assert!(journal
        .record(record.command.id)
        .unwrap()
        .unwrap()
        .checkpoint
        .is_some());
}
