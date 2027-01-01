use super::*;

#[test]
fn stateless_submission_blockers_preserve_concrete_execution_and_preparation_causes() {
    let reasons = integration_blockers_for(
        "conflict",
        false,
        Some("opencode_unavailable"),
        Some("git_failed"),
        false,
        false,
    );
    assert_eq!(reasons, ["opencode_unavailable", "git_failed"]);
    assert!(reasons
        .iter()
        .any(|code| crate::store::factory_merger::blocker_requires_input(code)));
}

#[test]
fn stateless_submission_blockers_keep_questions_and_pause_ahead_of_automatic_retries() {
    assert_eq!(
        integration_blockers_for("conflict", true, Some("execution_idle"), None, true, false,),
        ["paused", "question", "execution_idle"]
    );
    assert_eq!(
        integration_blockers_for("conflict", false, Some("execution_idle"), None, true, false),
        ["question", "execution_idle"]
    );
}

#[test]
fn stateless_submission_blockers_clear_after_resolution_and_never_blame_unrelated_jobs() {
    assert!(integration_blockers_for("conflict", false, None, None, false, false).is_empty());
    assert!(integration_blockers_for(
        "integrated",
        true,
        Some("workspace_failed"),
        Some("git_failed"),
        true,
        true,
    )
    .is_empty());
    assert_eq!(
        integration_blockers_for("conflict", false, None, None, false, true),
        ["agent_failed"]
    );
    assert_eq!(
        integration_blockers_for(
            "conflict",
            false,
            Some("workspace_failed"),
            Some("workspace_failed"),
            false,
            true,
        ),
        ["workspace_failed"]
    );
}

#[test]
fn stateless_submission_read_model_attributes_blockers_only_to_their_owner() {
    let make = |sequence| wire::Integration {
        sequence,
        source: "desktop/test".into(),
        command: None,
        oid: "a".repeat(40),
        status: wire::IntegrationStatus::Conflict,
        base: None,
        resolution: None,
        result: None,
        merger_retry_available: false,
        working: true,
        blocker: None,
        target_confirmed: false,
        delivery_reason: None,
    };
    let blockers = BTreeMap::from([(41, vec!["workspace_failed".into()])]);
    let mut own = make(41);
    let mut unrelated = make(42);
    apply_integration_blocker(&mut own, &blockers, true);
    apply_integration_blocker(&mut unrelated, &blockers, true);
    assert_eq!(own.blocker.as_deref(), Some("workspace_failed"));
    assert!(!own.working);
    assert!(unrelated.blocker.is_none());
    assert!(unrelated.working);

    let mut resolved = make(41);
    apply_integration_blocker(&mut resolved, &BTreeMap::new(), true);
    assert!(resolved.blocker.is_none());
    assert!(resolved.working);
    resolved.status = wire::IntegrationStatus::Integrated;
    apply_integration_blocker(&mut resolved, &blockers, false);
    assert!(resolved.blocker.is_none());
}
