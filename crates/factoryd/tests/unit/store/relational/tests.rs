use super::*;
#[test]
fn stateless_current_archive_membership_uses_only_canonical_state_and_retains_context() {
    let view = include_str!("../../../../postgres/current/archived_intents.sql");
    assert!(view.contains("NOT t.keep_active"));
    for required in [
        "deleted_intents",
        "execution_command IS NOT NULL",
        "requested_session IS NOT NULL",
        "stream_tickets",
        "'cancelled','done','accepted','discussion_closed'",
    ] {
        assert!(view.contains(required), "{required}");
    }
    for retired in [
        "routing_note",
        "publication_confirmed",
        "json",
        "archive_metadata",
        "desktop_metadata",
    ] {
        assert!(!view.contains(retired), "{retired}");
    }
}

#[test]
fn stream_statuses_round_trip_without_json() {
    for value in [
        StreamState::Idle,
        StreamState::Queued,
        StreamState::Running,
        StreamState::WaitingInput,
        StreamState::Pausing,
        StreamState::Paused,
        StreamState::Blocked,
        StreamState::Review,
        StreamState::Completed,
        StreamState::Failed,
    ] {
        assert_eq!(read_stream_status(stream_status(value)).unwrap(), value);
    }
    assert!(read_stream_status("unknown").is_err());
}

#[test]
fn context_tokenizers_round_trip_without_json() {
    for value in [
        ContextTokenizer::Cl100kBase,
        ContextTokenizer::O200kBase,
        ContextTokenizer::P50kBase,
    ] {
        assert_eq!(read_tokenizer(tokenizer(value)).unwrap(), value);
    }
    assert!(read_tokenizer("unknown").is_err());
}
#[test]
fn ticket_statuses_round_trip_without_json() {
    for &value in TicketState::ALL {
        assert_eq!(read_status(ticket_status(value)).unwrap(), value);
    }
    assert!(read_status("unknown").is_err());
}

fn ticket(title: &str) -> Ticket {
    serde_json::from_value(serde_json::json!({
        "id": TicketId::new(), "project_id": ProjectId::new(), "revision": 1,
        "status": "backlog", "title": title, "description": "",
        "acceptance_criteria": "", "priority": 1, "created_unix_ms": 1, "updated_unix_ms": 1,
        "files": [{"name": "notes", "mime": "text/plain", "data": "eA=="}]
    }))
    .unwrap()
}

#[test]
fn stateless_ticket_batches_keep_association_order_and_independent_repeated_records() {
    let first = ticket("first");
    let second = ticket("second");
    let ids = [second.id, first.id, second.id];
    let original = first.files[0].data.as_ptr();
    let mut result = TicketBatch::new(&ids)
        .ordered(BTreeMap::from([(first.id, first), (second.id, second)]))
        .unwrap();
    assert_eq!(result[1].files[0].data.as_ptr(), original);
    assert_eq!(
        result.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["second", "first", "second"]
    );
    result[0].files.clear();
    assert_eq!(result[2].files[0].data, "eA==");
}

#[test]
fn stateless_missing_ticket_fails_the_whole_batch() {
    let first = ticket("first");
    let ids = [first.id, TicketId::new()];
    assert!(matches!(
        TicketBatch::new(&ids).ordered(BTreeMap::from([(first.id, first)])),
        Err(StoreError::NotFound)
    ));
}
