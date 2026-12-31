use super::*;
use crate::{
    agent::{Execution, LegacyIdleResultFingerprint},
    containment::{Config, Identity},
};
use std::collections::BTreeMap;
thread_local! {static SELECTS:std::cell::Cell<u64>=const {std::cell::Cell::new(0)};}

#[test]
fn historical_fingerprint_preserves_absent_null_and_digest_through_disk_reopen() {
    for fingerprint in [
        LegacyIdleResultFingerprint::Absent,
        LegacyIdleResultFingerprint::Null,
        LegacyIdleResultFingerprint::Digest("aBcDeF0123456789".repeat(4)),
    ] {
        let present = !fingerprint.is_absent();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let runner = RunnerId::new();
        let input = command(runner);
        let id = input.id;
        let mut agent = execution(input.stream_id);
        agent.legacy_idle_result_fingerprint = fingerprint.clone();
        let value = serde_json::json!({"command":input,"agent":agent,
                "ack_request":RequestId::new(),"result_request":RequestId::new(),
                "result":null,"reported":false});
        let expected = match &fingerprint {
            LegacyIdleResultFingerprint::Absent => None,
            LegacyIdleResultFingerprint::Null => Some(serde_json::Value::Null),
            LegacyIdleResultFingerprint::Digest(value) => Some(serde_json::json!(value)),
        };
        assert_eq!(
            value["agent"].get("idle_result_fingerprint").cloned(),
            expected
        );
        let journal = Journal::open(&path, "http://test", runner).unwrap();
        journal
            .save(&serde_json::from_value(value.clone()).unwrap())
            .unwrap();
        drop(journal);
        for _ in 0..2 {
            let journal = Journal::open(&path, "http://test", runner).unwrap();
            let record = journal.record(id).unwrap().unwrap();
            assert_eq!(serde_json::to_value(&record.agent).unwrap(), value["agent"]);
            assert_eq!(
                journal
                    .db
                    .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
                    .unwrap(),
                super::SCHEMA_VERSION
            );
            assert_eq!(journal.db.query_row("SELECT legacy_idle_result_fingerprint_present FROM agent_executions WHERE command_id=?1",
                    [id.to_string()],|r|r.get::<_,bool>(0)).unwrap(),present);
            let mut changed = record.clone();
            changed
                .agent
                .as_mut()
                .unwrap()
                .legacy_idle_result_fingerprint = match &fingerprint {
                LegacyIdleResultFingerprint::Absent => LegacyIdleResultFingerprint::Null,
                LegacyIdleResultFingerprint::Null => LegacyIdleResultFingerprint::Absent,
                LegacyIdleResultFingerprint::Digest(value) => {
                    LegacyIdleResultFingerprint::Digest(value.to_lowercase())
                }
            };
            assert!(journal
                .save(&changed)
                .unwrap_err()
                .to_string()
                .contains("fingerprint presence is immutable"));
        }
    }
}

#[test]
fn current_fingerprint_constraints_preserve_original_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let input = command(runner);
    let mut record: Record = serde_json::from_value(serde_json::json!({
        "command":input,"ack_request":RequestId::new(),"result_request":RequestId::new(),
        "result":null,"reported":false
    }))
    .unwrap();
    record.agent = Some(execution(record.command.stream_id));
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    journal.save(&record).unwrap();
    drop(journal);
    for _ in 0..2 {
        let journal = Journal::open(&path, "http://test", runner).unwrap();
        let restored = journal.record(record.command.id).unwrap().unwrap();
        assert_eq!(
            serde_json::to_value(restored).unwrap(),
            serde_json::to_value(&record).unwrap()
        );
        assert_eq!(
            journal
                .db
                .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            super::SCHEMA_VERSION
        );
        assert!(journal
            .db
            .execute(
                "UPDATE agent_executions SET legacy_idle_result_fingerprint_present=2",
                []
            )
            .is_err());
        assert!(journal
            .db
            .execute(
                "UPDATE agent_executions SET legacy_idle_result_fingerprint_value=?1",
                ["A".repeat(64)]
            )
            .is_err());
        for invalid in [
            "short".into(),
            "g".repeat(64),
            format!("{}\0", "a".repeat(64)),
        ] {
            assert!(journal
                .db
                .execute(
                    "UPDATE agent_executions SET legacy_idle_result_fingerprint_present=1,
                legacy_idle_result_fingerprint_value=?1",
                    [invalid]
                )
                .is_err());
        }
    }
}
fn count_select(sql: &str) {
    if sql.trim_start().to_ascii_uppercase().starts_with("SELECT") {
        SELECTS.with(|count| count.set(count.get() + 1));
    }
}

