pub fn can_offer_handoff(s: &Snapshot, root: CommandId) -> bool {
    let Some(command) = s.commands.iter().rev().find(|c| c.session_root() == root) else {
        return false;
    };
    command.state == CommandState::Succeeded
        && implementer_needs_review_snapshot(command)
        && s.tickets.iter().any(|t| {
            t.execution_command == Some(command.id)
                && t.status.permits("handoff")
                && can_take_over_session(s, t.project_id, root)
        })
}
