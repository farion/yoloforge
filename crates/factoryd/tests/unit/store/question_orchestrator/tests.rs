use super::*;
use serde_json::json;
#[test]
fn stateless_yolo720_automation_does_not_queue_the_corrupted_option() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../shared/question-answer-utf8.json"
    ))
    .unwrap();
    let question: Question = serde_json::from_value(fixture["question"].clone()).unwrap();
    let intact = json!({"q0":question.external.payload["fields"][0]["options"][0]["value"]});
    let summary = json!({"action":"answer","answer":intact,"reason":"Test fixture"}).to_string();
    let Decision::Answer { answer, .. } = serde_json::from_str::<Decision>(&summary).unwrap()
    else {
        panic!("Expected answer decision");
    };
    assert!(valid_answer(&question, &answer));
    assert_eq!(answer, intact);
    assert!(!valid_answer(&question, question.answer.as_ref().unwrap()));
    // Documented FAQ automation also cannot choose a value for this
    // custom-enabled question, and thus cannot recode its option.
    let schema = form_schema(&question).unwrap();
    let note = json!({"form":schema,"answer":intact}).to_string();
    assert!(approved_form_answer(&schema, &note).is_none());
}

fn question(kind: QuestionKind, payload: serde_json::Value) -> Question {
    Question {
        observed_unix_ms: None,
        orchestration_note: String::new(),
        id: QuestionId::new(),
        command_id: CommandId::new(),
        session_id: "session".into(),
        update_seq: Revision(1),
        state: QuestionState::Pending,
        answer: None,
        answer_request: None,
        external: ExternalQuestion {
            kind,
            external_id: "test-question".into(),
            payload,
        },
    }
}

#[test]
fn model_form_answers_must_match_the_form_schema() {
    let form = question(
        QuestionKind::Form,
        json!({"fields":[
            {"key":"choice","type":"string","required":true,"options":[{"value":"keep"}]}
        ]}),
    );
    assert!(valid_answer(&form, &json!({"choice":"keep"})));
    assert!(!valid_answer(&form, &json!({"decision":"once"})));
    assert!(!valid_answer(
        &form,
        &json!({"choice":"keep","decision":"once"})
    ));
    assert!(!valid_answer(&form, &json!({"choice":"not an option"})));

    // A form may legitimately declare this field. Its answer is still
    // delivered as form data, not as a reply to a permission request.
    let form = question(
        QuestionKind::Form,
        json!({"fields":[{"key":"decision","type":"string"}]}),
    );
    assert!(valid_answer(&form, &json!({"decision":"once"})));
}

#[test]
fn model_cannot_grant_broad_or_sensitive_permissions() {
    let mut q = question(
        QuestionKind::Permission,
        json!({"action":"read","resources":["src/lib.rs"]}),
    );
    assert!(valid_answer(&q, &json!({"decision":"once"})));
    assert!(!valid_answer(&q, &json!({"choice":"keep"})));
    assert!(!valid_answer(&q, &json!({"decision":"always"})));
    for resource in ["/etc/hosts", "../private", ".env", "src/**", "C:/temp"] {
        q.external.payload["resources"] = json!([resource]);
        assert!(!valid_answer(&q, &json!({"decision":"once"})));
    }
    q.external.payload = json!({"action":"bash","resources":["git status"]});
    assert!(!valid_answer(&q, &json!({"decision":"once"})));
}
