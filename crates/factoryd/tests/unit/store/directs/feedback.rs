use super::*;

#[test]
fn stateless_feedback_never_reopens_a_chat_and_assigns_each_result_its_own_turn() {
    let current = Some(CommandId::new());
    for state in [DirectState::Archiving, DirectState::Archived] {
        assert!(delivery(state, false, false, current).is_none());
    }
    assert!(delivery(DirectState::Open, true, false, current).is_none());
    assert!(delivery(DirectState::Open, false, true, current).is_none());
    assert!(delivery(DirectState::Open, false, false, None).is_none());
    let first = delivery(DirectState::Open, false, false, current).unwrap();
    let second = delivery(DirectState::Open, false, false, current).unwrap();
    assert_eq!(first.0, second.0);
    assert_ne!(prompt_command_id(first.1), prompt_command_id(second.1));
}

#[test]
fn stateless_feedback_receipts_outlive_queue_consumption_and_deduplicate_per_ticket() {
    let schema = include_str!("../../../../postgres/current/direct_feedback.sql");
    assert!(schema.contains("PRIMARY KEY(ticket_id,outcome)"));
    assert!(schema.contains("REFERENCES direct_result_intents(ticket_id)"));
    assert!(!schema.contains("REFERENCES session_prompt_queue"));
    assert!(FEEDBACK_TARGET.contains("FOR NO KEY UPDATE OF d"));
    assert!(FEEDBACK_TARGET
        .contains("NOT EXISTS(SELECT 1 FROM input_purges WHERE ticket_id=r.ticket_id)"));
    assert!(CLAIM_FEEDBACK.ends_with("ON CONFLICT(ticket_id,outcome) DO NOTHING"));
    assert_eq!(
        outcome(TicketState::Done).unwrap().0,
        outcome(TicketState::Accepted).unwrap().0
    );
}

#[test]
fn stateless_feedback_only_after_completion_or_stopped_automation() {
    use TicketState::*;
    for state in [
        Draft,
        InProgress,
        ValidationReviewFailed,
        ValidationExhausted,
        IntegrationRetry,
        TargetMainConfirmed,
        WaitingAcceptance,
        RecoveryQueued,
    ] {
        assert!(outcome(state).is_none(), "{state:?}");
    }
    assert_eq!(outcome(Accepted), outcome(Done));
    assert_eq!(outcome(Cancelled).unwrap().1, "abgebrochen");
    assert_ne!(
        outcome(MergerExhausted).unwrap().0,
        outcome(Accepted).unwrap().0
    );
    assert!(outcome(DiscussionClosed).is_some());
}

#[test]
fn stateless_feedback_keeps_report_as_data_and_reserves_link_namespace() {
    let text = prompt(
        "abgeschlossen",
        "Zwei",
        "Bestätigt",
        "Änderung\n\"Tests\" bestanden",
    );
    assert!(text.contains("Zusammenfassung:\n> Änderung\n> \"Tests\" bestanden"));
    assert!(text.contains("Ergebnis:\n> Bestätigt"));
    assert!(!valid_proposal_key("factory-result:msg_factory_123"));
}
