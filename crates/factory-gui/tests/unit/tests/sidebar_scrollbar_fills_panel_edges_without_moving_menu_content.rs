#[test]
fn sidebar_scrollbar_fills_panel_edges_without_moving_menu_content() {
    for scale in [1.0, 1.25, 1.5, 1.75] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        ctx.set_pixels_per_point(scale);
        for height in [360.0, 900.0] {
            let draw = |app: &mut App, time| {
                ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        ..frame_input(egui::vec2(1360.0, height), vec![])
                    },
                    |ctx| app.draw_shell(ctx),
                )
            };
            // Settle zoom, scrollbar animation, and cached widget sizes.
            let _ = draw(&mut app, 0.0);
            let _ = draw(&mut app, 1.0);
            let output = draw(&mut app, 2.0);
            let rect = |key| {
                ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(key)))
                    .unwrap()
            };
            let panel = rect("test-sidebar-panel");
            let viewport = rect("test-sidebar-viewport");
            assert!((panel.width() - 300.0).abs() < 1.0);
            assert!((viewport.left() - panel.left()).abs() < 1.0);
            let toggle = rect("test-sidebar-toggle");
            assert!(rect("test-global-header").contains_rect(toggle));
            assert!(viewport.top() >= toggle.bottom() - 1.0);
            assert!((viewport.bottom() - panel.bottom()).abs() < 1.0);
            let (selector, menu) = ctx
                .data(|d| {
                    d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))
                })
                .unwrap();
            assert!((selector.left() - panel.left() - 18.0).abs() < 1.0);
            assert!((selector.height() - 44.0).abs() < 1.0);
            let scroll = ctx.style().spacing.scroll;
            let reserved = if height < 900.0 {
                scroll.bar_width + scroll.bar_inner_margin + scroll.bar_outer_margin
            } else {
                0.0
            };
            let selector_width =
                panel.width() - 36.0 - reserved - 44.0 - ctx.style().spacing.item_spacing.x;
            assert!(
                (selector.width() - selector_width).abs() < 1.0,
                "Project selector width changed at {scale}×: {selector:?}"
            );
            assert!((menu.width() - 44.0).abs() < 1.0);
            assert!((menu.center().y - selector.center().y).abs() < 1.0);
            if height < 900.0 {
                assert!(
                    output.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Rect(bar)
                        if (bar.rect.right() - panel.right()).abs() < 1.0
                            && (bar.rect.top() - viewport.top()).abs() < 1.0
                            && (bar.rect.bottom() - panel.bottom()).abs() < 1.0
                            && (bar.rect.width() - scroll.bar_width).abs() < 1.0
                            && shape.clip_rect.contains_rect(bar.rect)
                    )),
                    "Scrollbar must touch the top, right and bottom edges at {scale}×"
                );
            }
        }
    }
}

