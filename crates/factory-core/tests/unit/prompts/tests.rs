#[test]
fn implementer_omits_empty_profile_and_preserves_user_request() {
    let profile = crate::ExecutionProfile::default();
    let prompt = super::implementer_prompt("Bitte diskutieren.\n", &profile, "Keine Tags.");
    assert!(prompt.starts_with("Bitte diskutieren.\n"));
    assert!(!prompt.contains("Project execution profile:"));
    assert!(!prompt.contains("Toolchain:"));
    assert!(!prompt.contains("Start command:"));
    assert!(!prompt.contains("Test command:"));
    assert!(prompt.contains("Keine Tags."));
    assert!(prompt.contains("question-Tool"));
    assert!(!prompt.contains("factory_handoff"));
}

#[test]
fn implementer_combines_parallel_work_with_failure_analysis_and_final_checks() {
    let prompt = super::implementer_prompt("Auftrag", &crate::ExecutionProfile::default(), "");
    for rule in [
        "unabhängige Abfragen parallel",
        "ohne den gerade geprüften Stand zu verändern",
        "nach zwei Korrekturversuchen",
        "deine Annahmen und die Architektur",
        "gezielte Regressionstests",
        "erforderlichen Gesamtprüfungen",
    ] {
        assert!(prompt.contains(rule), "{rule}");
    }
}

#[test]
fn implementer_includes_only_configured_profile_fields() {
    let mut profile = crate::ExecutionProfile::default();
    profile.toolchain = "Rust 2021".into();
    profile.start_command = " \n ".into();
    profile.test_command = "cargo test".into();
    let prompt = super::implementer_prompt("Auftrag", &profile, "Keine Tags.");
    assert!(prompt.contains(
        "\n\nProject execution profile:\nToolchain: Rust 2021\nTest command: cargo test"
    ));
    assert!(!prompt.contains("Start command:"));
}

#[test]
fn implementer_keeps_followup_questions_inside_the_outstanding_decision() {
    let prompt =
        super::implementer_prompt("Bildzoom umsetzen", &crate::ExecutionProfile::default(), "");
    for rule in [
        "Custom-Antwort keine automatische",
        "Entscheidung tatsächlich vorliegt",
        "erneut über das question-Tool",
        "Nach der Entscheidung arbeite automatisch weiter",
        "weder den Turn beenden noch an Review übergeben",
    ] {
        assert!(prompt.contains(rule), "{rule}");
    }
    let automatic = super::implementer_handoff(false);
    assert!(automatic.contains("Ein beendeter Antwort-Turn allein ist keine Review-Freigabe"));
    assert!(automatic.contains("Entscheidung erneut über das"));
}

#[test]
fn implementer_handoff_separates_automatic_and_manual_policies() {
    let automatic = super::implementer_handoff(false);
    let manual = super::implementer_handoff(true);
    assert!(automatic.contains("Bei abgeschlossenem Implementierungsauftrag"));
    assert!(!automatic.contains("manuell"));
    assert!(manual.contains("nur auf ausdrücklichen"));
    assert!(manual.contains("delegiertem Workflow-Abschluss"));
    assert!(!manual.contains("Bei abgeschlossenem Implementierungsauftrag"));
    for prompt in [automatic, manual] {
        assert!(prompt.starts_with("\nFactory workflow handoff:"));
        assert!(prompt.contains("Nach bestätigter Übergabe"));
        assert!(prompt.contains("Bei Ablehnung"));
        assert!(prompt.contains("kein Deployment"));
    }
}

#[test]
fn removes_only_the_final_file_line_ending() {
    for (text, expected) in [
        ("", ""),
        ("\n", ""),
        ("\r\n", ""),
        ("ä", "ä"),
        ("ä\n", "ä"),
        ("ä\r\n", "ä"),
        ("prompt \n\n", "prompt \n"),
        ("prompt\r", "prompt\r"),
    ] {
        assert_eq!(super::without_file_newline(text), expected);
    }
}

#[test]
fn preserves_leading_and_interpolated_whitespace() {
    assert_eq!(
        embedded_prompt!("orchestrator/attachment-names.md", files = "{files}\n\n"),
        "\nAttached task files: {files}\n\n"
    );
    assert!(embedded_prompt!("implementer/recover-runner-reboot.md").starts_with("\n\n"));
    assert!(!crate::INTENT_RECOVERY_PROMPT.ends_with('\n'));
}
#[test]
fn factory_orientation_is_shared_system_text_without_live_project_state() {
    let prompt = super::FACTORY_CONTEXT_SYSTEM;
    assert_eq!(
        prompt,
        include_str!("../../../../../prompts/shared/factory-context.md").trim_end_matches('\n')
    );
    assert!(prompt.starts_with("You work within YoloForge."));
    assert!(prompt.contains("role-specific instructions"));
    assert!(prompt.contains("grants no additional tools, permissions or authority"));
    assert!(prompt.contains("Current state belongs in targeted lookups"));
    assert!(!prompt.contains("{project"));
    assert!(!prompt.contains("{intent"));
}
