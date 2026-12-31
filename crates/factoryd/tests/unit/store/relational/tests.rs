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
