#[test]
fn sidebar_scrollbar_fills_panel_edges_without_moving_menu_content() {
    for scale in [1.0, 1.25, 1.5, 1.75] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        ctx.set_pixels_per_point(scale);
        for height in [360.0, 900.0] {
            let draw = |app: &mut App, time| ctx.run(egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO, egui::vec2(1360.0, height),
                )),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            // Settle zoom, scrollbar animation, and cached widget sizes.
            let _ = draw(&mut app, 0.0);
            let _ = draw(&mut app, 1.0);
            let output = draw(&mut app, 2.0);
            let rect = |key| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(key))).unwrap();
            let panel = rect("test-sidebar-panel");
            let viewport = rect("test-sidebar-viewport");
            assert!((panel.width() - 300.0).abs() < 1.0);
            assert!((viewport.left() - panel.left()).abs() < 1.0);
            let toggle = rect("test-sidebar-toggle");
            assert!(rect("test-global-header").contains_rect(toggle));
            assert!(viewport.top() >= toggle.bottom() - 1.0);
            assert!((viewport.bottom() - panel.bottom()).abs() < 1.0);
            let (selector, menu) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(
                egui::Id::new("test-project-controls"))).unwrap();
            assert!((selector.left() - panel.left() - 18.0).abs() < 1.0);
            assert!((selector.height() - 44.0).abs() < 1.0);
            let scroll = ctx.style().spacing.scroll;
            let reserved = if height < 900.0 {
                scroll.bar_width + scroll.bar_inner_margin + scroll.bar_outer_margin
            } else { 0.0 };
            let selector_width = panel.width() - 36.0 - reserved
                - 44.0 - ctx.style().spacing.item_spacing.x;
            assert!((selector.width() - selector_width).abs() < 1.0,
                "Project selector width changed at {scale}×: {selector:?}");
            assert!((menu.width() - 44.0).abs() < 1.0);
            assert!((menu.center().y - selector.center().y).abs() < 1.0);
            if height < 900.0 {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(bar)
                    if (bar.rect.right() - panel.right()).abs() < 1.0
                        && (bar.rect.top() - viewport.top()).abs() < 1.0
                        && (bar.rect.bottom() - panel.bottom()).abs() < 1.0
                        && (bar.rect.width() - scroll.bar_width).abs() < 1.0
                        && shape.clip_rect.contains_rect(bar.rect)
                )), "Scrollbar must touch the top, right and bottom edges at {scale}×");
            }
        }
    }
}

