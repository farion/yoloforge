#[test]
fn stateless_directs_do_not_need_a_factory_session_slot() {
    for role in [factory_protocol::directs::ROLE, MERGER_ROLE] {
        assert!(!uses_factory_session_slot(
            CommandKind::RunAgent,
            Some((role, false))
        ));
    }
    assert!(!uses_factory_session_slot(
        CommandKind::PrepareWorkspace,
        None
    ));
    assert!(!uses_factory_session_slot(
        CommandKind::RunAgent,
        Some(("reviewer", true))
    ));
    for role in ["", "implementer"] {
        assert!(uses_factory_session_slot(
            CommandKind::RunAgent,
            Some((role, false))
        ));
    }
}
