#[cfg(test)]
pub(crate) fn project_navigation_badges(
    s: &Snapshot,
    project: ProjectId,
    page: Page,
) -> (Vec<(usize, egui::Color32)>, String) {
    project_navigation_badges_with_archive(
        s,
        project,
        page,
        &Default::default(),
        &Default::default(),
    )
}
