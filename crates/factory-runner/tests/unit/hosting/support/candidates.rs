#[cfg(test)]
fn candidates(
    snapshot: &factory_protocol::Snapshot,
    runner: RunnerId,
    project: ProjectId,
) -> Vec<CommandId> {
    if snapshot
        .projects
        .iter()
        .find(|p| p.id == project)
        .is_none_or(|p| p.paused)
    {
        return Vec::new();
    }
    snapshot.commands.iter().filter(|c|c.kind==CommandKind::ReviewCheckpoint && c.state==CommandState::Succeeded
        && c.runner_id==runner && snapshot.streams.iter().any(|s|s.id==c.stream_id && s.project_id==project
            && s.runner_id==runner && s.ownership_epoch==c.ownership_epoch)
        && matches!(&c.result,Some(CommandOutput::Review {review}) if review.test_exit_code==0))
        .map(|c|c.id).collect()
}
