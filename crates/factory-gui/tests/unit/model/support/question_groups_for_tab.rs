#[cfg(test)]
pub fn question_groups_for_tab(
    s: &Snapshot,
    project: ProjectId,
    archived: bool,
) -> BTreeMap<String, Vec<Question>> {
    question_groups(s, project, false)
        .into_iter()
        .filter_map(|(session, mut questions)| {
            questions.retain(|q| (q.state == QuestionState::Answered) == archived);
            (!questions.is_empty()).then_some((session, questions))
        })
        .collect()
}
