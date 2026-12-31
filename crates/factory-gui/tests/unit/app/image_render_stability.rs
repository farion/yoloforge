use super::*;

#[test]
fn transcript_image_bounds_match_pixels_before_and_after_texture_loading() {
    for dimensions in [[2000, 150], [20, 200], [8, 8]] {
        for width in [240.0_f32, 60.0] {
            let mut app = crate::tests::fixture();
            let ctx = app.backend.context().clone();
            let mut png = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgba8(dimensions[0], dimensions[1])
                .write_to(&mut png, image::ImageFormat::Png)
                .unwrap();
            let image = PromptImage::from_bytes("test.png".into(), png.get_ref()).unwrap();
            let key = "fitted-transcript".to_string();
            let natural = egui::vec2(dimensions[0] as f32, dimensions[1] as f32);
            let expected = natural * (width / natural.x).min(180.0 / natural.y).min(1.0);
            let draw = |app: &mut App| {
                let mut bounds = egui::Rect::NOTHING;
                let mut after = egui::Rect::NOTHING;
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let size =
                            app.transcript_image_size(&key, &image, egui::vec2(width, 180.0));
                        bounds = app.image_thumbnail(ui, key.clone(), &image, size).rect;
                        after = ui.label("after image").rect;
                    });
                });
                (bounds, after, output)
            };
            app.previews.insert(key.clone(), None);
            let loading = draw(&mut app);
            assert_eq!(loading.0.size(), expected);
            app.receive_preview(
                key.clone(),
                Ok(egui::ColorImage::filled(
                    [dimensions[0] as usize, dimensions[1] as usize],
                    BLUE,
                )),
            );
            let ready = draw(&mut app);
            assert_eq!((ready.0, ready.1), (loading.0, loading.1));
            let texture_id = app
                .previews
                .peek(&key)
                .unwrap()
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .id();
            let painted = ready
                .2
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect)
                        if rect
                            .brush
                            .as_ref()
                            .is_some_and(|brush| brush.fill_texture_id == texture_id) =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .expect("The ready image must be painted");
            let pixel = 1.0 / ready.2.pixels_per_point;
            assert!(
                (painted.min - ready.0.min).length() <= pixel
                    && (painted.max - ready.0.max).length() <= pixel,
                "Only physical-pixel rounding may separate the image from its reserved bounds"
            );
            app.previews
                .insert(key.clone(), Some(Err("decode failed".into())));
            let failed = draw(&mut app);
            assert_eq!((failed.0, failed.1), (loading.0, loading.1));
        }
    }
}

#[test]
fn image_surface_geometry_is_identical_while_loading_ready_or_failed() {
    for dimensions in [[20, 200], [200, 20], [8, 8]] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let image = PromptImage {
            name: "test.png".into(),
            mime: "image/png".into(),
            data: "AA==".into(),
        };
        let key = "stable-image".to_string();
        let size = egui::vec2(240.0, 180.0);
        let draw = |app: &mut App, events| {
            let mut bounds = egui::Rect::NOTHING;
            let mut after = egui::Rect::NOTHING;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        bounds = app.image_thumbnail(ui, key.clone(), &image, size).rect;
                        after = ui.label("after image").rect;
                    });
                },
            );
            (bounds, after)
        };
        app.previews.insert(key.clone(), None);
        let loading = draw(&mut app, vec![]);
        let progress = ctx
            .data_mut(|d| {
                let id = egui::Id::new(("test-image-loading", &key));
                let rect = d.get_temp::<egui::Rect>(id);
                d.remove::<egui::Rect>(id);
                rect
            })
            .expect("Loading progress must be drawn inside the image");
        assert!(loading.0.contains_rect(progress));
        assert_eq!(loading.0.size(), size);
        app.receive_preview(key.clone(), Ok(egui::ColorImage::filled(dimensions, BLUE)));
        assert_eq!(
            draw(&mut app, vec![]),
            loading,
            "Ready image must not reflow the document"
        );
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-image-loading", &key))))
            .is_none());
        app.previews
            .insert(key.clone(), Some(Err("decode failed".into())));
        assert_eq!(
            draw(&mut app, vec![]),
            loading,
            "Error must not reflow the document"
        );
        // The entire reserved thumbnail remains clickable, not only its pixels.
        draw(
            &mut app,
            crate::tests::click_events(loading.0.right_bottom() - egui::vec2(2.0, 2.0)),
        );
        assert!(app.image_preview.is_some());
    }
}

#[test]
fn image_cache_retains_recently_drawn_textures_at_capacity() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let image = PromptImage {
        name: "test.png".into(),
        mime: "image/png".into(),
        data: "AA==".into(),
    };
    let texture = ctx.load_texture(
        "lru-test",
        egui::ColorImage::filled([8, 8], BLUE),
        Default::default(),
    );
    for index in 0..128 {
        app.previews
            .insert(format!("{index:03}"), Some(Ok(texture.clone())));
    }
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            app.image_thumbnail(ui, "000".into(), &image, egui::vec2(240.0, 180.0));
        });
    });
    app.previews.insert("new".into(), None);
    assert_eq!(app.previews.len(), 128);
    assert!(
        app.previews.contains_key("000"),
        "Recently drawn image must survive eviction"
    );
    assert!(
        !app.previews.contains_key("001"),
        "Evict the least recently used entry"
    );
    app.receive_preview("001".into(), Ok(egui::ColorImage::filled([8, 8], BLUE)));
    assert_eq!(app.previews.len(), 128);
    assert!(
        !app.previews.contains_key("001"),
        "Late completion must not resurrect an evicted request"
    );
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
    app.receive_preview(
        "complete".into(),
        Ok(egui::ColorImage::filled([8, 8], BLUE)),
    );
    assert_eq!(
        format!("{:?}", app.lists["image-list"].list),
        before,
        "Changing image pixels must not invalidate measured virtual rows"
    );
}

#[test]
fn revisiting_cached_image_chats_does_not_reupload_or_accumulate_textures() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let image = PromptImage {
        name: "cached.png".into(),
        mime: "image/png".into(),
        data: "AA==".into(),
    };
    let mut ids = Vec::new();
    for index in 0..32 {
        let key = format!("cached-chat/{index}");
        let texture = ctx.load_texture(
            &key,
            egui::ColorImage::filled([8, 8], BLUE),
            Default::default(),
        );
        ids.push(texture.id());
        app.previews.insert(key, Some(Ok(texture)));
    }
    let mut expected = None;
    for visit in 0..60 {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if visit % 3 == 2 {
                    ui.label("An unrelated page");
                } else {
                    for index in (visit % 2 * 16)..(visit % 2 * 16 + 16) {
                        let key = format!("cached-chat/{index}");
                        let size =
                            app.transcript_image_size(&key, &image, egui::vec2(240.0, 180.0));
                        app.image_thumbnail(ui, key, &image, size);
                    }
                }
            });
        });
        if visit > 0 {
            assert!(
                !output
                    .textures_delta
                    .set
                    .iter()
                    .any(|(id, _)| ids.contains(id)),
                "revisiting unchanged images must reuse their GPU textures"
            );
        }
        if visit > 2 {
            let manager = ctx.tex_manager();
            let manager = manager.read();
            let current = (
                manager.num_allocated(),
                manager
                    .allocated()
                    .map(|(_, meta)| meta.bytes_used())
                    .sum::<usize>(),
            );
            assert_eq!(current, *expected.get_or_insert(current));
        }
        assert_eq!(app.previews.len(), 32);
        assert!(app.preview_dimensions.len() <= 32);
    }
}
