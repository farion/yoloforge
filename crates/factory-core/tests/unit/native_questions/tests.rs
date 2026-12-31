use super::*;
use serde_json::json;
#[test]
fn exact_comparison_detects_signed_zero_and_numeric_representation_changes() {
    assert_eq!(json!(-0.0), json!(0.0));
    assert!(!native_value_exact_eq(
        &json!({"values":[-0.0]}),
        &json!({"values":[0.0]})
    ));
    assert!(!native_value_exact_eq(&json!(1.0), &json!(1)));
    assert!(native_value_exact_eq(
        &json!({"z":-0.0,"a":u64::MAX}),
        &serde_json::from_str(r#"{"a":18446744073709551615,"z":-0.0}"#).unwrap()
    ));
}
#[test]
fn closed_questions_preserve_native_fields_conditions_defaults_and_exact_numbers() {
    let original = json!({"id":"frm_test","sessionID":"ses_test","title":"原始\u{0}text","metadata":{},
        "fields":[
            {"key":"text","type":"string","options":[{"value":"a","label":"A","description":""}],
                "default":"","when":[{"key":"enabled","op":"eq","value":false}],"hidden":false,
                "format":"email","minLength":0,"maxLength":9007199254740991u64,"custom":true},
            {"key":"n","type":"integer","minimum":-9223372036854775808i64,"maximum":18446744073709551615u64},
            {"key":"r","type":"number","minimum":"-Infinity","maximum":"Infinity","default":"NaN"},
            {"key":"b","type":"boolean","default":false},
            {"key":"m","type":"multiselect","options":[],"default":["b","a","b"],"minItems":0,"maxItems":3},
            {"key":"external","type":"external","url":"https://example.invalid"}
        ],"state":{"status":"answered","answer":{"text":"","n":18446744073709551615u64,"b":false,"m":["b","a","b"]}}});
    let parsed = NativeQuestionPayload::from_wire(&original).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), original);
}
#[test]
fn unknown_and_null_attributes_cannot_disappear_in_a_typed_question() {
    for raw in [
        json!({"fields":[],"future":true}),
        json!({"fields":null}),
        json!({"metadata":{"unmodeled":{"retain":true}}}),
        json!({"fields":[{"key":"x","type":"string","default":null}]}),
        json!({"fields":[{"key":"x","type":"string","when":[{"key":"x","op":"eq","value":[]}]}]}),
        json!({"source":{"type":"unknown","id":"x","messageID":"m"}}),
    ] {
        assert!(NativeQuestionPayload::from_wire(&raw).is_err(), "{raw}");
    }
}
