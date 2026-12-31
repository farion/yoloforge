use super::*;

fn chat(app: &App) -> Direct {
    let s = app.snapshot.as_ref().unwrap();
    serde_json::from_value(json!({
        "id":CommandId::new(), "project_id":s.projects[0].id, "state":"open",
        "created_unix_ms":1, "stream_id":null, "selection":null,
        "root_command_id":s.commands[0].id, "current_command_id":s.commands[0].id,
        "preparation_failed":false
    }))
    .unwrap()
}

fn draw(app: &mut App, direct: &Direct, events: Vec<egui::Event>) -> egui::FullOutput {
    let ctx = app.backend.context().clone();
    ctx.run(
        crate::tests::frame_input(egui::vec2(800.0, 400.0), events),
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                action_link(
                    ui,
                    app,
                    direct,
                    "answer",
                    Action::Release,
                    "Release context",
                );
            });
        },
    )
}

#[test]
fn release_later_persists_only_the_decision_then_offers_optional_archive() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.server_capabilities
        .extend([DEFER_RELEASE_CAPABILITY.into(), ARCHIVE_CAPABILITY.into()]);
    let mut direct = chat(&app);
    let ctx = app.backend.context().clone();
    let output = draw(&mut app, &direct, vec![]);
    let text = crate::tests::frame_text(&output);
    let text = text.join("\n");
    assert!(text.contains(crate::tr!("Release vorbereiten")));
    assert!(text.contains(crate::tr!("Ich release später")));
    let rect = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-defer-release")))
        .unwrap();
    let _ = draw(&mut app, &direct, crate::tests::click_events(rect.center()));
    assert!(app.dialog.is_none());
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(
        app.settings.pending[0].path,
        format!("/v1/directs/{}/defer-release", direct.id)
    );
    assert_eq!(
        app.settings.pending[0].body["command_id"],
        json!(direct.current_command_id)
    );
    // Only the confirmed server state changes the offered actions.
    direct.deferred_release_command_id = direct.current_command_id;
    let count = app.settings.pending.len();
    let output = draw(&mut app, &direct, vec![]);
    let text = crate::tests::frame_text(&output);
    let text = text.join("\n");
    assert!(text.contains(crate::tr!("Chat archivieren")));
    assert!(!text.contains(crate::tr!("Release vorbereiten")));
    assert!(!text.contains(crate::tr!("Ich release später")));
    assert_eq!(app.settings.pending.len(), count);
    let rect = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-deferred-release-archive")))
        .unwrap();
    let _ = draw(&mut app, &direct, crate::tests::click_events(rect.center()));
    assert!(matches!(app.dialog,Some(Dialog::Form(ref form))
        if form.path == format!("/v1/directs/{}/archive",direct.id) && form.request.is_none()));
    assert_eq!(app.settings.pending.len(), count);
    direct.current_command_id = Some(CommandId::new());
    assert!(!direct.release_deferred());
}

#[test]
fn release_later_offline_or_without_server_support_never_submits() {
    for online in [false, true] {
        let mut app = crate::tests::fixture();
        app.online = online;
        let direct = chat(&app);
        let ctx = app.backend.context().clone();
        let _ = draw(&mut app, &direct, vec![]);
        let rect = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-defer-release")))
            .unwrap();
        let _ = draw(&mut app, &direct, crate::tests::click_events(rect.center()));
        assert!(app.settings.pending.is_empty());
        assert!(app.dialog.is_none());
    }
}
