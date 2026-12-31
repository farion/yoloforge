#[cfg(test)]
pub(crate) fn set_test_data(app: &mut App, data: ProjectAgents) {
    app.agents = View {
        project: app.settings.project,
        server: app.server.clone(),
        data: Some(data),
        refresh: Some(Instant::now() + Duration::from_secs(60)),
        ..Default::default()
    };
}