#[test]
fn sidebar_settings_and_version_stay_bottom_left_or_scroll_after_the_menu() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let draw = |app: &mut App, height, events| ctx.run(egui::RawInput {
        time: Some({ let next = time.get() + 1.0 / 60.0; time.set(next); next }),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, height))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let version = || rect(egui::Id::new("test-sidebar-version"));
    let settings = || rect(egui::Id::new(("test-icon-button", Page::Settings.title())));
    let viewport = || rect(egui::Id::new("test-sidebar-viewport"));
    let content_height = || ctx.data(|d| d.get_temp::<f32>(egui::Id::new("test-sidebar-content-height"))).unwrap();
    let last = || rect(egui::Id::new(("test-factory-navigation", Page::Diagnostics)));
    for scale in [1.0, 1.25, 1.5, 1.75] {
        ctx.set_pixels_per_point(scale);
        // egui rescales the input rectangle in the frame that applies the zoom.
        let _ = draw(&mut app, 900.0, vec![]);
        for height in [899.6, 900.0, 900.4] {
            let _ = draw(&mut app, height, vec![]);
            assert!(content_height() <= viewport().height(),
                "Unexpected sidebar overflow at {scale}× and {height} pt: {} > {}",
                content_height(), viewport().height());
        }
    }
    ctx.set_pixels_per_point(1.0);
    let _ = draw(&mut app, 900.0, vec![]);
    let output = draw(&mut app, 900.0, vec![]);
    assert!(version().top() > last().bottom());
    assert_eq!(settings().left(), last().left());
    assert!(settings().right() < version().left());
    assert!((settings().center().y - version().center().y).abs() < 1.0);
    assert!((viewport().bottom() - settings().bottom() - 18.0).abs() < 1.0, "{:?} {:?}", viewport(), settings());
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(
        egui::Id::new(("test-factory-navigation", Page::Settings)))).is_none());
    let mut text = Vec::new();
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(!text.iter().any(|value| value == Page::Settings.title()));
    assert!(text.iter().any(|value| value == Page::Settings.icon()));
    assert!((900.0 - viewport().bottom()).abs() < 1.0);
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if version().contains(t.pos) && t.galley.job.text == concat!("YoloForge GUI ", env!("CARGO_PKG_VERSION")))));

    let _ = draw(&mut app, 360.0, vec![]);
    assert!(content_height() > viewport().height());
    assert!(version().bottom() > viewport().bottom());
    let relative_y = version().top() - last().bottom();
    let _ = draw(&mut app, 360.0, vec![
        egui::Event::PointerMoved(viewport().center()),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -1000.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    for _ in 0..30 { let _ = draw(&mut app, 360.0, vec![]); }
    assert!(viewport().contains_rect(version()));
    assert!(viewport().contains_rect(settings()));
    assert!((version().top() - last().bottom() - relative_y).abs() < 1.0);

    let pos = settings().center();
    let _ = draw(&mut app, 360.0, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
    app.dialog = None;

    let _ = draw(&mut app, 900.0, vec![]);
    let _ = draw(&mut app, 900.0, vec![]);
    let pos = version().center();
    let _ = draw(&mut app, 900.0, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    assert!(matches!(app.dialog, Some(Dialog::About)));
}

#[test]
fn project_menu_is_an_adjacent_icon_with_only_basic_actions() {
    let mut app = fixture();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(128, 128).write_to(&mut png, image::ImageFormat::Png).unwrap();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0].logo =
        Some(ProjectLogo::from_png(png.get_ref()).unwrap());
    let ctx = app.backend.context().clone();
    let size = egui::vec2(1360.0, 900.0);
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let (select, menu) = ctx
        .data_mut(|d| {
            d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))
        })
        .unwrap();
    assert!(
        menu.left() >= select.right(),
        "{select:?} {menu:?}"
    );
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
    let mut text = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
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

#[test]
fn intent_delete_dialog_fits_its_content_and_only_scrolls_on_overflow() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let ticket = app.snapshot.as_ref().unwrap().tickets[0].id;
    let active_help = crate::tr!("Intent „{}“ löschen? Die Factory fordert bei einem laufenden Intent einen Stopp an. Geteilte Arbeit, OpenCode-Verlauf und Dateien bleiben erhalten.", "Fehlgeschlagene Orchestrator-Läufe archivieren");
    let inactive_help = crate::tr!("Intent „{}“ löschen? Der OpenCode-Verlauf und Dateien bleiben erhalten.", "fehlgeschlagene Orchestrator-Läufe nach einiger Zeit ins Archiv verschie…");
    let long_help = inactive_help.repeat(10);
    let render = |app: &mut App, suffix: &str, help: &str, size: egui::Vec2, scrolls: bool| {
        let mut dialog = Dialog::form(crate::tr!("Intent löschen"), help, "DELETE",
            format!("/v1/tasks/{ticket}{suffix}"), json!(DeleteTask { request_id: RequestId::new() }));
        let Dialog::Form(form) = &dialog else { unreachable!() };
        let modal_id = egui::Id::new(("factory-form", form.id));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut modal = egui::Rect::NOTHING;
        for pass in 0..4 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            }, |ctx| { assert!(!dialog.show(ctx, app)); });
            modal = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
            let (body, did_scroll): (egui::Rect, bool) = ctx.data(|d|
                d.get_temp(modal_id.with("test-confirmation-body"))).unwrap();
            let button: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-task-delete-confirm"))).unwrap();
            let close: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-dialog-close-rect"))).unwrap();
            assert_eq!(did_scroll, scrolls, "{modal:?} {body:?}");
            assert!(modal.width() <= 490.0 && modal.contains_rect(button), "{modal:?} {button:?}");
            assert!(modal.contains_rect(close) && close.bottom() < body.top(), "{modal:?} {close:?} {body:?}");
            assert!((12.0..=44.0).contains(&(button.top() - body.bottom())), "{body:?} {button:?}");
            assert!((20.0..=36.0).contains(&(modal.bottom() - button.bottom())), "{modal:?} {button:?}");
            if !scrolls {
                assert!(modal.height() < if size.x > 500.0 { 265.0 } else { 300.0 }, "{suffix} pass {pass}: {modal:?} {body:?} {button:?}");
            }
        }
        assert!(screen.shrink(crate::design::DIALOG_OUTER_GAP - 2.0).contains_rect(modal), "{screen:?} {modal:?}");
        modal.height()
    };
    let desktop = egui::vec2(889.0, 1047.0);
    let small = egui::vec2(420.0, 360.0);
    for (suffix, help) in [("/intent", &active_help), ("/inactive", &inactive_help), ("", &inactive_help)] {
        let height = render(&mut app, suffix, help, desktop, false);
        let taller = render(&mut app, suffix, help, desktop + egui::vec2(0.0, 350.0), false);
        assert!((taller - height).abs() <= 1.0, "{height} vs {taller}");
        render(&mut app, suffix, help, small, false);
    }
    render(&mut app, "/inactive", &long_help, small, true);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn offline_intent_restart_is_only_in_the_session_header_menu() {
    use factory_protocol::desktop_reads::{IntentContext, IntentRow, CAPABILITY};
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    snapshot.runners[0].connection = ConnectionState::Unreachable;
    let ticket = snapshot.tickets[0].id;
    let mut row = IntentRow::from_ticket(&snapshot.tickets[0]);
    let revision = row.revision;
    let context = IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        intent: row.clone(), runner_offline: true,
        commands: snapshot.commands.clone(), streams: snapshot.streams.clone(), questions: snapshot.questions.clone(),
        review_outcomes: Default::default(), integration: None, problem: None, next_before: None,
    };
    app.view_intent(ticket);
    let receive_context = |app: &mut App, context| {
        app.backend.emit_for_test(crate::backend::Event::IntentContext(ticket, Ok(context)));
        app.receive();
    };
    receive_context(&mut app, context.clone());
    assert_eq!(app.offline_restart_revisions.get(&ticket), Some(&revision));
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let label = crate::tr!("Auf anderem Runner neu starten …");
    let button = egui::Id::new("test-session-offline-restart");
    for _ in 0..3 {
        let text = draw(&mut app, vec![]);
        assert!(!text.iter().any(|line| line.contains(crate::tr!("Auf anderem Runner neu starten"))));
    }
    let more: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-session-more"))).unwrap();
    row.revision = Revision(revision.0 + 1);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].revision = row.revision;
    draw(&mut app, click_events(more.center()));
    assert!(!draw(&mut app, vec![]).iter().any(|line| line == label));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(button)).is_none());

    let revision = row.revision;
    receive_context(&mut app, IntentContext { intent: row, ..context });
    draw(&mut app, vec![]);
    assert!(draw(&mut app, vec![]).iter().any(|line| line == label));
    let restart: egui::Rect = ctx.data(|d| d.get_temp(button)).unwrap();
    draw(&mut app, click_events(restart.center()));
    assert!(matches!(app.dialog, Some(Dialog::RestartOfflineIntent { ticket: id, revision: rev, .. })
        if id == ticket && rev == revision));
    assert!(app.settings.pending.is_empty(), "Opening the dialog must not request a restart");
}

