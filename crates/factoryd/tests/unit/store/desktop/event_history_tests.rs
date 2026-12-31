use super::*;

#[test]
fn stateless_tab_activity_resolves_logical_owners_without_live_or_archive_reads() {
    let status = activity::tab_status_sql();
    assert!(
        status.contains("requested_intent.execution_command"),
        "Intent activity must resolve the assignment on the server, not from a viewed phase"
    );
    assert!(
        status.contains("d.id IS NOT NULL AND c.runner_id<>$5 AND c.state"),
        "A Factory-owned Engineer is not an offline external Runner"
    );
    assert!(status.contains("requested_intent.project_id=tab.project"));
    assert!(status.contains("ORDER BY tab.position"));
    for forbidden in [
        "archive_status",
        "archive_messages",
        "OpenCodeClient",
        "reqwest",
        "conversation_window",
    ] {
        assert!(
            !status.contains(forbidden),
            "Status reads must not load or inspect native history: {forbidden}"
        );
    }
}

#[test]
fn stateless_runner_activity_distinguishes_work_waiting_and_queue() {
    use factory_protocol::RunnerActivity;
    for (state, phase, question, expected) in [
        (
            "pending",
            None,
            false,
            RunnerActivity {
                queued: 1,
                ..Default::default()
            },
        ),
        (
            "accepted",
            None,
            false,
            RunnerActivity {
                running: 1,
                ..Default::default()
            },
        ),
        (
            "accepted",
            Some("running"),
            true,
            RunnerActivity {
                waiting: 1,
                ..Default::default()
            },
        ),
        (
            "accepted",
            Some("waiting_input"),
            true,
            RunnerActivity {
                waiting: 1,
                ..Default::default()
            },
        ),
        (
            "accepted",
            Some("waiting_input"),
            false,
            RunnerActivity::default(),
        ),
        (
            "accepted",
            Some("finalizing"),
            true,
            RunnerActivity {
                running: 1,
                ..Default::default()
            },
        ),
        (
            "accepted",
            Some("succeeded"),
            true,
            RunnerActivity::default(),
        ),
        ("accepted", Some("unknown"), true, RunnerActivity::default()),
        (
            "succeeded",
            Some("running"),
            false,
            RunnerActivity::default(),
        ),
    ] {
        let mut actual = RunnerActivity::default();
        let shown_in_work_list = count_runner_command(&mut actual, state, phase, question);
        assert_eq!(actual, expected, "{state}, {phase:?}, question={question}");
        assert_eq!(shown_in_work_list, expected.running == 1);
    }
}

#[test]
fn stateless_runner_work_includes_commands_without_intent_metadata() {
    let mut observation = RunnerObservation::default();
    let runner = RunnerId::new();
    for (kind, role, state, phase) in [
        ("checkpoint", None, "accepted", None),
        ("run_agent", Some("merger"), "accepted", Some("running")),
        ("target_git", None, "pending", None),
    ] {
        observation.record(
            runner,
            state,
            phase,
            false,
            RunnerWork {
                kind: kind.into(),
                role: role.map(str::to_owned),
                project: "Project".into(),
                intent_key: None,
                title: None,
            },
        );
    }
    assert_eq!(
        observation.counts[&runner],
        RunnerActivity {
            running: 2,
            waiting: 0,
            queued: 1
        }
    );
    let kinds = observation.work[&runner]
        .iter()
        .map(|work| work.kind.as_str())
        .collect::<Vec<_>>();
    assert_eq!(kinds, ["checkpoint", "run_agent"]);
}

fn summary(sequence: u64) -> FactoryEvent {
    event_history_summary(
        (
            sequence,
            "command.updated".into(),
            CommandId::new().to_string(),
            u64::MAX,
        ),
        Some("succeeded".into()),
        Some("run_agent".into()),
        Some("completed".into()),
        Some(RunnerId::new().to_string()),
    )
}

#[test]
fn stateless_request_latency_history_is_one_metadata_query_without_payload_hydration() {
    for forbidden in ["event_nodes", "payload", "SELECT *", "JOIN", "OFFSET"] {
        assert!(!EVENT_HISTORY_SQL.contains(forbidden));
    }
    assert!(EVENT_HISTORY_SQL.contains("sequence<$1"));
    assert!(EVENT_HISTORY_SQL.contains("ORDER BY sequence DESC NULLS LAST LIMIT 101"));
    let event = summary(1);
    assert_eq!(event.payload["state"], "succeeded");
    assert_eq!(event.payload["kind"], "run_agent");
    assert_eq!(event.payload["agent_progress"]["phase"], "completed");
    assert!(event.payload.get("runner_id").is_some());
    assert!(event.payload.get("prompt").is_none());
    assert!(event.payload.get("result").is_none());
}

#[test]
fn stateless_request_latency_history_size_and_cursor_keep_complete_pages_without_gaps() {
    let first = event_history_page((22..=122).rev().map(summary).collect()).unwrap();
    assert_eq!(first.events.len(), 100);
    assert_eq!(first.events.first().unwrap().sequence, 23);
    assert_eq!(first.events.last().unwrap().sequence, 122);
    assert_eq!(first.next_before, Some(23));
    let bytes = serde_json::to_vec(&first).unwrap().len();
    println!("100 event summaries: {bytes} uncompressed JSON bytes");
    assert!(bytes < 200_000);
    let older = event_history_page((1..23).rev().map(summary).collect()).unwrap();
    assert_eq!(older.next_before, None);
    assert_eq!(
        older.events.last().unwrap().sequence + 1,
        first.events[0].sequence
    );
    let empty = event_history_page(Vec::new()).unwrap();
    assert!(empty.events.is_empty());
    assert!(empty.next_before.is_none());
}

#[test]
fn stateless_request_latency_history_rejects_oversize_metadata_without_altering_it() {
    let mut event = summary(1);
    event.aggregate_id = "x".repeat(200_000);
    assert!(matches!(
        event_history_page(vec![event]),
        Err(StoreError::Internal)
    ));
}
