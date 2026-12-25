#[test]
fn stateless_retired_engineer_has_no_publication_or_session_revival_workers() {
    for (source, functions) in [
        (include_str!("../../../../../src/store/project_checks.rs"), &[
            "pending_engineer_publications", "engineer_publication_needed", "engineer_release_request",
            "engineer_publication", "engineer_publication_at_source", "engineer_publication_error",
            "publish_engineer", "record_engineer_publication",
        ][..]),
        (include_str!("../../../../../src/store/directs.rs"), &["retire_deleted_engineer_context", "reset_engineer_session"][..]),
        (include_str!("../../../../../src/store/directs/logic.rs"), &["engineer_checkout", "publication_source_matches"][..]),
        (include_str!("../../../../../src/store/project_agents.rs"), &["engineer_deletion"][..]),
        (include_str!("../../../../../../factory-runner/src/project_checks.rs"), &["publish_engineer"][..]),
        (include_str!("../../../../../src/store/releases.rs"), &["checkout"][..]),
    ] {
        for function in functions {
            assert!(!source.contains(&format!("fn {function}(")), "Retired worker {function} must not be reintroduced");
        }
    }
}