#[test]
fn older_runs_are_loaded_only_from_the_session_header_menu() {
    for intent_session in [false, true] {
        let mut app = fixture();
        let snapshot = app.snapshot.as_ref().unwrap();
        let (project, root, ticket) = (snapshot.projects[0].id, snapshot.commands[0].id, snapshot.tickets[0].id);
        let mut tab = App::new_session_tab(project, root, "Integrator".into(), None);
        tab.intent = intent_session.then_some(ticket);
        tab.merger = !intent_session;
        app.tabs.push(tab);
        app.active_tab = 1;

        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))),
                events, ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let mut text = Vec::new();
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text.iter().any(|line| line == crate::tr!("Ältere Läufe laden"))
        };
        let item = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-session-older-runs")));
        for _ in 0..3 { assert!(!draw(&mut app, vec![])); }
        let more: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-session-more"))).unwrap();
        draw(&mut app, click_events(more.center()));
        assert!(!draw(&mut app, vec![]));
        assert!(item().is_none());
        draw(&mut app, click_events(more.center()));

        app.session_context_next.insert(root, 10);
        if intent_session { app.intent_context_next.insert(ticket, 20); }
        assert!(!draw(&mut app, vec![]), "The action must not appear above the transcript");
        draw(&mut app, click_events(more.center()));
        draw(&mut app, vec![]);
        assert!(draw(&mut app, vec![]));
        let (rect, enabled) = item().unwrap();
        assert!(enabled);
        draw(&mut app, click_events(rect.center()));
        assert_eq!(app.intent_context_pending.contains(&ticket), intent_session);
        assert_eq!(app.session_context_loading.contains(&root), !intent_session);
        assert!(!draw(&mut app, vec![]), "Selecting the action must close the menu");

        draw(&mut app, click_events(more.center()));
        assert!(draw(&mut app, vec![]));
        assert!(!item().unwrap().1, "A second request must be disabled while loading");
    }
}

