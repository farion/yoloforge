#[test]
fn stateless_postprocessing_never_treats_auxiliary_agents_as_new_work() {
    for role in ["", "implementer", "direct", "release-agent"] {
        assert!(primary_role(role, false));
        assert!(!primary_role(role, true));
    }
    for role in [
        "supervisor",
        "memorizer",
        "merger",
        "reviewer",
        "orchestrator",
        "orchestrator-question",
    ] {
        assert!(!primary_role(role, false));
    }
    for role in [
        "supervisor",
        "memorizer",
        "orchestrator-memory",
        "orchestrator",
        "orchestrator-question",
    ] {
        assert!(!question_source(role));
    }
    for role in [
        "",
        "implementer",
        "direct",
        "release-agent",
        "reviewer",
        MERGER_ROLE,
    ] {
        assert!(question_source(role));
    }
}
