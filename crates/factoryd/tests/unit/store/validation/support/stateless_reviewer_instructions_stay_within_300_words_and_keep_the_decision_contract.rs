#[test]
fn noca_24_explicit_publication_request_stays_with_factory_even_after_rework() {
    let evidence = serde_json::json!({
        "original_request": "Änderungen auf main übernehmen und pushen",
        "latest_implementer_report": "Umsetzung fertig, kein Push oder Merge",
        "prior_report_and_requested_rework": [["Veröffentlichung fehlt", "Auf main pushen"]]
    });
    let prompt = reviewer_prompt(&evidence);
    let (rules, data) = prompt.split_once("\n\nEvidence:\n").unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(data).unwrap(),
        evidence
    );
    assert!(rules.contains(
        "Commit, Merge auf den Zielbranch und Push dieses Arbeitsstands sind Aufgaben der Factory"
    ));
    assert!(rules.contains(
        "Auch bei ausdrücklichem Nutzerwunsch ist die ausstehende Veröffentlichung kein Mangel"
    ));
    assert!(rules.contains("Verlange dafür keine Nacharbeit"));
}

#[test]
fn stateless_reviewer_instructions_stay_within_300_words_and_keep_the_decision_contract() {
    let instructions = reviewer_prompt(&serde_json::Value::Null);
    let instructions = instructions.split_once("\n\nEvidence:\n").unwrap().0;
    assert!(
        instructions.split_whitespace().count() <= 300,
        "Reviewer instructions must stay within the approved 300-word limit"
    );
    assert!(
        instructions.contains(DEFECT_POLICY),
        "Keep strict defect validation enabled"
    );
    for example in REVIEW_INSTRUCTIONS
        .lines()
        .filter(|line| line.starts_with('{'))
    {
        assert!(
            parse_decision(example, true).is_some(),
            "Invalid decision example: {example}"
        );
    }
    assert!(instructions.contains("runner_reports_unchanged_git_tree=true"));
    assert!(instructions.contains("implementation_explicitly_started=true"));
}
