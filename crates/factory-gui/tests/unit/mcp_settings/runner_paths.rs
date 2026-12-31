use super::*;

#[test]
fn local_mcp_form_accepts_windows_and_unix_paths_on_every_desktop() {
    let mut app = crate::tests::fixture();
    app.online = true;
    app.mcp_settings.catalog.saved = Some(LocalMcpCatalog {
        revision: Revision(1),
        entries: vec![],
    });
    app.mcp_settings.modal = Some(CatalogDialog::Add);
    app.mcp_settings.new_local = Some(LocalMcp {
        id: "blender-windows".into(),
        name: "BlenderWindows".into(),
        command: vec![String::new(), "mcp-for-blender".into()],
        all_runners: false,
        runners: vec![RunnerId::new()],
        excluded_runners: vec![],
    });
    let ctx = app.backend.context().clone();
    for (path, enabled) in [
        (r"C:\Users\reinh\.local\bin\uvx.exe", true),
        ("/home/reinh/.local/bin/uvx", true),
        ("uvx", false),
        (r"C:uvx.exe", false),
    ] {
        app.mcp_settings.new_local.as_mut().unwrap().command[0] = path.into();
        let mut actual = false;
        // The modal's initial sizing frame is non-interactive.
        for _ in 0..2 {
            let _ = ctx.run(
                crate::tests::frame_input(egui::vec2(960.0, 900.0), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut state = std::mem::take(&mut app.mcp_settings);
                        state.show_modal(ui.ctx(), &mut app);
                        app.mcp_settings = state;
                        actual = ctx
                            .data_mut(|data| {
                                data.get_temp(egui::Id::new("test-settings-save-enabled"))
                            })
                            .unwrap();
                    });
                },
            );
        }
        assert_eq!(actual, enabled, "{path}");
    }
}
