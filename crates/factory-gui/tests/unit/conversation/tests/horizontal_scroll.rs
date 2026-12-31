fn draw_transcript(
    ctx: &egui::Context,
    width: f32,
    delta: egui::Vec2,
    row_width: Option<f32>,
) -> (egui::Vec2, egui::Rect, egui::Rect, egui::Vec2) {
    let mut geometry = None;
    let _ = ctx.run(
        egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(egui::pos2(150.0, 150.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..crate::tests::frame_input(egui::vec2(width, 420.0), vec![])
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let scroll = transcript_scroll_area()
                    .id_salt("overflow-regression")
                    .animated(false)
                    .scroll_source(egui::scroll_area::ScrollSource {
                        drag: false,
                        ..Default::default()
                    })
                    .show_viewport(ui, |ui, viewport| {
                        let visible = viewport
                            .translate(ui.max_rect().min.to_vec2())
                            .intersect(ui.clip_rect());
                        let mut row = egui::Rect::NOTHING;
                        transcript_surface(ui, visible, None, |ui| {
                            let width = row_width.unwrap_or_else(|| ui.available_width());
                            row = ui.allocate_space(egui::vec2(width, 900.0)).1;
                        });
                        row
                    });
                geometry = Some((
                    scroll.state.offset,
                    scroll.inner,
                    scroll.inner_rect,
                    scroll.content_size,
                ));
            });
        },
    );
    geometry.unwrap()
}

#[test]
fn transcript_full_width_rows_fit_inside_padded_viewport() {
    let ctx = egui::Context::default();
    for width in [820.75, 480.0, 632.625, 1050.25] {
        let (offset, row, pane, content) = draw_transcript(&ctx, width, egui::Vec2::ZERO, None);
        assert!(content.y > pane.height());
        assert!(content.x <= pane.width(), "{content:?} exceeds {pane:?}");
        assert_eq!(offset.x, 0.0);
        assert_eq!(row.left(), pane.left() + SURFACE_INSET.leftf());
        let unused = pane.right() - row.right() - SURFACE_INSET.rightf();
        assert!((0.0..1.0).contains(&unused), "unused width: {unused}");
    }
}

#[test]
fn transcript_wrapped_blocks_do_not_create_horizontal_overflow() {
    let ctx = egui::Context::default();
    let mut cache = CommonMarkCache::default();
    let source = format!(
        "## Antwort\n\nEin längerer Absatz mit **Formatierung** und `Code` zum Umbrechen. {}\n\n```rust\nlet path = \"{}\";\n```",
        "Weitere Wörter für mehrere Zeilen. ".repeat(20),
        "/workspace/project".repeat(30),
    );
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        ctx.set_pixels_per_point(scale);
        for width in [360.0, 480.3, 632.625, 820.75] {
            for frame in 0..12 {
                let _ = ctx.run(
                    crate::tests::frame_input(egui::vec2(width, 420.0), vec![]),
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let scroll = transcript_scroll_area()
                                .id_salt("wrapped-overflow-regression")
                                .show_viewport(ui, |ui, viewport| {
                                    let visible = viewport
                                        .translate(ui.max_rect().min.to_vec2())
                                        .intersect(ui.clip_rect());
                                    transcript_surface(ui, visible, None, |ui| {
                                        factory_order_block(ui, |ui| {
                                            read_text(ui, &source, true);
                                        });
                                        transcript_text(ui, |ui| {
                                            render_markdown(ui, &mut cache, &source, false);
                                        });
                                    });
                                });
                            assert!(
                                scroll.content_size.x <= scroll.inner_rect.width(),
                                "scale={scale} width={width} frame={frame}: content={:?}, viewport={:?}",
                                scroll.content_size, scroll.inner_rect,
                            );
                            assert_eq!(scroll.state.offset.x, 0.0);
                        });
                    },
                );
            }
        }
    }
}

#[test]
fn transcript_horizontal_overflow_is_reachable_and_survives_resize() {
    let ctx = egui::Context::default();
    let draw = |width, delta| draw_transcript(&ctx, width, delta, Some(1800.0));
    for width in [820.0, 480.0] {
        for _ in 0..3 {
            draw(width, egui::Vec2::ZERO);
        }
        let (before, _, pane, content) = draw(width, egui::Vec2::ZERO);
        assert!(content.x > pane.width());
        draw(width, egui::vec2(-240.0, 0.0));
        for _ in 0..20 {
            draw(width, egui::Vec2::ZERO);
        }
        let (after, start, _, _) = draw(width, egui::Vec2::ZERO);
        assert!(
            after.x > before.x + 100.0,
            "Horizontal wheel must move the document"
        );
        assert!(start.left() < pane.left() - 100.0);
        assert_eq!(
            after.y, before.y,
            "Horizontal scrolling must not move vertically"
        );
        draw(width, egui::vec2(-10000.0, 0.0));
        for _ in 0..20 {
            draw(width, egui::Vec2::ZERO);
        }
        let (_, row, pane, _) = draw(width, egui::Vec2::ZERO);
        assert_eq!(row.right() + SURFACE_INSET.rightf(), pane.right());
        draw(width, egui::vec2(10000.0, 0.0));
        for _ in 0..20 {
            draw(width, egui::Vec2::ZERO);
        }
        let (left, start, pane, _) = draw(width, egui::Vec2::ZERO);
        assert_eq!(left.x, 0.0);
        assert_eq!(start.left(), pane.left() + SURFACE_INSET.leftf());
    }
    draw(480.0, egui::vec2(-240.0, -180.0));
    for _ in 0..20 {
        draw(480.0, egui::Vec2::ZERO);
    }
    let (offset, _, _, _) = draw(480.0, egui::Vec2::ZERO);
    assert!(
        offset.x > 100.0 && offset.y > 100.0,
        "Both axes must remain usable"
    );
    let exact_fit = 1800.0
        + SURFACE_INSET.sum().x
        + egui::Frame::central_panel(&ctx.style())
            .inner_margin
            .sum()
            .x;
    let (offset, _, pane, content) = draw(exact_fit - 1.0, egui::Vec2::ZERO);
    assert_eq!(content.x - pane.width(), 1.0);
    assert_eq!(offset.x, 1.0);
    draw(exact_fit, egui::Vec2::ZERO);
    let (offset, start, pane, content) = draw(exact_fit, egui::Vec2::ZERO);
    assert!(content.x <= pane.width());
    assert_eq!(
        offset.x, 0.0,
        "Widening the window clears an obsolete horizontal offset"
    );
    assert_eq!(start.left(), pane.left() + SURFACE_INSET.leftf());
}