#[test]
fn offline_intent_restart_is_compact_and_requires_confirmation() {
    for size in [egui::vec2(420.0, 360.0), egui::vec2(1200.0, 900.0)] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        let ticket = TicketId::new();
        let revision = app.snapshot.as_ref().unwrap().tickets[0].revision;
        let id = egui::Id::new(("factory-offline-intent-restart", ticket));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut dialog = Dialog::RestartOfflineIntent { ticket, revision, summary:
            "Der Runner ist offline. Die bisherige OpenCode-Session bleibt auf dem Original-Runner.".into() };
        let mut draw = |app: &mut App, events| {
            let mut closed = false;
            let _ = ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
                |ctx| closed = dialog.show(ctx, app));
            closed
        };
        for _ in 0..3 {
            assert!(!draw(&mut app, vec![]));
            let modal = ctx.memory(|m| m.area_rect(id)).unwrap();
            let (body, confirm): (egui::Rect, egui::Rect) = ctx.data(|d| (
                d.get_temp(id.with("test-restart-body")).unwrap(),
                d.get_temp(id.with("test-restart-confirm")).unwrap()));
            assert!(modal.width() <= 490.0 && modal.height() <= 260.0, "{modal:?}, {body:?}, {confirm:?}");
            assert!(modal.contains_rect(confirm) && (12.0..=44.0).contains(&(confirm.top() - body.bottom())),
                "{modal:?}, {body:?}, {confirm:?}");
            assert!((20.0..=36.0).contains(&(modal.bottom() - confirm.bottom())), "{modal:?}, {confirm:?}");
        }
        assert!(app.settings.pending.is_empty());
        let confirm: egui::Rect = ctx.data(|d| d.get_temp(id.with("test-restart-confirm")).unwrap());
        assert!(draw(&mut app, click_events(confirm.center())));
        assert_eq!(app.settings.pending[0].path, format!("/v1/tasks/{ticket}/restart-offline"));
        assert_eq!(app.settings.pending[0].body["expected_revision"], json!(revision));
    }
}

#[test]
fn confirmed_project_is_available_in_the_dropdown_without_a_snapshot_refresh() {
    let mut app = fixture();
    let selected = app.settings.project;
    let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
    project.id = ProjectId::new();
    project.name = "Neu angelegtes Projekt".into();
    let request = app.write("Neues Projekt", "POST", "/v1/projects".into(), json!({
        "request_id": RequestId::new(), "name": project.name,
        "repository": "factory:managed", "base_branch": "main",
    }));
    assert!(!app.available_projects().iter().any(|p| p.id == project.id));
    for _ in 0..2 {
        app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(project))));
        app.receive();
        assert_eq!(app.available_projects().iter().filter(|p| p.id == project.id).count(), 1);
        assert_eq!(app.settings.project, selected);
    }
}

