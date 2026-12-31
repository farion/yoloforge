#[test]
fn chat_saved_links_require_a_factory_result_not_merely_approval() {
    let ticket = TicketId::new();
    let mut question = ExternalQuestion {
        kind: QuestionKind::Permission,
        external_id: "chat".into(),
        payload: serde_json::json!({"action":INTENT_APPROVAL,
            "metadata":{"direct_intent":{"title":"Title","prompt":"Brief","enqueue":false}}}),
    };
    assert!(DirectIntent::saved_result(&question).is_none());
    let original = question.clone();
    for (stage, draft) in [("draft", true), ("queued", false)] {
        question.payload["ticket_id"] = serde_json::json!(ticket);
        question.payload["stage"] = stage.into();
        assert_eq!(DirectIntent::saved_result(&question), Some((ticket, draft)));
        assert_eq!(
            DirectIntent::native_request(&question),
            original,
            "saved links cannot change native request identity"
        );
    }
}