#[test]
fn sidebar_settings_and_version_stay_bottom_left_or_scroll_after_the_menu() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let draw = |app: &mut App, height, events| {
        ctx.run(
            egui::RawInput {
                time: Some({
                    let next = time.get() + 1.0 / 60.0;
                    time.set(next);
                    next
                }),
                ..frame_input(egui::vec2(1360.0, height), events)
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let version = || rect(egui::Id::new("test-sidebar-version"));
    let settings = || rect(egui::Id::new(("test-icon-button", Page::Settings.title())));
    let viewport = || rect(egui::Id::new("test-sidebar-viewport"));
    let content_height = || {
        ctx.data(|d| d.get_temp::<f32>(egui::Id::new("test-sidebar-content-height")))
            .unwrap()
    };
    let last = || {
        rect(egui::Id::new((
            "test-factory-navigation",
            Page::Diagnostics,
        )))
    };
    for scale in [1.0, 1.25, 1.5, 1.75] {
        ctx.set_pixels_per_point(scale);
        // egui rescales the input rectangle in the frame that applies the zoom.
        let _ = draw(&mut app, 900.0, vec![]);
        for height in [899.6, 900.0, 900.4] {
            let _ = draw(&mut app, height, vec![]);
            assert!(
                content_height() <= viewport().height(),
                "Unexpected sidebar overflow at {scale}× and {height} pt: {} > {}",
                content_height(),
                viewport().height()
            );
        }
    }
    ctx.set_pixels_per_point(1.0);
    let _ = draw(&mut app, 900.0, vec![]);
    let output = draw(&mut app, 900.0, vec![]);
    assert!(version().top() > last().bottom());
    assert_eq!(settings().left(), last().left());
    assert!(settings().right() < version().left());
    assert!((settings().center().y - version().center().y).abs() < 1.0);
    assert!(
        (viewport().bottom() - settings().bottom() - 18.0).abs() < 1.0,
        "{:?} {:?}",
        viewport(),
        settings()
    );
    assert!(ctx
        .data(|d| d
            .get_temp::<egui::Rect>(egui::Id::new(("test-factory-navigation", Page::Settings))))
        .is_none());
    let text = frame_text(&output);
    assert!(!text.iter().any(|value| value == Page::Settings.title()));
    assert!(text.iter().any(|value| value == Page::Settings.icon()));
    assert!((900.0 - viewport().bottom()).abs() < 1.0);
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if version().contains(t.pos) && t.galley.job.text == concat!("YoloForge GUI ", env!("CARGO_PKG_VERSION")))));

    let _ = draw(&mut app, 360.0, vec![]);
    assert!(content_height() > viewport().height());
    assert!(version().bottom() > viewport().bottom());
    let relative_y = version().top() - last().bottom();
    let _ = draw(
        &mut app,
        360.0,
        vec![
            egui::Event::PointerMoved(viewport().center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -1000.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for _ in 0..30 {
        let _ = draw(&mut app, 360.0, vec![]);
    }
    assert!(viewport().contains_rect(version()));
    assert!(viewport().contains_rect(settings()));
    assert!((version().top() - last().bottom() - relative_y).abs() < 1.0);

    let pos = settings().center();
    let _ = draw(
        &mut app,
        360.0,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
    app.dialog = None;

    let _ = draw(&mut app, 900.0, vec![]);
    let _ = draw(&mut app, 900.0, vec![]);
    let pos = version().center();
    let _ = draw(
        &mut app,
        900.0,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert!(matches!(app.dialog, Some(Dialog::About)));
}

#[test]
fn project_menu_is_an_adjacent_icon_with_only_basic_actions() {
    let mut app = fixture();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(128, 128)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0].logo =
        Some(ProjectLogo::from_png(png.get_ref()).unwrap());
    let ctx = app.backend.context().clone();
    let size = egui::vec2(1360.0, 900.0);
    let draw = |app: &mut App, events| shell_frame(app, size, events);
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let (select, menu) = ctx
        .data_mut(|d| {
            d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))
        })
        .unwrap();
    assert!(menu.left() >= select.right(), "{select:?} {menu:?}");
    assert_eq!((menu.top(), menu.bottom()), (select.top(), select.bottom()));
    assert!(menu.width() < 50.0);
    let pos = menu.center();
    let _ = draw(
        &mut app,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let mut output = draw(&mut app, vec![]);
    for _ in 0..2 {
        output = draw(&mut app, vec![]);
    }
    let text = frame_text(&output);
    for expected in [
        "Neues Projekt …",
        crate::tr!("Projekteinstellungen …"),
        "Intent-Verarbeitung pausieren",
        "Verbrauch …",
        "Projekt löschen …",
    ] {
        assert!(text.iter().any(|v| v == expected), "{expected}: {text:?}");
    }
    for removed in [
        "Projekt verwalten …",
        "Verwaltung …",
        "Letzter Serverabgleich",
        "Einrichtung / Runner / Harness …",
        "Wissen anzeigen",
        "Projekt editieren",
        "Erweiterte Projekteinstellungen",
    ] {
        assert!(!text.iter().any(|v| v.contains(removed)), "{removed}");
    }
    let rows = ctx
        .data_mut(|d| d.get_temp::<[egui::Rect; 5]>(egui::Id::new("test-project-menu-rows")))
        .unwrap();
    assert!(rows.windows(2).all(|pair| pair[0].top() < pair[1].top()));
    for row in rows {
        assert!(
            (row.width() - 310.0).abs() < 1.0,
            "Menu row too wide: {row:?}"
        );
    }
    let _ = draw(&mut app, vec![egui::Event::PointerMoved(rows[0].center())]);
    let hovered = draw(&mut app, vec![]);
    fn has_hover(shape: &egui::epaint::Shape, rect: egui::Rect) -> bool {
        match shape {
            egui::epaint::Shape::Rect(s) => {
                s.rect == rect && s.fill.r() >= 50 && s.fill.g() >= 60 && s.fill.b() >= 75
            }
            egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| has_hover(s, rect)),
            _ => false,
        }
    }
    assert!(
        hovered.shapes.iter().any(|s| has_hover(&s.shape, rows[0])),
        "Menu hover must have a clearly contrasting full-width background"
    );
    let project = app.project().unwrap().id;
    let _ = draw(&mut app, click_events(rows[3].center()));
    assert!(matches!(&app.dialog, Some(Dialog::Read { title, path, .. })
        if title.starts_with("Verbrauch - ") && path == &format!("/v1/projects/{project}/usage")));
    assert!(app.settings.pending.is_empty());
}