fn command(runner: RunnerId) -> RunnerCommand {
    RunnerCommand{id:CommandId::new(),intent_key:Some("intent\0λ".into()),stream_id:StreamId::new(),runner_id:runner,
        ownership_epoch:u64::MAX,kind:CommandKind::RunAgent,state:CommandState::Pending,result:None,
        created_unix_ms:u64::MAX,workspace_spec:None,agent_progress:None,
        agent_spec:Some(serde_json::from_value(serde_json::json!({
            "prompt":"original\0λ","profile":{"toolchain":"","start_command":"","test_command":"","provider_id":"p","model_id":"m"},
            "files":[{"name":"a.txt","mime":"text/plain","data":"eA=="}]
        })).unwrap())}
}
fn execution(stream: StreamId) -> Execution {
    Execution {
        recovery: None,
        model: Some(("provider\0λ".into(), "model".into())),
        runtime: Some(Identity {
            daemon_id: Some("daemon\0λ".into()),
            config: Config {
                stream_id: stream,
                container_id: "container".into(),
                docker_socket: "/socket".into(),
            },
            started_at: "start\0λ".into(),
            endpoint: "endpoint".into(),
            workspace: "/workspace".into(),
        }),
        workspace: Workspace {
            path: "/workspace".into(),
            branch: "branch\0λ".into(),
            base_commit: "base".into(),
        },
        endpoint: "endpoint".into(),
        session_attempted: true,
        prompt_attempted: true,
        interrupt_attempted: true,
        previous_assistant: Some("message\0λ".into()),
        mcp_retry_after_ms: u64::MAX,
        remote_mcp_registration: Some(RegistrationId::new()),
        idle_without_result_since_ms: Some(u64::MAX),
        legacy_idle_result_fingerprint: LegacyIdleResultFingerprint::Absent,
        queued_prompt: Some((u64::MAX, RequestId::new())),
        queued_input_prompt: Some((RequestId::new(), "queued\0λ".into())),
        input_prompt: Some("enriched\0λ".into()),
        input_batches: BTreeMap::from([
            ("empty\0λ".into(), vec![]),
            (
                "files".into(),
                vec![
                    PromptFile {
                        name: "a".into(),
                        mime: "m".into(),
                        data: "eA==".into(),
                    },
                    PromptFile {
                        name: "a".into(),
                        mime: "m".into(),
                        data: "eQ==".into(),
                    },
                ],
            ),
        ]),
        inputs_cleaned: false,
        input_cleanup_after_ms: u64::MAX,
    }
}

#[test]
fn schema_has_no_record_tree_or_independent_header_projection() {
    let dir = tempfile::tempdir().unwrap();
    let journal = Journal::open(
        &dir.path().join("journal.db"),
        "http://test",
        RunnerId::new(),
    )
    .unwrap();
    assert_eq!(
        journal
            .db
            .query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))
            .unwrap(),
        super::SCHEMA_VERSION
    );
    assert_eq!(
        journal
            .db
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='command_nodes'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    let mut statement = journal.db.prepare("PRAGMA table_info(commands)").unwrap();
    let columns = statement
        .query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert!(
        !columns.iter().any(|c| c.starts_with("agent_")
            || c.starts_with("archive_")
            || c == "has_result"
            || c.starts_with("result_pub_")),
        "{columns:?}"
    );
    let schema: String = journal
        .db
        .query_row(
            "SELECT group_concat(sql,' ') FROM sqlite_master WHERE sql IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        !schema.contains("json_extract")
            && !schema.contains("json_valid")
            && !schema.contains("command_nodes")
    );
    let violations: i64 = journal
        .db
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(violations, 0);
}

