use super::*;

#[test]
fn stateless_empty_question_sync_uses_ownership_without_loading_attachments() {
    for state in [
        CommandState::Accepted,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        assert!(empty_inventory(false, CommandKind::RunAgent, state));
        assert!(!empty_inventory(true, CommandKind::RunAgent, state));
        assert!(!empty_inventory(
            false,
            CommandKind::PrepareWorkspace,
            state
        ));
    }
    assert!(!empty_inventory(
        false,
        CommandKind::RunAgent,
        CommandState::Pending
    ));
}
#[test]
fn stateless_root_question_refresh_never_settles_a_waiting_child() {
    assert!(snapshot_covers_session(false, "ses_main", "ses_main"));
    assert!(!snapshot_covers_session(false, "ses_main", "ses_child"));
    assert!(snapshot_covers_session(true, "ses_main", "ses_child"));
}
