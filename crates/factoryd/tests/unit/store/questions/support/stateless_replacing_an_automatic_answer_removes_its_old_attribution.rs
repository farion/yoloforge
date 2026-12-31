#[test]
fn stateless_replacing_an_automatic_answer_removes_its_old_attribution() {
    let mut question: Question = serde_json::from_value(serde_json::json!({
        "id":QuestionId::new(),"command_id":CommandId::new(),"session_id":"ses_existing","revision":4,
        "state":"rejected","answer_request":RequestId::new(),"answer":{"q0":"A"},
        "orchestration_note":"answer queued: the intent selects A",
        "external":{"external_id":"frm_existing","kind":"form","payload":{}}
    })).unwrap();
    let answer = AnswerQuestion {
        request_id: RequestId::new(),
        legacy_revision: None,
        answer: serde_json::json!({"q0":"B"}),
    };
    record_queued_answer(&mut question, &answer);
    assert_eq!(question.answer_request, Some(answer.request_id));
    assert_eq!(question.answer, Some(answer.answer));
    assert!(question.orchestration_note.is_empty());
}
