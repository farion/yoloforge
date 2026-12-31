#[test]
fn cleanup_errors_are_deduplicated_error_toasts() {
    let mut app = crate::tests::fixture();
    set_test_data(&mut app, ProjectAgents::default());
    let mut data = ProjectAgents::default();
    data.cleanup.insert(
        "merger".into(),
        factory_protocol::project_agents::CleanupStatus {
            pending: 1,
            error: Some("HTTP 503: OpenCode nicht erreichbar".into()),
        },
    );
    let before = app.notices.len();
    for id in [21, 22] {
        app.agents.pending = Some(id);
        assert!(response(
            &mut app,
            id,
            &Ok(serde_json::to_value(&data).unwrap())
        ));
    }
    assert_eq!(app.notices.len(), before + 1);
    assert!(matches!(
        app.notices.last().unwrap().2,
        crate::app::ToastKind::Error
    ));
    assert_eq!(
        app.notices.last().unwrap().0,
        "HTTP 503: OpenCode nicht erreichbar"
    );
}
