#[cfg(test)]
pub fn assignable_sessions(s: &Snapshot, project: ProjectId) -> Vec<RunnerCommand> {
    sessions(s, project, false)
        .into_iter()
        .filter(|c| {
            !s.session_closures
                .iter()
                .any(|v| v.root_command_id == c.session_root())
                && !s.runtime_terminations.iter().any(|v| v.command_id == c.id)
                && !s
                    .commands
                    .iter()
                    .any(|v| v.stream_id == c.stream_id && is_merger(v))
        })
        .collect()
}
