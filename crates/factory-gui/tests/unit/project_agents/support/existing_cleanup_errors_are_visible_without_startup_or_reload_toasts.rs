#[test]
fn existing_cleanup_errors_are_visible_without_startup_or_reload_toasts() {
    let mut app = crate::tests::fixture();
    let mut data = ProjectAgents::default();
    data.cleanup.insert(
        "merger".into(),
        factory_protocol::project_agents::CleanupStatus {
            pending: 1,
            error: Some("Session ses_old: OpenCode HTTP 503; Zugriff prüfen".into()),
        },
    );
    let before = app.notices.len();
    for restart in 0..2 {
        app.agents.data = None;
        for id in [31 + restart * 2, 32 + restart * 2] {
            app.agents.pending = Some(id);
            assert!(response(
                &mut app,
                id,
                &Ok(serde_json::to_value(&data).unwrap())
            ));
        }
        assert_eq!(app.notices.len(), before);
        assert_eq!(
            app.agents.data.as_ref().unwrap().cleanup["merger"].error,
            data.cleanup["merger"].error
        );
    }
}
