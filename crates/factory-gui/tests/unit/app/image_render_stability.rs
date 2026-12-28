use super::*;

#[test]
fn image_surface_geometry_is_identical_while_loading_ready_or_failed() {
    for dimensions in [[20, 200], [200, 20], [8, 8]] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let image = PromptImage { name: "test.png".into(), mime: "image/png".into(), data: "AA==".into() };
        let key = "stable-image".to_string();
        let size = egui::vec2(240.0, 180.0);
        let draw = |app: &mut App, events| {
            let mut bounds = egui::Rect::NOTHING;
            let mut after = egui::Rect::NOTHING;
            let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    bounds = app.image_thumbnail(ui, key.clone(), &image, size).rect;
                    after = ui.label("after image").rect;
                });
            });
            (bounds, after)
        };
        app.previews.insert(key.clone(), None);
        let loading = draw(&mut app, vec![]);
        assert_eq!(loading.0.size(), size);
        app.receive_preview(key.clone(), Ok(egui::ColorImage::filled(dimensions, BLUE)));
        assert_eq!(draw(&mut app, vec![]), loading, "Ready image must not reflow the document");
        app.previews.insert(key.clone(), Some(Err("decode failed".into())));
        assert_eq!(draw(&mut app, vec![]), loading, "Error must not reflow the document");
        // The entire reserved thumbnail remains clickable, not only its pixels.
        draw(&mut app, crate::tests::click_events(loading.0.right_bottom() - egui::vec2(2.0, 2.0)));
        assert!(app.image_preview.is_some());
    }
}

#[test]
fn image_cache_retains_recently_drawn_textures_at_capacity() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let image = PromptImage { name: "test.png".into(), mime: "image/png".into(), data: "AA==".into() };
    let texture = ctx.load_texture("lru-test", egui::ColorImage::filled([8, 8], BLUE), Default::default());
    for index in 0..128 {
        app.previews.insert(format!("{index:03}"), Some(Ok(texture.clone())));
    }
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            app.image_thumbnail(ui, "000".into(), &image, egui::vec2(240.0, 180.0));
        });
    });
    app.previews.insert("new".into(), None);
    assert_eq!(app.previews.len(), 128);
    assert!(app.previews.contains_key("000"), "Recently drawn image must survive eviction");
    assert!(!app.previews.contains_key("001"), "Evict the least recently used entry");
    app.receive_preview("001".into(), Ok(egui::ColorImage::filled([8, 8], BLUE)));
    assert_eq!(app.previews.len(), 128);
    assert!(!app.previews.contains_key("001"), "Late completion must not resurrect an evicted request");
    assert!(app.previews.contains_key("000"));
}

#[test]
fn image_completion_preserves_virtual_list_measurements() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut cache = app.take_list("image-list", 7);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            cache.list.ui_custom_layout(ui, 100, |ui, index| {
                ui.label(format!("Row {index}"));
                1
            });
        });
    });
    app.put_list("image-list".into(), cache);
    let before = format!("{:?}", app.lists["image-list"].list);
    app.previews.insert("complete".into(), None);
    app.receive_preview("complete".into(), Ok(egui::ColorImage::filled([8, 8], BLUE)));
    assert_eq!(format!("{:?}", app.lists["image-list"].list), before,
        "Changing image pixels must not invalidate measured virtual rows");
}
