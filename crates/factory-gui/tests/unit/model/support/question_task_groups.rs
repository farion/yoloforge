#[cfg(test)]
pub fn question_task_groups(
    s: &Snapshot,
    project: ProjectId,
    archived: bool,
) -> Vec<QuestionTaskGroup<'_>> {
    let mut groups: Vec<QuestionTaskGroup<'_>> = Vec::new();
    for q in &s.questions {
        let Some(command) = s.commands.iter().find(|c| {
            c.id == q.command_id
                && command_project(s, c) == Some(project)
                && !c.agent_spec.as_ref().is_some_and(|spec| spec.discussion)
        }) else {
            continue;
        };
        if let Some(group) = groups
            .iter_mut()
            .find(|group| group.command.id == command.id)
        {
            group.questions.push(q.clone());
        } else {
            groups.push(QuestionTaskGroup {
                command,
                questions: vec![q.clone()],
            });
        }
    }
    groups.retain(|group| {
        group
            .questions
            .iter()
            .all(|q| q.state == QuestionState::Answered)
            == archived
    });
    groups.reverse();
    groups
}
