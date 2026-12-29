#[test]
fn glb_file_preview_markdown_click_opens_a_dialog_and_keeps_download_after_decode_failure() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut cache = CommonMarkCache::default();
    let mut target = None;
    let mut draw = |events| ctx.run(egui::RawInput {
        events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 700.))),
        ..Default::default()
    }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            render_markdown_links(ui, &mut cache, "[3D model](assets/model.GLB#scene)", false,
                &mut |path| target = Some(path.to_owned()));
        });
    });
    let output = draw(vec![]);
    let pos = output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "3D model" => Some(t.pos + t.galley.size() * 0.5),
        _ => None,
    }).unwrap();
    let clicked = draw(crate::tests::click_events(pos));
    assert!(!clicked.platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
    let target = target.unwrap();
    super::open_file_preview(&ctx, &mut app, CommandId::new(), target.clone());
    let dialog = ctx.data(|d| d.get_temp::<super::FilePreviewDialog>(egui::Id::new("opencode-file-preview"))).unwrap();
    assert_eq!(dialog.target, target);
    *dialog.result.lock().unwrap() = Some(Ok(factory_protocol::file_preview::Preview::File {
        name: "model.GLB".into(), bytes: 42,
    }));
    let handle = crate::glb_preview::Handle::default();
    handle.loaded(crate::glb_preview::decode(b"broken GLB".to_vec()));
    ctx.data_mut(|d| d.insert_temp(crate::glb_preview::id(), handle));
    for _ in 0..3 {
        let output = ctx.run(egui::RawInput::default(), |ctx| super::show_file_preview(ctx, &mut app));
        let mut text = vec![];
        for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        if text.is_empty() { continue; }
        assert!(text.iter().any(|s| s.contains(crate::tr!("Das 3D-Modell konnte nicht geladen werden."))), "{text:?}");
        assert!(text.iter().any(|s| s == crate::tr!("Speichern …")), "{text:?}");
    }
}

#[test]
fn glb_file_preview_unavailable_files_do_not_start_a_model_download() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    super::open_file_preview(&ctx, &mut app, CommandId::new(), "private.glb".into());
    let dialog = ctx.data(|d| d.get_temp::<super::FilePreviewDialog>(egui::Id::new("opencode-file-preview"))).unwrap();
    *dialog.result.lock().unwrap() = Some(Ok(factory_protocol::file_preview::Preview::FileUnavailable));
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| super::show_file_preview(ctx, &mut app));
    }
    assert!(ctx.data(|d| d.get_temp::<crate::glb_preview::Handle>(crate::glb_preview::id())).is_none());
}