#[test]
fn project_delete_dialog_keeps_its_action_close_to_the_content() {
    let mut app = fixture();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.clear();
    let project = app.project().unwrap().clone();
    let mut dialog = Dialog::form(
        "Projekt löschen",
        "Zum Bestätigen den vollständigen Projektnamen eingeben.",
        "DELETE",
        format!("/v1/projects/{}", project.id),
        json!(DeleteProject {
            request_id: RequestId::new(),
            expected_revision: project.revision,
            confirm_name: String::new(),
        }),
    );
    let Dialog::Form(form) = &dialog else { unreachable!() };
    let modal_id = egui::Id::new(("factory-form", form.id));
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, size: egui::Vec2| {
        for _ in 0..4 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| { assert!(!dialog.show(ctx, app)); });
        }
        let (body, content): (egui::Rect, egui::Vec2) = ctx.data_mut(|data|
            data.get_temp(modal_id.with("test-body-scroll"))).unwrap();
        let (button, enabled): (egui::Rect, bool) = ctx.data_mut(|data|
            data.get_temp(egui::Id::new("test-project-delete-button"))).unwrap();
        let modal = ctx.memory(|memory| memory.area_rect(modal_id)).unwrap();
        // egui reports the pre-shrink scroll rectangle, so use the visible content height.
        let body_end = body.top() + content.y.min(body.height());
        assert!((12.0..=40.0).contains(&(button.top() - body_end)), "{body:?} {content:?} {button:?}");
        assert!((0.0..=36.0).contains(&(modal.bottom() - button.bottom())), "{modal:?} {button:?}");
        assert!(modal.top() >= 0.0 && modal.bottom() <= size.y);
        (body, content, modal, enabled)
    };

    let (body, content, modal, enabled) = render(&mut dialog, &mut app, egui::vec2(1100.0, 900.0));
    assert!(!enabled);
    assert!(modal.height() < 300.0);
    assert!(content.y <= body.height() + 1.0);

    let Dialog::Form(form) = &mut dialog else { unreachable!() };
    form.body["confirm_name"] = json!(project.name);
    form.help = "Zum Bestätigen den vollständigen Projektnamen eingeben.\n".repeat(20);
    let (body, content, _, enabled) = render(&mut dialog, &mut app, egui::vec2(450.0, 320.0));
    assert!(enabled);
    assert!(content.y > body.height());
}

#[test]
fn orchestrator_settings_live_in_project_settings_not_above_the_list() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    app.set_page(Page::Orchestrator);
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut output = None;
        for _ in 0..4 {
            output = Some(ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            ));
        }
        let mut text = vec![];
        for shape in &output.unwrap().shapes {
            shape_text(&shape.shape, &mut text);
        }
        for removed in [
            "Verteilung konfigurieren", "Sessionlimit ändern", "Supervisor-Konfiguration",
            "Supervisorhistorie", "erreichbare Orchestrator-Instanzen",
            "Aktuell kein Modellauftrag in Bearbeitung",
        ] {
            assert!(!text.iter().any(|t| t.contains(removed)), "{removed}");
        }
        assert!(text.iter().any(|t| t == "Aktiv (0)"));
        assert!(text.iter().any(|t| t == "Verlauf (0)"));

        let mut dialog = Dialog::project_settings(project);
        for (section, method, suffix) in [
            (ProjectSection::Limits, "POST", "session-limit"),
            (ProjectSection::Supervisor, "GET", "supervisor"),
        ] {
            assert!(ProjectSection::ALL.contains(&section));
            if let Dialog::ProjectSettings(settings) = &mut dialog {
                settings.selected = section;
            }
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| { dialog.show(ctx, &mut app); },
            );
            if let Dialog::ProjectSettings(settings) = &dialog {
                let pane = settings.panes[&section].last().unwrap();
                let expected = format!("/v1/projects/{project}/{suffix}");
                match pane {
                    Dialog::Form(form) => {
                        assert_eq!(form.path, expected);
                        assert_eq!(form.method, method);
                        assert_eq!(form.body["expected_revision"], 1);
                    }
                    Dialog::Read { path, .. } => {
                        assert_eq!(method, "GET");
                        assert_eq!(path, &expected);
                    }
                    _ => panic!("Unexpected settings pane"),
                }
            } else {
                panic!("Project settings must stay open");
            }
        }
    }
    assert!(app.settings.pending.is_empty(), "Navigation must not submit settings");
}