#[test]
fn statistics_queue_preserves_full_unsigned_values_and_ordering() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&dir.path().join("journal.db"), "http://test", runner).unwrap();
    let mut record = journal.receive(command(runner)).unwrap();
    record.agent = Some(execution(record.command.stream_id));
    journal.save(&record).unwrap();
    let session = journal.statistics_session(0).unwrap().unwrap();
    let source: String = journal
        .db
        .query_row(
            "SELECT source_order FROM statistics_sessions WHERE session_id=?1",
            [&session.id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(source, super::executions::unsigned(u64::MAX));
    let high = i64::MAX as u64 + 1;
    journal
        .statistics_progress(&session, &record, high, high, &[], Some("children"), high)
        .unwrap();
    assert_eq!(journal.statistics_cursor(&session.id).unwrap(), high);
    assert!(journal
        .statistics_session(i64::MAX as u64)
        .unwrap()
        .is_none());
    assert_eq!(
        journal.statistics_session(high).unwrap().unwrap().after,
        high
    );
    assert!(!journal
        .statistics_can_finalize(record.command.id, high)
        .unwrap());
    journal
        .statistics_progress(&session, &record, u64::MAX, u64::MAX, &[], None, u64::MAX)
        .unwrap();
    journal
        .statistics_flushed(&record.command, &session.id, None, high)
        .unwrap();
    assert_eq!(journal.statistics_cursor(&session.id).unwrap(), u64::MAX);
    assert!(journal
        .statistics_can_finalize(record.command.id, u64::MAX)
        .unwrap());
    journal
        .statistics_final_progress(&session, "file", false)
        .unwrap();
    assert_eq!(
        journal
            .statistics_session(u64::MAX)
            .unwrap()
            .unwrap()
            .final_page,
        1
    );
    journal
        .db
        .execute(
            "UPDATE statistics_sessions SET final_page=?1",
            [super::executions::unsigned(u64::MAX)],
        )
        .unwrap();
    assert!(journal
        .statistics_final_progress(&session, "changed", true)
        .unwrap_err()
        .to_string()
        .contains("counter exhausted"));
    let current = journal.statistics_session(u64::MAX).unwrap().unwrap();
    assert_eq!(current.final_after, "file");
    assert_eq!(current.final_page, u64::MAX);
    assert!(!current.final_done);
    journal.statistics_retired(&session.id).unwrap();
    assert!(journal.statistics_session(u64::MAX - 1).unwrap().is_none());
}

#[test]
fn worker_session_lost_preserves_incomplete_archive_and_does_not_starve_other_backfills() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    let mut lost = journal.receive(command(runner)).unwrap();
    lost.agent = Some(execution(lost.command.stream_id));
    lost.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: lost.command.session_id(),
            message_id: agent_message_id(lost.command.id),
            phase: AgentPhase::Failed,
            summary: WORKER_SESSION_LOST.into(),
        },
    });
    lost.reported = true;
    journal.save(&lost).unwrap();
    let mut repairable = journal.receive(command(runner)).unwrap();
    repairable.agent = Some(execution(repairable.command.stream_id));
    repairable.result = Some(OpenCodeStatus::NotConfigured.into());
    repairable.reported = true;
    journal.save(&repairable).unwrap();
    drop(journal);
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    for _ in 0..3 {
        assert_eq!(
            journal
                .archive_backfill(u64::MAX)
                .unwrap()
                .unwrap()
                .command
                .id,
            repairable.command.id
        );
        let saved = journal.record(lost.command.id).unwrap().unwrap();
        assert!(
            !saved.archive.finished,
            "Never invent a complete transcript for a lost native source"
        );
        assert_eq!(saved.result, lost.result);
        assert!(saved.agent.unwrap().prompt_attempted);
    }
}

#[test]
fn completed_chats_with_only_a_live_prefix_are_repaired_before_history_backlogs() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let path = dir.path().join("journal.db");
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    let mut records = Vec::new();
    for (role, final_scan) in [("implementer", false), ("direct", false), ("direct", true)] {
        let mut input = command(runner);
        input.agent_spec.as_mut().unwrap().role = role.into();
        let mut record = journal.receive(input).unwrap();
        record.agent = Some(execution(record.command.stream_id));
        record.result = Some(OpenCodeStatus::NotConfigured.into());
        record.reported = true;
        record.archive.final_scan = final_scan;
        journal.save(&record).unwrap();
        records.push(record);
    }
    drop(journal);
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    assert_eq!(
        journal.archive_backfill(0).unwrap().unwrap().command.id,
        records[1].command.id
    );
    records[1].archive.final_scan = true;
    journal.save(&records[1]).unwrap();
    assert_eq!(
        journal.archive_backfill(0).unwrap().unwrap().command.id,
        records[0].command.id,
        "Once the tail is repaired, resume normal history ordering"
    );
}

#[test]
fn chat_files_never_schedule_terminal_intent_probes() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&dir.path().join("journal.db"), "http://test", runner).unwrap();
    let mut chat = command(runner);
    chat.agent_spec.as_mut().unwrap().role = "direct".into();
    chat.intent_key = None;
    let mut record = journal.receive(chat).unwrap();
    record.agent = Some(execution(record.command.stream_id));
    record.result = Some(OpenCodeStatus::NotConfigured.into());
    record.reported = true;
    record.archive.finished = true;
    journal.save(&record).unwrap();
    assert_eq!(journal.input_cleanup_deadline().unwrap(), None);
    assert!(journal.input_cleanup_candidate(u64::MAX).unwrap().is_none());
    assert!(
        !journal
            .record(record.command.id)
            .unwrap()
            .unwrap()
            .agent
            .unwrap()
            .inputs_cleaned
    );
}

