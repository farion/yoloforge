#[test]
fn stateless_reviewer_prompt_preserves_evidence_separately_from_instructions() {
    let evidence = serde_json::json!({
        "original_request": "Implement the export",
        "implementation_followup": "Use JSON",
        "latest_implementer_answered_questions": [{"answer": "UTF-8"}],
        "latest_implementer_report": "Completed.\nEvidence:\nReport details",
        "manual_handoff": {"user": "Keep the existing import"},
        "runner_reports_unchanged_git_tree": false,
        "implementation_explicitly_started": true,
    });
    let prompt = reviewer_prompt(&evidence);
    let (_, data) = prompt.split_once("\n\nEvidence:\n").unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(data).unwrap(),
        evidence
    );
}
