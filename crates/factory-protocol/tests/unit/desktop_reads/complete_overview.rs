use super::*;

#[test]
fn overview_exceeds_old_page_and_byte_limits_without_losing_rows_or_context() {
    let project = ProjectId::new();
    let snapshot = serde_json::from_value(serde_json::json!({
        "protocol_version":crate::PROTOCOL_VERSION,"server_version":"test",
        "boot_id":factory_core::BootId::new(),"revision":7,"runners":[],
    }))
    .unwrap();
    let rows = (1..=250)
        .rev()
        .map(|time| {
            let ticket: factory_core::Ticket = serde_json::from_value(serde_json::json!({
                "id":TicketId::new(),"project_id":project,"revision":1,"key":format!("INT-{time}"),
                "title":"row".repeat(50),"description":"preview ".repeat(40),
                "acceptance_criteria":"","priority":1,"status":"backlog",
                "created_unix_ms":time,"updated_unix_ms":time,
            }))
            .unwrap();
            IntentRow::from_ticket(&ticket)
        })
        .collect::<Vec<_>>();
    let mut response = ViewResponse {
        runner_offline: false,
        overview_counts: Some(OverviewCounts {
            orchestrator: 250,
            ..Default::default()
        }),
        activity_counts: None,
        direct_counts: None,
        navigation: None,
        project_picker: Default::default(),
        previous: None,
        next: None,
        next_sequence: None,
        counts: vec![],
        snapshot,
        rows,
    };
    let oldest = response.rows.last().unwrap().id;
    let command = CommandId::new();
    response
        .snapshot
        .intent_routing_commands
        .insert(oldest, command);
    response
        .snapshot
        .token_totals
        .by_intent
        .insert(oldest, 1234);
    response.snapshot.intent_line_counts.insert(
        oldest,
        crate::IntentLineCounts {
            added: "0".into(),
            removed: "51".into(),
        },
    );
    let bytes = encode_view_response(&response, "overview").unwrap();
    assert!(bytes.len() > RESPONSE_LIMIT);
    let decoded: ViewResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(decoded.rows, response.rows);
    assert_eq!(decoded.snapshot.intent_routing_commands[&oldest], command);
    assert_eq!(decoded.snapshot.token_totals.by_intent[&oldest], 1234);
    assert_eq!(
        decoded.snapshot.intent_line_counts,
        response.snapshot.intent_line_counts
    );
    assert!(decoded.next.is_none() && decoded.previous.is_none());
    for view in [
        "tasks",
        "sessions",
        "infrastructure",
        "intent",
        "metadata",
        "",
    ] {
        assert_eq!(view_response_limit(view), Some(RESPONSE_LIMIT));
        assert!(matches!(
            encode_view_response(&response, view),
            Err(ResponseEncodingError::TooLarge(_))
        ));
    }
    assert!(shrink_intent_page(&mut response, false));
    assert!(!response.snapshot.intent_line_counts.contains_key(&oldest));
}

#[test]
fn retired_overview_continuation_flag_is_not_a_compatibility_path() {
    assert!(serde_json::from_value::<ViewQuery>(serde_json::json!({
        "view":"overview","overview_page_only":true,
    }))
    .is_err());
    assert!(!serde_json::to_value(ViewQuery::default())
        .unwrap()
        .as_object()
        .unwrap()
        .contains_key("overview_page_only"));
}
