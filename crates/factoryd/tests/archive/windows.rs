use super::*;

#[test]
pub(super) fn archive_revision_fence_and_history_distinguish_zero_sign_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signed-zero");
    let store = Store::open_test(&path).unwrap();
    let c = command(&store);
    let mut body = ReportArchive {
        ownership_epoch: c.ownership_epoch,
        batch: ArchiveBatch {
            session_id: c.session_id(),
            revision: 1,
            captured_unix_ms: 1,
            final_scan_complete: false,
            messages: vec![json!({"id":"msg_signed_zero","type":"assistant","cost":-0.0})],
        },
    };
    store
        .report_archive(c.runner_id, c.id, body.clone())
        .unwrap();
    body.batch.messages[0]["cost"] = json!(0.0);
    assert!(matches!(
        store.report_archive(c.runner_id, c.id, body.clone()),
        Err(StoreError::WorkConflict)
    ));
    body.batch.revision = 2;
    store.report_archive(c.runner_id, c.id, body).unwrap();
    drop(store);
    let store = Store::open_test(&path).unwrap();
    let first = store.archive(c.id, 0, None).unwrap();
    let second = store.archive(c.id, first.next_after, None).unwrap();
    for (page, number, text) in [(first, -0.0f64, "-0.0"), (second, 0.0, "0.0")] {
        assert_eq!(page.entries.len(), 1);
        let cost = &page.entries[0].message["cost"];
        assert_eq!(cost.as_f64().unwrap().to_bits(), number.to_bits());
        assert_eq!(
            cost.as_f64().unwrap().is_sign_negative(),
            number.is_sign_negative()
        );
        assert_eq!(cost.to_string(), text);
    }
}

#[test]
pub(super) fn input_cleanup_retains_files_through_review_and_is_runner_fenced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inputs.state");
    let store = Store::open_test(&path).unwrap();
    let c = command(&store);
    assert!(!store
        .input_cleanup_allowed(c.runner_id, c.id, c.ownership_epoch)
        .unwrap());
    finish_agent(&store, &c, "Task completed".into());
    // Unassociated sessions are not implicitly disposable.
    assert!(!store
        .input_cleanup_allowed(c.runner_id, c.id, c.ownership_epoch)
        .unwrap());
    let ticket = store
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: c.workspace_spec.as_ref().unwrap().project_id,
            title: "Input lifetime".into(),
            description: String::new(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute(
        "INSERT INTO stream_tickets(stream_id,ticket_id) VALUES($1,$2)",
        factoryd::database::params![c.stream_id.to_string(), ticket.id.to_string()],
    )
    .unwrap();
    for (state, allowed) in [
        ("in_progress", false),
        ("review", false),
        ("recovery_queued", false),
        ("done", true),
        ("cancelled", true),
    ] {
        db.execute(
            "UPDATE tickets SET status=$1 WHERE id=$2",
            factoryd::database::params![state, ticket.id.to_string()],
        )
        .unwrap();
        assert_eq!(
            store
                .input_cleanup_allowed(c.runner_id, c.id, c.ownership_epoch)
                .unwrap(),
            allowed
        );
    }
    assert!(matches!(
        store.input_cleanup_allowed(RunnerId::new(), c.id, c.ownership_epoch),
        Err(StoreError::WorkConflict)
    ));
    assert!(matches!(
        store.input_cleanup_allowed(c.runner_id, c.id, c.ownership_epoch + 1),
        Err(StoreError::WorkConflict)
    ));
}

#[test]
pub(super) fn snapshot_uses_the_durable_failure_event_for_archive_age() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive-age.state");
    let store = Store::open_test(&path).unwrap();
    let c = command(&store);
    assert!(store
        .desktop_snapshot()
        .unwrap()
        .command_failed_unix_ms
        .is_empty());
    store
        .complete(
            c.runner_id,
            c.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: c.ownership_epoch,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: c.session_id(),
                        message_id: agent_message_id(c.id),
                        phase: AgentPhase::Failed,
                        summary: "Failed archive test".into(),
                    },
                },
            },
        )
        .unwrap();
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    let failed_at = c.created_unix_ms + 7_200_000;
    assert_eq!(
        db.execute(
            "UPDATE events SET created_unix_ms=$1 WHERE aggregate_id=$2
         AND kind='command.updated' AND entity_state='failed'",
            factoryd::database::params![failed_at, c.id.to_string()],
        )
        .unwrap(),
        1
    );
    assert_eq!(
        store.desktop_snapshot().unwrap().command_failed_unix_ms[&c.id],
        failed_at
    );
    drop(store);
    let reopened = Store::open_test(&path).unwrap();
    assert_eq!(
        reopened.desktop_snapshot().unwrap().command_failed_unix_ms[&c.id],
        failed_at
    );
}

