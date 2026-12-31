#[test]
fn failed_turn_without_an_assistant_ends_only_its_delivered_prompt() {
    let mut session = serde_json::json!({"outcome":"failed","time":{"busy":10,"idle":20}});
    assert!(failed_prompt_outcome(&session, Some(10.0), false));
    assert!(!failed_prompt_outcome(&session, Some(21.0), false));
    assert!(!failed_prompt_outcome(&session, Some(10.0), true));
    assert!(!failed_prompt_outcome(&session, None, false));
    session["time"]["busy"] = serde_json::json!(30);
    assert!(
        !failed_prompt_outcome(&session, Some(10.0), false),
        "a newer execution must not inherit the previous failure"
    );
    session["time"]["busy"] = serde_json::json!(10);
    for outcome in ["succeeded", "interrupted"] {
        session["outcome"] = serde_json::json!(outcome);
        assert!(!failed_prompt_outcome(&session, Some(10.0), false));
    }
}