#[test]
fn queued_intent_list_keeps_routing_metadata_out_of_the_row() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    snapshot.streams.clear();
    snapshot.questions.clear();
    let ticket = &mut snapshot.tickets[0];
    ticket.execution_command = None;
    ticket.status = TicketState::Ready;
    ticket.routing_note = "Wartet auf verfügbaren Runner mit den freigegebenen MCPs".into();
    app.set_page(Page::Tasks);
    app.task_filter = 0;
    let ctx = app.backend.context().clone();
    for _ in 0..4 {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(!text.iter().any(|line| line.contains("freigegebenen MCPs")));
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn queued_intent_explains_an_unavailable_assigned_runner_even_with_another_online() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let mut ticket = s.tickets[0].clone();
    ticket.status = TicketState::WaitingRunner;
    ticket.execution_command = None;
    s.commands.clear();
    ticket.routing_note = "Wartet auf verfügbaren Runner mit den freigegebenen MCPs".into();
    assert_eq!(task_routing_level(&ticket.routing_note), TaskHistoryLevel::Warning);
    s.scheduler_policies = vec![SchedulerPolicy {
        project_id: ticket.project_id, revision: Revision(1), enabled: true,
        runner_ids: vec![RunnerId::new()], max_parallel: 6,
    }];
    assert_eq!(task_status(&s, &ticket), TicketState::WaitingRunner.label_de());
    assert_eq!(crate::views::status_color(task_status(&s, &ticket)), crate::app::AMBER);
    s.tickets[0] = ticket.clone();
    assert!(crate::views::project_navigation_badges(&s, ticket.project_id, Page::Tasks).0.is_empty());
    assert_eq!(task_runner_blocker(&s, &ticket),
        Some(crate::tr!("Kein zugeordneter Runner ist online. Prüfe die Runner-Zuordnung im Projekt.")));
    s.scheduler_policies[0].runner_ids = vec![s.runners[0].id];
    assert_eq!(task_runner_blocker(&s, &ticket),
        Some(crate::tr!("Kein zugeordneter Runner ist für die ausgewählten MCPs bereit.")));
}

#[test]
fn project_limits_only_expose_one_value_and_save_with_the_revision_internally() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    app.online = true;
    let project = app.project().unwrap().id;
    let mut dialog = Dialog::project_settings(project);
    let Dialog::ProjectSettings(settings) = &mut dialog else { unreachable!() };
    settings.selected = ProjectSection::Limits;
    let ctx = app.backend.context().clone();
    let mut draw = |events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(950.0, 650.0))),
        events, ..Default::default()
    }, |ctx| { dialog.show(ctx, &mut app); });
    let click = |id| {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(id)).unwrap();
        click_events(rect.center())
    };
    let _ = draw(vec![]);
    let _ = draw(vec![]);
    let output = draw(vec![]);
    let mut text = Vec::new();
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert_eq!(text.iter().filter(|t| *t == crate::tr!("Gleichzeitig arbeitende Factory-Sessions")).count(), 1);
    assert_eq!(text.iter().filter(|t| *t == "Limits").count(), 2, "{text:?}");
    for forbidden in ["Serverrevision", "Anfragedaten", "Request-ID", "Startbudget", "Verteilung", "Sessionlimit",
        "Tokenbudget", "Nutzung und Kosten", "Projektwissen", "Wissenskontext", "Wissen hinzufügen"] {
        assert!(!text.iter().any(|t| t.contains(forbidden)), "{text:?}");
    }
    assert!(text.iter().any(|t| t == "2"), "{text:?}");
    let picker = egui::Id::new("test-project-limit-picker");
    let picker_rect: egui::Rect = ctx.data_mut(|d| d.get_temp(picker)).unwrap();
    assert!(picker_rect.width() > 300.0, "{picker_rect:?}");
    let _ = draw(click(picker));
    for _ in 0..3 {
        let _ = draw(vec![]);
    }
    let _ = draw(click(egui::Id::new(("test-project-limit-option", 3_u64))));
    let _ = draw(vec![]);
    let _ = draw(click(egui::Id::new("test-settings-save")));
    assert_eq!(app.settings.pending.len(), 1);
    let request = &app.settings.pending[0];
    assert_eq!(request.path, format!("/v1/projects/{project}/session-limit"));
    assert_eq!(request.body["max_sessions"], 3);
    assert_eq!(request.body["expected_revision"], 1);
}
