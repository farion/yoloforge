use super::*;
use serde_json::json;

#[test]
fn stateless_yolo720_typed_answer_storage_keeps_original_utf8() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../shared/question-answer-utf8.json"
    ))
    .unwrap();
    let question: Question = serde_json::from_value(fixture["question"].clone()).unwrap();
    let option = question.external.payload["fields"][0]["options"][0]["value"].clone();
    for original in [json!({"q0":option}), question.answer.clone().unwrap()] {
        let typed = parse(Some(&original)).unwrap().unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap(), original);
        let NativeFormValue::Text(value) = &typed["q0"] else {
            panic!("Expected text answer");
        };
        // save writes value.as_bytes() via PostgreSQL decode(...,'hex');
        // load calls text on the returned bytes. No locale conversion.
        let bytes = value.as_bytes().to_vec();
        assert_eq!(
            hex(&bytes),
            hex(original["q0"].as_str().unwrap().as_bytes())
        );
        assert_eq!(text(bytes).unwrap(), original["q0"].as_str().unwrap());
    }
    assert_eq!(question.answer.unwrap()["q0"], "Standardlizenz bestÃ¤tigen");
}
