#[cfg(test)]
pub fn question_groups(
    s: &Snapshot,
    project: ProjectId,
    only_pending: bool,
) -> BTreeMap<String, Vec<Question>> {
    let mut groups = BTreeMap::new();
    for q in &s.questions {
        if only_pending && !needs_answer(q) {
            continue;
        }
        if s.commands
            .iter()
            .any(|c| c.id == q.command_id && !is_direct(c) && command_project(s, c) == Some(project))
        {
            groups
                .entry(q.session_id.clone())
                .or_insert_with(Vec::new)
                .push(q.clone());
        }
    }
    groups
}