#[test]
fn execution_roundtrip_reopen_and_full_unsigned_sql_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.db");
    let runner = RunnerId::new();
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    let mut record = journal.receive(command(runner)).unwrap();
    record.agent = Some(execution(record.command.stream_id));
    record.result = Some(OpenCodeStatus::NotConfigured.into());
    record.reported = true;
    record.archive.finished = true;
    record.archive.retry_after_ms = u64::MAX;
    record.publication_notice = Some(PublicationNotice {
        unix_ms: u64::MAX,
        outcome: PublicationOutcome::Blocked,
    });
    journal.save(&record).unwrap();
    assert!(journal.archive_backfill(i64::MAX as u64).unwrap().is_none());
    assert_eq!(
        journal
            .archive_backfill(u64::MAX)
            .unwrap()
            .unwrap()
            .command
            .id,
        record.command.id
    );
    assert!(journal
        .input_cleanup_candidate(i64::MAX as u64)
        .unwrap()
        .is_none());
    assert_eq!(
        journal
            .input_cleanup_candidate(u64::MAX)
            .unwrap()
            .unwrap()
            .command
            .id,
        record.command.id
    );
    drop(journal);
    let journal = Journal::open(&path, "http://test", runner).unwrap();
    assert_eq!(
        serde_json::to_value(journal.record(record.command.id).unwrap().unwrap()).unwrap(),
        serde_json::to_value(&record).unwrap()
    );
    let mut changed = record.clone();
    changed
        .agent
        .as_mut()
        .unwrap()
        .runtime
        .as_mut()
        .unwrap()
        .started_at = "different container incarnation".into();
    assert!(journal
        .save(&changed)
        .unwrap_err()
        .to_string()
        .contains("immutable execution/runtime binding"));
    assert_eq!(
        serde_json::to_value(journal.record(record.command.id).unwrap().unwrap()).unwrap(),
        serde_json::to_value(&record).unwrap()
    );
    let mut stale = record.clone();
    stale.reported = false;
    assert!(journal
        .save(&stale)
        .unwrap_err()
        .to_string()
        .contains("stale save"));
    let mut stale = record.clone();
    stale
        .agent
        .as_mut()
        .unwrap()
        .input_batches
        .remove("empty\0λ");
    assert!(journal
        .save(&stale)
        .unwrap_err()
        .to_string()
        .contains("immutable input batch"));
    let mut changed = record.clone();
    changed
        .agent
        .as_mut()
        .unwrap()
        .input_batches
        .get_mut("files")
        .unwrap()[0]
        .data = "changed".into();
    assert!(journal
        .save(&changed)
        .unwrap_err()
        .to_string()
        .contains("immutable input batch"));
    let mut changed = record.clone();
    changed.agent.as_mut().unwrap().input_prompt = Some("different attempted input".into());
    assert!(journal
        .save(&changed)
        .unwrap_err()
        .to_string()
        .contains("attempted prompt input"));
}

#[test]
fn input_source_cursor_and_neighbor_probe_do_not_load_unrelated_details() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&dir.path().join("journal.db"), "http://test", runner).unwrap();
    let mut ids = Vec::new();
    for _ in 0..3 {
        let mut record = journal.receive(command(runner)).unwrap();
        record.agent = Some(execution(record.command.stream_id));
        journal.save(&record).unwrap();
        ids.push(record.command.id);
    }
    ids.sort_by_key(|id| id.to_string());
    let workspace = Path::new("/workspace");
    let mut after = None;
    for id in ids {
        let loaded = journal.input_source(workspace, after).unwrap().unwrap();
        assert_eq!(loaded.command.id, id);
        assert!(journal.has_live_input_neighbor(workspace, id).unwrap());
        after = Some(id);
    }
    assert!(journal.input_source(workspace, after).unwrap().is_none());
    let detail:String=journal.db.query_row(
        "EXPLAIN QUERY PLAN SELECT command_id FROM agent_executions WHERE workspace_path=?1 AND command_id>?2 ORDER BY command_id LIMIT 1",
        params!["/workspace",""],|r|r.get(3)).unwrap();
    assert!(detail.contains("agent_execution_workspace"), "{detail}");
}

