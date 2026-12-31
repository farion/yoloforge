#[test]
fn release_continuation_accepts_a_new_head_in_the_same_checkout() {
    let prior = Workspace {
        path: "/repo".into(),
        branch: "main".into(),
        base_commit: "old".into(),
    };
    let mut current = Workspace {
        base_commit: "new".into(),
        ..prior.clone()
    };
    let role = factory_protocol::releases::AGENT_ROLE;
    assert!(same_continuation_workspace(role, &prior, &current));
    assert!(!same_continuation_workspace(
        "implementer",
        &prior,
        &current
    ));
    current.branch = "other".into();
    assert!(!same_continuation_workspace(role, &prior, &current));
    current.branch = prior.branch.clone();
    current.path = "/other".into();
    assert!(!same_continuation_workspace(role, &prior, &current));
}
