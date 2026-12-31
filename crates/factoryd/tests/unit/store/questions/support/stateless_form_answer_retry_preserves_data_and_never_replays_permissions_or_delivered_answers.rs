#[test]
fn stateless_form_answer_retry_preserves_data_and_never_replays_permissions_or_delivered_answers() {
    let original: Question = serde_json::from_value(serde_json::json!({
        "id":QuestionId::new(),"command_id":CommandId::new(),"session_id":"ses_existing","revision":4,
        "state":"unknown","answer_request":RequestId::new(),"answer":{"q0":"Bestätigte Quelldaten"},
        "external":{"external_id":"frm_existing","kind":"form","payload":{
            "metadata":{"tool":{"id":"call_existing","messageID":"msg_existing"}}}}
    })).unwrap();
    let mut retry = original.clone();
    let request = RequestId::new();
    retry_stored_form(&mut retry, request).unwrap();
    assert_eq!(retry.state, QuestionState::AnswerQueued);
    assert_eq!(retry.answer_request, Some(request));
    assert_eq!(retry.answer, original.answer);
    assert_eq!(retry.external, original.external);
    assert_eq!(retry.command_id, original.command_id);
    for state in [
        QuestionState::Pending,
        QuestionState::Answered,
        QuestionState::AnswerQueued,
    ] {
        let mut wrong = original.clone();
        wrong.state = state;
        assert!(retry_stored_form(&mut wrong, request).is_err());
    }
    let mut permission = original.clone();
    permission.external.kind = QuestionKind::Permission;
    assert!(retry_stored_form(&mut permission, request).is_err());
    let mut missing = original.clone();
    missing.answer = None;
    assert!(retry_stored_form(&mut missing, request).is_err());
    missing = original.clone();
    missing.answer_request = None;
    assert!(retry_stored_form(&mut missing, request).is_err());
    missing = original;
    missing.external.payload = serde_json::json!({});
    assert!(retry_stored_form(&mut missing, request).is_err());
}