#[test]
pub(super) fn snapshot_session_activity_uses_durable_changes_not_snapshot_poll_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("activity.state");
    let store = Store::open_test(&path).unwrap();
    let command = command(&store);
    store
        .observe_agent(
            command.runner_id,
            command.id,
            ObserveAgent {
                ownership_epoch: 1,
                progress: AgentProgress {
                    session_id: command.session_id(),
                    message_id: agent_message_id(command.id),
                    phase: AgentPhase::Running,
                    summary: "Aktivität".into(),
                },
            },
        )
        .unwrap();
    let time = command.created_unix_ms + 1000;
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    assert!(
        db.execute(
            "UPDATE events SET created_unix_ms=$1 WHERE aggregate_id=$2 AND kind='command.updated'",
            factoryd::database::params![time, command.id.to_string()]
        )
        .unwrap()
            > 0
    );
    let snapshot = store.snapshot().unwrap();
    assert_eq!(
        snapshot.session_activity_unix_ms[&command.session_id()],
        time
    );
    assert_eq!(
        store.snapshot().unwrap().session_activity_unix_ms,
        snapshot.session_activity_unix_ms
    );
    drop(db);
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(
        store.snapshot().unwrap().session_activity_unix_ms[&command.session_id()],
        time
    );
}

#[test]
pub(super) fn conversation_window_does_not_confuse_streaming_revisions_with_distinct_messages() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let c = command(&store);
    for revision in 1..=40 {
        let mut messages = vec![
            json!({"id":"msg_tool","type":"assistant","time":{"created":20},"content":[{"type":"tool","name":"read","state":{"status":"running","input":{"filePath":"README.md"},"content":[{"type":"text","text":format!("step {revision}")}]}}]}),
        ];
        if revision == 1 {
            messages.insert(
                0,
                json!({"id":"msg_user","type":"user","text":"Bitte prüfen","time":{"created":10}}),
            );
        }
        store
            .report_archive(
                c.runner_id,
                c.id,
                ReportArchive {
                    ownership_epoch: 1,
                    batch: ArchiveBatch {
                        session_id: c.session_id(),
                        revision,
                        captured_unix_ms: revision,
                        final_scan_complete: false,
                        messages,
                    },
                },
            )
            .unwrap();
    }
    let view = store.conversation_window(c.id, None, None).unwrap();
    assert_eq!(view.entries.len(), 2);
    assert_eq!(view.entries[0].message["type"], "user");
    assert_eq!(
        view.entries[1].message["content"][0]["state"]["content"][0]["text"],
        "step 40"
    );
    assert!(view.next_before.is_none());
    assert_eq!(
        store
            .archive_window(c.id, None, None)
            .unwrap()
            .entries
            .len(),
        32,
        "Raw revision browsing remains available"
    );
}

#[test]
pub(super) fn conversation_history_uses_first_appearance_not_latest_revision_as_its_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let c = command(&store);
    for revision in 1..=3 {
        let messages = (0..16).map(|i|json!({"id":format!("msg_{}",(revision-1)*16+i),"type":"assistant","content":[{"type":"text","text":"Version 1"}]})).collect();
        store
            .report_archive(
                c.runner_id,
                c.id,
                ReportArchive {
                    ownership_epoch: 1,
                    batch: ArchiveBatch {
                        session_id: c.session_id(),
                        revision,
                        captured_unix_ms: revision,
                        final_scan_complete: false,
                        messages,
                    },
                },
            )
            .unwrap();
    }
    store.report_archive(c.runner_id,c.id,ReportArchive { ownership_epoch:1,batch:ArchiveBatch { session_id:c.session_id(),revision:4,captured_unix_ms:4,final_scan_complete:false,messages:vec![json!({"id":"msg_0","type":"assistant","content":[{"type":"text","text":"Aktualisierte erste Nachricht"}]})] } }).unwrap();
    let recent = store.conversation_window(c.id, None, None).unwrap();
    assert_eq!(recent.entries.len(), 32);
    assert_eq!(recent.entries[0].message["id"], "msg_16");
    let older = store
        .conversation_window(c.id, None, recent.next_before)
        .unwrap();
    assert_eq!(older.entries.len(), 16);
    assert!(older.next_before.is_none());
    assert_eq!(
        older.entries[0].message["content"][0]["text"],
        "Aktualisierte erste Nachricht"
    );
    assert_eq!(
        older.entries[0].sequence, 49,
        "Older message may have a newer revision sequence than the history cursor"
    );
    assert_eq!(recent.next_after, 49);
    let first_position = older.positions[&older.entries[0].sequence];
    assert!(first_position < recent.next_before.unwrap());
    let delta = store.conversation_window(c.id, Some(48), None).unwrap();
    assert_eq!(delta.entries.len(), 1);
    assert_eq!(delta.positions[&49], first_position);
}

