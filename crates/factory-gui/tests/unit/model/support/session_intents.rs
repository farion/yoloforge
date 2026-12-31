/// Include both assigned and queued Intents. An explicitly selected Intent can
/// also be shown here when viewing a run outside its original session.
#[cfg(test)]
pub fn session_intents(s: &Snapshot, root: CommandId, selected: Option<TicketId>) -> Vec<&Ticket> {
    let commands: Vec<_> = s
        .commands
        .iter()
        .filter(|c| c.kind == CommandKind::RunAgent && c.session_root() == root)
        .collect();
    let project = commands
        .iter()
        .min_by_key(|c| c.created_unix_ms)
        .and_then(|c| command_project(s, c));
    // Publication moves an Intent's execution pointer to the Merger. Use
    // its explicit source chain to put the Intent back in the original session.
    let executions: BTreeMap<_, _> = s
        .tickets
        .iter()
        .filter_map(|ticket| {
            let id = ticket.execution_command?;
            let source = s
                .commands
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| publication_session_source(s, c))
                .map_or(id, |c| c.id);
            Some((ticket.id, source))
        })
        .collect();
    let runs: Vec<_> = commands
        .iter()
        .filter_map(|c| Some((c.id, s.streams.iter().find(|w| w.id == c.stream_id)?)))
        .collect();
    let mut intents: Vec<_> = s
        .tickets
        .iter()
        .filter(|t| {
            selected == Some(t.id)
                || (t.status != TicketState::Draft
                    && ((t.requested_session == Some(root)
                        && t.execution_command.is_none()
                        && Some(t.project_id) == project)
                        || runs.iter().any(|(id, stream)| {
                            stream.project_id == t.project_id
                                && (t.execution_command == Some(*id)
                                    || executions.get(&t.id) == Some(id)
                                    || (t.execution_command.is_none()
                                        && *id == root
                                        && stream.ticket_ids.contains(&t.id)))
                        })))
        })
        .collect();
    intents.sort_by_key(|t| std::cmp::Reverse((t.created_unix_ms, t.id)));
    intents
}
