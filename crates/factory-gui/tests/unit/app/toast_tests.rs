use super::*;

#[test]
fn release_failure_toasts_are_project_scoped_and_not_replayed() {
    use factory_protocol::releases::FailureNotice;

    let (mut app, project) = crate::tests::project_fixture();
    let other = ProjectId::new();
    let mut snapshot = app.fixture_snapshot_mut().clone();
    let cursor = snapshot.event_cursor;
    snapshot.event_cursor += 2;
    snapshot.release_failures = vec![
        FailureNotice {
            sequence: cursor + 2,
            project: other,
        },
        FailureNotice {
            sequence: cursor + 1,
            project,
        },
    ];
    app.receive_snapshot(snapshot.clone());
    assert_eq!(app.notices.len(), 1);
    assert_eq!(
        app.notices[0].3.as_ref().map(|(_, name)| name),
        Some(&snapshot.projects[0].name)
    );
    app.receive_snapshot(snapshot.clone());
    assert_eq!(app.notices.len(), 1);

    app.settings.project = Some(other);
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_toasts(ctx));
    assert!(app.notices.is_empty());
    app.receive_snapshot(snapshot);
    assert!(app.notices.is_empty());
}

fn close_rect(ctx: &egui::Context, id: RequestId) -> egui::Rect {
    ctx.data(|d| d.get_temp(egui::Id::new(("test-toast-close", id))))
        .unwrap()
}

#[test]
fn fresh_gui_has_no_active_factory_or_default_endpoint() {
    let app = App::new(&egui::Context::default(), String::new(), None, None);
    assert!(app.server.is_empty());
    assert!(!app.connection_active());
}

#[test]
fn toast_vertical_padding_is_smaller_than_horizontal_padding() {
    fn frame(shape: &egui::Shape) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Rect(rect) if rect.stroke.color == BLUE => Some(rect.rect),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(frame),
            _ => None,
        }
    }
    let mut app = crate::tests::fixture();
    let message = "Global notice";
    app.notice(message);
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_toasts(ctx));
    let output = ctx.run(
        egui::RawInput {
            time: Some(1.0),
            ..Default::default()
        },
        |ctx| app.draw_toasts(ctx),
    );
    let outer = output
        .shapes
        .iter()
        .find_map(|shape| frame(&shape.shape))
        .unwrap();
    let text = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == message => {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            _ => None,
        })
        .unwrap();
    let close = close_rect(&ctx, app.notices[0].4);
    assert!(close.left() > text.right());
    let row = text.union(close);
    let (left, right) = (row.left() - outer.left(), outer.right() - row.right());
    let (top, bottom) = (row.top() - outer.top(), outer.bottom() - row.bottom());
    assert!((left - right).abs() <= 1.0 && (top - bottom).abs() <= 1.0);
    assert!(top.min(bottom) > 0.0 && top.max(bottom) < left.min(right));
}

#[test]
fn desktop_toasts_have_equal_width_and_aligned_close_buttons() {
    fn frames(shape: &egui::Shape, rects: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Rect(rect) if rect.stroke.color == BLUE => rects.push(rect.rect),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| frames(shape, rects)),
            _ => {}
        }
    }
    for width in [280.0, 1200.0] {
        let mut app = crate::tests::fixture();
        app.notice("OK");
        app.notice("A notification with a longer message that wraps onto several lines.");
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(1, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let logo = ProjectLogo {
            png_base64: base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                png.get_ref(),
            ),
        };
        app.push_toast(
            ToastKind::Info,
            Some((Some(logo), "Project".into())),
            "Project notice".into(),
        );
        let ctx = app.backend.context().clone();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 560.0));
        for time in [0.0, 1.0, 2.0] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| app.draw_toasts(ctx),
            );
            if time == 0.0 {
                continue;
            } // Area sizing pass is not painted.
            let mut rects = Vec::new();
            for shape in &output.shapes {
                frames(&shape.shape, &mut rects);
            }
            assert_eq!(rects.len(), 3);
            let expected_width = (width - 68.0).clamp(80.0, 400.0) + 30.0;
            let close = close_rect(&ctx, app.notices[0].4);
            for (rect, toast) in rects.iter().zip(app.notices.iter().rev()) {
                assert!(
                    (rect.width() - expected_width).abs() <= 1.0,
                    "{rect:?}, expected width {expected_width}"
                );
                let other = close_rect(&ctx, toast.4);
                assert!((other.left() - close.left()).abs() <= 1.0);
                assert!((other.right() - close.right()).abs() <= 1.0);
                if time > 0.0 {
                    assert!(screen.contains_rect(*rect));
                    assert!(screen.contains_rect(other));
                }
            }
        }
    }
}

#[test]
fn desktop_toast_close_dismisses_only_the_clicked_notice_even_over_a_modal() {
    for width in [280.0, 1200.0] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        for _ in 0..3 {
            app.notice("This notification has a longer message that wraps on narrow windows.");
        }
        let ids: Vec<_> = app.notices.iter().map(|toast| toast.4).collect();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 560.0));
        let mut modal_closed = false;
        let mut run = |time, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    if time > 0.0 {
                        let modal = egui::Modal::new(egui::Id::new("test-toast-modal"))
                            .show(ctx, |ui| ui.label("An open dialog"));
                        modal_closed |= modal.should_close();
                    }
                    app.draw_toasts(ctx);
                },
            )
        };
        let _ = run(0.0, vec![]);
        let _ = run(1.0, vec![]);
        let _ = run(2.0, vec![]);
        let close = close_rect(&ctx, ids[1]);
        assert!(screen.contains_rect(close));
        let pos = close.center();
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = run(3.0, vec![egui::Event::PointerMoved(pos), click(true)]);
        let _ = run(3.1, vec![click(false)]);
        assert_eq!(
            app.notices.iter().map(|toast| toast.4).collect::<Vec<_>>(),
            [ids[0], ids[2]]
        );
        assert!(
            !modal_closed,
            "Dismissing a toast must not close the dialog behind it"
        );
    }
}