#[test]
pub(super) fn desktop_archive_starts_at_current_tail_and_pages_history_and_updates_without_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let c = command(&store);
    for revision in 1..=5 {
        let messages = (0..16).map(|i| { let n = (revision - 1) * 16 + i; json!({"id":format!("msg_window_{n}"),"sessionID":c.session_id(),"type":"assistant","text":format!("Grüße 界 {n}")}) }).collect();
        store
            .report_archive(
                c.runner_id,
                c.id,
                ReportArchive {
                    ownership_epoch: 1,
                    batch: ArchiveBatch {
                        session_id: c.session_id(),
                        revision,
                        captured_unix_ms: revision,
                        final_scan_complete: false,
                        messages,
                    },
                },
            )
            .unwrap();
    }
    let latest = store.archive_window(c.id, None, None).unwrap();
    assert_eq!(latest.entries.len(), 32);
    assert_eq!(latest.latest_sequence, 80);
    assert_eq!(latest.next_after, 80);
    assert_eq!(
        latest.entries.last().unwrap().message["text"],
        "Grüße 界 79"
    );
    let older = store
        .archive_window(c.id, None, latest.next_before)
        .unwrap();
    assert_eq!(older.entries.len(), 32);
    let oldest = store.archive_window(c.id, None, older.next_before).unwrap();
    assert_eq!(oldest.entries.len(), 16);
    assert!(oldest.next_before.is_none());
    let sequences = oldest
        .entries
        .iter()
        .chain(&older.entries)
        .chain(&latest.entries)
        .map(|e| e.sequence)
        .collect::<Vec<_>>();
    assert_eq!(sequences, (1..=80).collect::<Vec<_>>());
    store
        .report_archive(
            c.runner_id,
            c.id,
            ReportArchive {
                ownership_epoch: 1,
                batch: ArchiveBatch {
                    session_id: c.session_id(),
                    revision: 6,
                    captured_unix_ms: 6,
                    final_scan_complete: false,
                    messages: vec![json!({"id":"msg_new","text":"Aktuell"})],
                },
            },
        )
        .unwrap();
    let update = store
        .archive_window(c.id, Some(latest.next_after), None)
        .unwrap();
    assert_eq!(update.entries.len(), 1);
    assert_eq!(update.next_after, 81);
    assert!(!update.more_newer);
    assert!(matches!(
        store.archive_window(c.id, Some(1), Some(2)),
        Err(StoreError::Invalid(_))
    ));
}

#[test]
pub(super) fn desktop_archive_bounds_bytes_by_whole_messages_not_text_truncation() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let c = command(&store);
    let text = "x".repeat(5 * 1024 * 1024);
    for revision in 1..=2 {
        store
            .report_archive(
                c.runner_id,
                c.id,
                ReportArchive {
                    ownership_epoch: 1,
                    batch: ArchiveBatch {
                        session_id: c.session_id(),
                        revision,
                        captured_unix_ms: revision,
                        final_scan_complete: false,
                        messages: vec![json!({"id":format!("msg_big_{revision}"),"text":text})],
                    },
                },
            )
            .unwrap();
    }
    let latest = store.archive_window(c.id, None, None).unwrap();
    assert_eq!(latest.entries.len(), 1);
    assert_eq!(
        latest.entries[0].message["text"].as_str().unwrap().len(),
        text.len()
    );
    let older = store
        .archive_window(c.id, None, latest.next_before)
        .unwrap();
    assert_eq!(older.entries.len(), 1);
    assert_eq!(
        older.entries[0].message["text"].as_str().unwrap().len(),
        text.len()
    );
    assert!(older.next_before.is_none());
}
