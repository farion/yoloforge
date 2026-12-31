use super::*;
use axum::{body::Body, extract::FromRequest, http::Request, Json};
use serde_json::{json, Value};

#[test]
fn stateless_runner_question_bodies_follow_identity_and_revision_only() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../shared/question-answer-utf8.json"
    ))
    .unwrap();
    let stored: Question = serde_json::from_value(fixture["question"].clone()).unwrap();
    let cache = Bodies::default();
    cache.remember(&stored);
    let mut current = stored.clone();
    current.external.payload = Value::Null;
    current.answer = None;
    current.orchestration_note = "current header".into();
    assert!(cache.restore(&mut current));
    assert_eq!(current.external.payload, stored.external.payload);
    assert_eq!(current.answer, stored.answer);
    assert_eq!(current.orchestration_note, "current header");
    current.update_seq.0 += 1;
    assert!(!cache.restore(&mut current));
    current.update_seq = stored.update_seq;
    current.id = QuestionId::new();
    assert!(!cache.restore(&mut current));
}

#[test]
fn stateless_terminal_maintenance_reads_only_saved_handoff_replies() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../shared/question-answer-utf8.json"
    ))
    .unwrap();
    let form: Question = serde_json::from_value(fixture["question"].clone()).unwrap();
    let mut handoff = form.clone();
    handoff.external.kind = QuestionKind::Permission;
    handoff.external.payload = json!({"action":FACTORY_HANDOFF_ACTION});
    handoff.state = QuestionState::AnswerQueued;
    handoff.answer = Some(json!({"decision":"once"}));
    let mut newer = handoff.clone();
    newer.id = QuestionId::new();
    newer.state = QuestionState::Answered;
    assert!(terminal_handoff_replies(
        CommandState::Succeeded,
        vec![handoff.clone(), newer.clone()]
    )
    .unwrap()
    .is_empty());
    newer.state = QuestionState::Unknown;
    let pending = terminal_handoff_replies(
        CommandState::Succeeded,
        vec![handoff.clone(), newer.clone()],
    )
    .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].question, newer);
    for state in [CommandState::Succeeded, CommandState::Failed] {
        for delivery in [QuestionState::AnswerQueued, QuestionState::Unknown] {
            handoff.state = delivery;
            let result =
                terminal_handoff_replies(state, vec![form.clone(), handoff.clone()]).unwrap();
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].question, handoff);
            assert!(result[0].answer_images.is_empty());
        }
        for settled in [
            QuestionState::Pending,
            QuestionState::Answered,
            QuestionState::Rejected,
        ] {
            handoff.state = settled;
            assert!(terminal_handoff_replies(state, vec![handoff.clone()])
                .unwrap()
                .is_empty());
        }
        handoff.state = QuestionState::AnswerQueued;
        let mut unsaved = handoff.clone();
        unsaved.answer_request = None;
        assert!(terminal_handoff_replies(state, vec![unsaved])
            .unwrap()
            .is_empty());
    }
    for state in [CommandState::Pending, CommandState::Accepted] {
        assert!(terminal_handoff_replies(state, vec![handoff.clone()]).is_none());
    }
}

#[tokio::test]
async fn stateless_yolo720_http_value_reaches_queued_storage_without_recoding() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../../shared/question-answer-utf8.json"
    ))
    .unwrap();
    let original: Question = serde_json::from_value(fixture["question"].clone()).unwrap();
    let option = original.external.payload["fields"][0]["options"][0]["value"].clone();
    for answer in [json!({"q0":option}), original.answer.clone().unwrap()] {
        let body = json!({"request_id":original.answer_request.unwrap(),"answer":answer});
        let request = Request::builder()
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap();
        let Json(received) = Json::<AnswerQuestionWithImages>::from_request(request, &())
            .await
            .unwrap();
        let native = AnswerQuestion {
            request_id: received.request_id,
            legacy_revision: received.legacy_revision,
            answer: received.answer,
        };
        let mut question = original.clone();
        // Same mutation called by queue_answer immediately before save.
        record_queued_answer(&mut question, &native);
        assert_eq!(question.answer_request, original.answer_request);
        assert_eq!(question.state, QuestionState::AnswerQueued);
        assert_eq!(question.external, original.external);
        let stored = super::super::question_answers::parse(question.answer.as_ref())
            .unwrap()
            .unwrap();
        assert_eq!(serde_json::to_value(stored).unwrap(), answer);
    }
    assert_eq!(original.answer.unwrap()["q0"], "Standardlizenz bestÃ¤tigen");
}
