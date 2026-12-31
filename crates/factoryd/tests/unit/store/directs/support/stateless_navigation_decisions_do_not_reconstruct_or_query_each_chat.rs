#[test]
fn stateless_navigation_decisions_do_not_reconstruct_or_query_each_chat() {
    assert!(DECISION_FACTS_SQL.contains("c.id=ANY($1::text[])"));
    assert!(DECISION_FACTS_SQL.contains("m.child_session_id IS NULL"));
    assert!(DECISION_FACTS_SQL.contains("msg_factory_signal_"));
    assert!(DECISION_FACTS_SQL.contains("anchor.message_id=t.message_id"));
    assert!(DECISION_FACTS_SQL.contains("signal.needs_input,signal.completed"));
    assert!(
        DECISION_FACTS_SQL.contains("bool_or(attention.text_utf8=convert_to('completed','UTF8'))")
    );
    for detail in [
        "load_layout",
        "archive_messages_by_sequences",
        "output_utf8",
        "reasoning",
    ] {
        assert!(!DECISION_FACTS_SQL.contains(detail));
    }
}
