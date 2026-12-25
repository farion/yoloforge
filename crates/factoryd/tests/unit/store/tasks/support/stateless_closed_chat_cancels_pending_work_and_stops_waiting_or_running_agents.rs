#[test]
fn stateless_closed_chat_cancels_pending_work_and_stops_waiting_or_running_agents() {
    use ClosedCommandAction::*;
    use CommandKind::*;
    use CommandState::*;
    for kind in [PrepareWorkspace, RunAgent] {
        assert_eq!(closed_command_action(Pending, kind), CancelPending);
        for state in [Succeeded, Failed] {
            assert_eq!(closed_command_action(state, kind), Wait);
        }
    }
    // Accepted includes agents waiting for a form/permission reply.
    assert_eq!(closed_command_action(Accepted, RunAgent), StopAgent);
    // Workspace preparation may finish, but closing clears the pending prompt.
    assert_eq!(closed_command_action(Accepted, PrepareWorkspace), Wait);
}
