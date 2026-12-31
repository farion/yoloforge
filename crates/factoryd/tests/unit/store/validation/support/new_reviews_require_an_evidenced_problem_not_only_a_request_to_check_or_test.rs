#[test]
fn new_reviews_require_an_evidenced_problem_not_only_a_request_to_check_or_test() {
    let check = r#"{"action":"rework","followup":"Check the draft preview path and rerun the tests because the diff is truncated."}"#;
    assert!(parse_decision(check, true).is_none());
    assert!(
        matches!(parse_decision(check, false), Some(Decision::Rework { .. })),
        "Legacy in-flight decisions remain readable"
    );
    assert!(parse_decision(r#"{"action":"rework","problem":"","evidence":"More proof needed","followup":"Test again"}"#, true).is_none());
    assert!(parse_decision(
        r#"{"action":"uncertain","reason":"Cannot see the call site","next_step":"Inspect it"}"#,
        true
    )
    .is_none());
    assert!(parse_decision(
        r#"{"action":"clarify","question":"Did you test it?"}"#,
        true
    )
    .is_none());
    assert!(matches!(
        parse_decision(r#"{"action":"approve"}"#, true),
        Some(Decision::Approve { .. })
    ));
    assert!(matches!(
        parse_decision(
            r#"{"action":"rework","problem":"Closing the image preview discards the draft.","evidence":"The Implementer reports that the draft-preservation test fails because closing clears the draft.","followup":"Keep the draft mounted when closing the preview."}"#,
            true
        ),
        Some(Decision::Rework { .. })
    ));
}
