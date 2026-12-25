#[test]
fn stateless_reviewer_instructions_stay_within_300_words_and_keep_the_decision_contract() {
    let instructions = reviewer_prompt(&serde_json::Value::Null);
    let instructions = instructions.split_once("\n\nEvidence:\n").unwrap().0;
    assert!(instructions.split_whitespace().count() <= 300,
        "Reviewer instructions must stay within the approved 300-word limit");
    assert!(instructions.contains(DEFECT_POLICY), "Keep strict defect validation enabled");
    for example in REVIEW_INSTRUCTIONS.lines().filter(|line| line.starts_with('{')) {
        assert!(parse_decision(example, true).is_some(), "Invalid decision example: {example}");
    }
    assert!(instructions.contains("runner_reports_unchanged_git_tree=true"));
    assert!(instructions.contains("implementation_explicitly_started=true"));
}