#[test]
fn supported_journals_preserve_all_domains_and_uncertain_git_boundary() {
    for version in [36, 37] {
        let root = tempfile::tempdir().unwrap();
        let runner = RunnerId::new();
        let path = root.path().join("journal.db");
        let seed = Journal::open(&path, "http://test", runner).unwrap();
        let mut record = seed.receive(command(runner)).unwrap();
        record.agent = Some(execution(record.command.stream_id));
        record.result = Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: record.command.session_id(),
                message_id: "message\0λ".into(),
                phase: AgentPhase::Succeeded,
                summary: "result\0λ".into(),
            },
        });
        record.archive.pending = Some(ArchiveBatch {
            session_id: record.command.session_id(),
            revision: u64::MAX,
            captured_unix_ms: u64::MAX,
            final_scan_complete: false,
            messages: vec![
                serde_json::json!({"id":"message\0λ","type":"assistant","content":[{"type":"text","text":"exact\0λ"}]}),
            ],
        });
        record.archive.retry_after_ms = u64::MAX;
        record.question_snapshot = Some(vec![ExternalQuestion {
            external_id: "form\0λ".into(),
            kind: QuestionKind::Form,
            payload: serde_json::json!({"id":"form\0λ","sessionID":record.command.session_id(),"fields":[
                {"key":"answer","type":"string","default":"value\0λ"}
            ]}),
        }]);
        record.review = Some(crate::hosting::ReviewEvidence {
            repository: "/original".into(),
            exit: Some(i32::MIN),
            removed: Some(RemovalProof {
                runtime: RuntimeRef {
                    container_id: "container\0λ".into(),
                    started_at: "started\0λ".into(),
                },
                daemon_id: "daemon\0λ".into(),
                observed_unix_ms: u64::MAX,
            }),
            job: ReviewJob::Integrate {
                review_command: CommandId::new(),
                target_branch: "branch\0λ".into(),
                target_commit: "target".into(),
                candidate_commit: "candidate".into(),
            },
        });
        let original = serde_json::to_value(&record).unwrap();
        seed.save(&record).unwrap();
        seed.db
            .execute("UPDATE commands SET target_git_started_known=0", [])
            .unwrap();
        super::schema_tests::prepare_supported(&seed, version);
        drop(seed);
        let journal = Journal::open(&path, "http://test", runner).unwrap();
        let restored = journal.record(record.command.id).unwrap().unwrap();
        assert_eq!(
            serde_json::to_value(&restored).unwrap(),
            original,
            "journal {version}"
        );
        journal.save(&restored).unwrap();
        assert!(!journal
            .db
            .query_row("SELECT target_git_started_known FROM commands", [], |r| {
                r.get::<_, bool>(0)
            })
            .unwrap());
        assert_eq!(
            journal
                .db
                .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r
                    .get::<_, i64>(
                    0
                ))
                .unwrap(),
            0
        );
    }
}

#[test]
fn result_outbox_is_a_bounded_metadata_page_and_advances_only_after_acknowledgement() {
    let root = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&root.path().join("journal.db"), "http://test", runner).unwrap();
    for _ in 0..40 {
        let mut input = command(runner);
        input.agent_spec.as_mut().unwrap().prompt = "large original input\n".repeat(4096);
        let mut record = journal.receive(input).unwrap();
        record.result = Some(OpenCodeStatus::NotConfigured.into());
        journal.save(&record).unwrap();
    }
    journal.db.trace_v2(
        rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
        Some(|event| {
            if let rusqlite::trace::TraceEvent::Stmt(_, sql) = event {
                count_select(sql);
            }
        }),
    );
    SELECTS.with(|count| count.set(0));
    let first = journal.unreported().unwrap();
    assert_eq!(
        SELECTS.with(|count| count.get()),
        1,
        "outbox must execute one metadata SELECT"
    );
    journal
        .db
        .trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
    assert_eq!(first.len(), 32);
    let bytes = serde_json::to_vec(&first).unwrap().len();
    assert!(bytes <= 200_000, "metadata page {bytes} bytes");
    let started = std::time::Instant::now();
    for _ in 0..10 {
        assert_eq!(journal.unreported().unwrap(), first)
    }
    eprintln!(
        "Runner outbox: {bytes} bytes, 10 metadata page reads {:?}",
        started.elapsed()
    );
    for id in first {
        let mut record = journal.record(id).unwrap().unwrap();
        record.reported = true;
        journal.save(&record).unwrap();
    }
    assert_eq!(journal.unreported().unwrap().len(), 8);
}
