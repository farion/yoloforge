#[test]
fn header_status_is_flat_until_hover_and_opens_connection_overview() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(820.0, 560.0), events);
    let _ = draw(&mut app, vec![]);
    let idle = draw(&mut app, vec![]);
    let rect = |key| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(key)))
            .unwrap()
    };
    let status = rect("test-header-connect");
    let top = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(820.0, status.bottom()));
    assert!(!idle
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if top.contains(t.pos) && [egui_phosphor::regular::GEAR, egui_phosphor::regular::INFO]
            .contains(&t.galley.job.text.as_str()))));
    let has_hover = |output: &egui::FullOutput| {
        output.shapes.iter().any(|shape| {
            matches!(&shape.shape,
        egui::Shape::Rect(r) if r.rect == status && r.fill == crate::design::HOVER_FILL)
        })
    };
    assert!(!has_hover(&idle));
    let padding = status.left_bottom() + egui::vec2(2.0, -2.0);
    let hovered = draw(&mut app, vec![egui::Event::PointerMoved(padding)]);
    assert!(has_hover(&hovered));
    assert_eq!(
        hovered.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
    let _ = draw(&mut app, click_events(padding));
    assert!(matches!(app.dialog.take(), Some(Dialog::ConnectionInfo)));
}

#[test]
fn header_local_copy_opens_for_the_visible_project_and_stays_open_offline() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let first = app.settings.project.unwrap();
    let mut second = app.project().unwrap().clone();
    second.id = ProjectId::new();
    second.name = "Zweites Projekt".into();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .projects
        .push(second.clone());
    let snapshot = app.snapshot.as_ref().unwrap().clone();
    app.view_intent_question(&snapshot, &snapshot.tickets[0], &snapshot.commands[0]);
    let tab = app.active_tab;
    assert!(tab > 0);
    app.settings.project = Some(second.id);
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1024.0, 680.0), events);
    let copy = || {
        ctx.data(|d| d.get_temp::<Option<egui::Rect>>(egui::Id::new("test-header-local-copy")))
            .flatten()
    };

    draw(&mut app, vec![]);
    draw(&mut app, click_events(copy().unwrap().center()));
    assert!(
        matches!(app.dialog.take(), Some(Dialog::LocalCopy { project, .. }) if project == first)
    );
    assert_eq!(app.active_tab, tab);

    app.online = false;
    draw(&mut app, vec![]);
    draw(&mut app, click_events(copy().unwrap().center()));
    draw(&mut app, vec![]);
    assert!(
        matches!(app.dialog.as_ref(), Some(Dialog::LocalCopy { project, .. }) if *project == second.id)
    );

    app.dialog = None;
    app.online = true;
    app.settings.project = None;
    let output = draw(&mut app, vec![]);
    assert!(copy().is_none());
    let factory = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-connect")))
        .unwrap();
    assert!(!output
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if factory.contains_rect(r.rect) && r.rect.size() == egui::vec2(16.0, 4.0))));
}

#[test]
fn header_runner_group_fits_as_a_unit_and_details_remain_accessible() {
    use crate::app::{AMBER, GREEN, MUTED};
    use egui_phosphor::regular::{
        ARROWS_CLOCKWISE, CLOCK, CPU, FACTORY, GEAR_SIX, HARD_DRIVE, WARNING,
    };
    use factory_core::OpenCodeStatus;

    #[track_caller]
    fn text(
        output: &egui::FullOutput,
        rect: egui::Rect,
        label: impl Fn(&str) -> bool,
    ) -> &egui::epaint::TextShape {
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if rect.contains(t.pos) && label(&t.galley.job.text) => {
                    Some(t)
                }
                _ => None,
            })
            .expect("missing text in the expected header slot")
    }

    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "0.2.13".into();
    let local_id = snapshot.runners[0].id;
    let full_name = "Büro: sehr langer Runner-Name ohne Auslassungszeichen";
    let project = app.settings.project.unwrap();
    snapshot.runners[0].name = full_name.into();
    snapshot.runners[0].version = "0.2.11".into();
    snapshot.runners[0].project_sync_status.insert(
        project,
        project_sync::ProjectStatus {
            syncing: true,
            ..Default::default()
        },
    );
    let cloud_id = RunnerId::new();
    snapshot.runners.push(RunnerView {
        id: cloud_id,
        name: "Cloud Build".into(),
        location: RunnerLocation::Server,
        version: "v0.2.12".into(),
        connection: ConnectionState::Unreachable,
        ..snapshot.runners[0].clone()
    });
    let draw = |app: &mut App, width, time, events| {
        ctx.run(
            egui::RawInput {
                time: Some(time),
                ..frame_input(egui::vec2(width, 560.0), events)
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let wide = 820.0;
    let output = draw(&mut app, wide, 0.1, vec![]);
    let local = rect(egui::Id::new(("test-header-runner", local_id)));
    let cloud = rect(egui::Id::new(("test-header-runner", cloud_id)));
    let link = rect(egui::Id::new("test-header-connect"));
    let top = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(wide, link.bottom()));
    let copy = ctx
        .data(|d| d.get_temp::<Option<egui::Rect>>(egui::Id::new("test-header-local-copy")))
        .flatten()
        .unwrap();
    let factory = text(&output, link, |s| s == "Factory");
    assert!(text(&output, link, |s| s == "v0.2.13").pos.y > factory.pos.y);
    text(&output, link, |s| s == FACTORY);
    text(&output, copy, |s| s == HARD_DRIVE);
    text(&output, copy, |s| s == "Projekt 界");
    assert!(link.right() < local.left());
    assert!(local.right() < cloud.left() && cloud.right() < copy.left());
    assert!((copy.right() - (wide - 10.0)).abs() < 1.0);
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::Text(t)
        if top.contains(t.pos) && t.galley.job.text == "·"))
            .count(),
        0
    );
    assert_eq!(local.height(), crate::design::ICON_BUTTON_SIZE);
    assert_eq!((cloud.top(), cloud.bottom()), (local.top(), local.bottom()));
    let name = text(&output, local, |s| s.starts_with("Büro:"));
    let version = text(&output, local, |s| s == "v0.2.11");
    assert!(name.pos.y < version.pos.y && name.galley.size().x <= 120.0);
    assert!(!name.galley.job.text.contains('…') && name.galley.job.text != full_name);
    let alphas: Vec<_> = name
        .galley
        .job
        .sections
        .iter()
        .map(|s| s.format.color.a())
        .collect();
    assert_eq!(alphas.len(), 6);
    assert!(alphas.windows(2).all(|a| a[0] > a[1]));
    let assert_icon = |output: &egui::FullOutput, slot, glyph, color| {
        assert_eq!(
            text(output, slot, |s| s == glyph).galley.job.sections[0]
                .format
                .color,
            color
        );
        assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if slot.contains(t.pos) && [ARROWS_CLOCKWISE, CLOCK, GEAR_SIX, WARNING].contains(&t.galley.job.text.as_str()))));
    };
    // Both Runners can execute Intents: role icons do not encode location.
    assert_icon(&output, local, CPU, GREEN);
    assert_icon(&output, cloud, CPU, MUTED);
    for label in ["Cloud Build", "v0.2.12"] {
        assert_eq!(
            text(&output, cloud, |s| s == label).galley.job.sections[0]
                .format
                .color,
            MUTED
        );
    }
    let mut time = 0.1;
    let mut hovered = None;
    assert_hover_tooltip(&ctx, local.center(), full_name, |events| {
        time += 0.1;
        let output = draw(&mut app, wide, time, events);
        hovered = Some(output.clone());
        output
    });
    for expected in [
        "v0.2.11",
        "Online",
        crate::tr!("Sync läuft"),
        "1 wartet auf Antwort",
    ] {
        assert!(hovered.as_ref().unwrap().shapes.iter().any(|shape|
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == expected)),
            "missing runner tooltip detail: {expected}");
    }
    for heading in [crate::tr!("Sync"), crate::tr!("Aktivität")] {
        assert!(!hovered.as_ref().unwrap().shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == heading)
        ));
    }
    for heading in [full_name] {
        assert!(hovered.as_ref().unwrap().shapes.iter().any(
            |shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == heading
                && text.galley.job.sections.iter().all(|section| section.format.font_id.family
                    == egui::FontFamily::Name("factory-bold".into())))
        ));
    }
    let bar = |output: &egui::FullOutput, slot: egui::Rect| {
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if slot.contains_rect(r.rect) && r.rect.size() == egui::vec2(16.0, 4.0) =>
                {
                    Some(r.fill)
                }
                _ => None,
            })
            .unwrap()
    };
    let glyph = text(&output, local, |s| s == CPU);
    assert!(
        (glyph.pos.y + glyph.galley.size().y / 2.0 - (name.pos.y + name.galley.size().y / 2.0))
            .abs()
            < 1.0
    );
    time += 0.6;
    let faded = draw(&mut app, wide, time, vec![]);
    assert_ne!(bar(&output, local), bar(&faded, local));
    time += 0.1;
    let _ = draw(
        &mut app,
        wide,
        time,
        click_events(local.left_bottom() + egui::vec2(2.0, -2.0)),
    );
    assert!(matches!(app.dialog.take(), Some(Dialog::RunnerDetails(_))));
    time += 0.1;
    let previous_page = app.page();
    let _ = draw(
        &mut app,
        wide,
        time,
        click_events(copy.right_bottom() + egui::vec2(-2.0, -2.0)),
    );
    assert!(
        matches!(app.dialog.take(), Some(Dialog::LocalCopy { project: id, confirm_remove: false }) if id == project)
    );
    assert_eq!(app.page(), previous_page);

    // Transport availability alone colors the icon; work, diagnostics and the
    // independently pulsing sync bar must not overwrite that signal.
    ctx.style_mut(|style| style.animation_time = 0.0);
    let ready = OpenCodeStatus::Ready {
        version: "test".into(),
    };
    for (connection, service, command, color) in [
        (
            ConnectionState::Online,
            ready.clone(),
            CommandState::Accepted,
            GREEN,
        ),
        (
            ConnectionState::Online,
            ready.clone(),
            CommandState::Failed,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::Unavailable,
            CommandState::Accepted,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::Unsupported {
                version: "old".into(),
            },
            CommandState::Accepted,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::Unavailable,
            CommandState::Failed,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::Unsupported {
                version: "old".into(),
            },
            CommandState::Failed,
            GREEN,
        ),
        (
            ConnectionState::Online,
            OpenCodeStatus::NotConfigured,
            CommandState::Failed,
            GREEN,
        ),
        (
            ConnectionState::Suspect,
            ready,
            CommandState::Accepted,
            MUTED,
        ),
        (
            ConnectionState::Unreachable,
            OpenCodeStatus::Unavailable,
            CommandState::Accepted,
            MUTED,
        ),
    ] {
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].project_sync_status.clear();
        snapshot.runners[0].connection = connection;
        snapshot.runners[0].opencode = service;
        snapshot.questions.clear();
        snapshot.tickets[0].status = if command == CommandState::Failed {
            TicketState::RecoveryQueued
        } else {
            TicketState::InProgress
        };
        snapshot.commands[0].state = command;
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        time += 0.2;
        assert_icon(&draw(&mut app, wide, time, vec![]), local, CPU, color);
        assert_eq!(rect(egui::Id::new(("test-header-runner", local_id))), local);
    }

    for (blocked, expected) in [(false, GREEN), (true, AMBER)] {
        let runner = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0];
        runner.connection = ConnectionState::Online;
        runner.project_sync_status.insert(
            project,
            project_sync::ProjectStatus {
                confirmed: !blocked,
                repair_pending: blocked,
                ..Default::default()
            },
        );
        time += 0.2;
        assert_eq!(bar(&draw(&mut app, wide, time, vec![]), local), expected);
    }

    let narrow = 430.0;
    let output = draw(&mut app, narrow, time + 1.0, vec![]);
    text(&output, top, |s| s == "v0.2.13");
    text(&output, top, |s| s == HARD_DRIVE);
    assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if top.contains(t.pos) && ["·", "v0.2.11", "v0.2.12"].contains(&t.galley.job.text.as_str()))));
    let link = rect(egui::Id::new("test-header-connect"));
    let logo = rect(egui::Id::new("test-header-logo"));
    assert!(logo.right() < link.left());
    draw(&mut app, narrow, time + 1.2, click_events(link.center()));
    assert!(matches!(app.dialog, Some(Dialog::ConnectionInfo)));
    for width in [narrow, wide] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 560.0));
        for _ in 0..4 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| app.draw_dialog(ctx),
            );
        }
        let modal = ctx
            .memory(|m| m.area_rect(egui::Id::new("factory-dialog")))
            .unwrap();
        assert!(
            screen.shrink(30.0).contains_rect(modal),
            "{width}: {modal:?}"
        );
        let close = rect(egui::Id::new("test-dialog-close-rect"));
        assert!(modal.contains_rect(close));
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(modal.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -600.0),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| app.draw_dialog(ctx),
        );
        let redraw = || egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        for _ in 0..14 {
            let _ = ctx.run(redraw(), |ctx| app.draw_dialog(ctx));
        }
        let output = ctx.run(redraw(), |ctx| app.draw_dialog(ctx));
        assert_eq!(rect(egui::Id::new("test-dialog-close-rect")), close);
        let labels = frame_text(&output);
        for expected in ["Verbindungsübersicht", "Trennen"] {
            assert!(
                labels.iter().any(|label| label.contains(expected)),
                "{width}: {expected}: {labels:?}"
            );
        }
        for removed in [full_name, "Cloud Build", "Sync:", "Aktivität:"] {
            assert!(
                !labels.iter().any(|label| label.contains(removed)),
                "{width}: {labels:?}"
            );
        }
    }
}

#[test]
fn sidebar_version_opens_about_with_current_version_and_github_link() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                time: Some({
                    let next = time.get() + 1.0 / 60.0;
                    time.set(next);
                    next
                }),
                ..frame_input(egui::vec2(820.0, 680.0), events)
            },
            |ctx| {
                app.draw_shell(ctx);
                if let Some(mut dialog) = app.dialog.take() {
                    if !dialog.show(ctx, app) {
                        app.dialog = Some(dialog);
                    }
                }
            },
        )
    };
    let rect = |key| {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(key)))
            .unwrap()
    };
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let viewport = rect("test-sidebar-viewport");
    if !viewport.contains(rect("test-sidebar-version").center()) {
        draw(&mut app, vec![egui::Event::PointerMoved(viewport.center())]);
        draw(
            &mut app,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -1000.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        for _ in 0..30 {
            draw(&mut app, vec![]);
        }
    }
    let about = rect("test-sidebar-version");
    let viewport = rect("test-sidebar-viewport");
    assert!(
        viewport.contains(about.center()),
        "Version link {about:?} outside sidebar {viewport:?}"
    );
    draw(&mut app, vec![egui::Event::PointerMoved(about.center())]);
    let hover = draw(&mut app, vec![]);
    assert_eq!(
        hover.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
    draw(&mut app, click_events(about.center()));
    assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::About)));
    draw(&mut app, vec![]);
    let output = draw(&mut app, vec![]);
    let (image, info, link) = ctx
        .data_mut(|d| {
            d.get_temp::<(egui::Rect, egui::Rect, egui::Rect)>(egui::Id::new("test-about-layout"))
        })
        .unwrap();
    assert!((image.width() / image.height() - 4.0 / 3.0).abs() < 0.01);
    assert!((image.right() - info.right() - crate::design::DIALOG_PADDING as f32).abs() < 1.0);
    assert!((image.bottom() - info.bottom() - crate::design::DIALOG_PADDING as f32).abs() < 1.0);
    for label in [
        "About",
        "YoloForge",
        concat!("v", env!("CARGO_PKG_VERSION")),
        "License GPL v3.0",
        "GitHub",
    ] {
        assert!(
            output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.job.text == label
            )),
            "Missing About label: {label}"
        );
    }
    let output = draw(&mut app, click_events(link.center()));
    assert!(output
        .platform_output
        .commands
        .iter()
        .any(|command| matches!(
            command, egui::OutputCommand::OpenUrl(url) if url.url == crate::dialogs::ABOUT_GITHUB
        )));
    draw(
        &mut app,
        click_events(rect("test-dialog-close-rect").center()),
    );
    assert!(app.dialog.is_none());
}

#[test]
fn header_arrows_scroll_continuously_and_fill_the_available_width() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let template = snapshot.commands[0].clone();
    for _ in 0..5 {
        snapshot.commands.push(RunnerCommand {
            intent_key: None,
            id: CommandId::new(),
            ..template.clone()
        });
    }
    let roots: Vec<_> = snapshot
        .commands
        .iter()
        .map(RunnerCommand::session_root)
        .collect();
    for root in roots {
        app.open_session(project, root);
    }
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let width = std::cell::Cell::new(820.0);
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                time: Some({
                    let next = time.get() + 1.0 / 60.0;
                    time.set(next);
                    next
                }),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width.get(), 560.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    let scroll = || {
        ctx.data_mut(|d| {
            d.get_temp::<(egui::Rect, f32, f32)>(egui::Id::new("test-header-tab-scroll"))
        })
        .unwrap()
    };
    let logo = || {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-logo")))
            .unwrap()
    };
    let arrow = |label| {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-icon-button", label))))
            .unwrap()
    };
    let click = |app: &mut App, pos| {
        let _ = draw(
            app,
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
        let _ = draw(app, vec![]);
    };
    for _ in 0..60 {
        let _ = draw(&mut app, vec![]);
    }
    let (viewport, content, initial_offset) = scroll();
    let pinned = logo();
    assert!(initial_offset > 0.0);
    assert!(
        (initial_offset - (content - viewport.width())).abs() < 1.0,
        "offset {initial_offset}, content {content}, viewport {viewport:?}"
    );
    assert!(pinned.right() < arrow("Tabs nach links").left());
    let assert_rows = || {
        let status: egui::Rect = ctx
            .data(|d| d.get_temp(egui::Id::new("test-header-connect")))
            .unwrap();
        let copy = ctx
            .data(|d| d.get_temp::<Option<egui::Rect>>(egui::Id::new("test-header-local-copy")))
            .flatten()
            .unwrap();
        let right_arrow = arrow("Tabs nach rechts");
        let viewport = scroll().0;
        for action in [status, copy] {
            assert!(action.bottom() < viewport.top().min(right_arrow.top()));
        }
        assert!(viewport.right() > copy.left());
        assert!((right_arrow.right() - copy.right()).abs() < 1.0);
    };
    assert_rows();
    assert!(
        (arrow("Tabs nach rechts").left() - viewport.right() - ctx.style().spacing.item_spacing.x)
            .abs()
            < 1.0
    );
    let last: egui::Rect = ctx
        .data_mut(|d| {
            d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-header-tab", app.tabs.len())))
        })
        .unwrap()
        .0;
    assert!((last.right() - viewport.right()).abs() < 1.0);

    click(&mut app, arrow("Tabs nach links").center());
    let moving_offset = scroll().2;
    assert!(moving_offset < initial_offset && moving_offset > 0.0);
    for _ in 0..60 {
        let _ = draw(&mut app, vec![]);
    }
    let settled_offset = scroll().2;
    assert!(
        settled_offset < moving_offset,
        "Arrow scrolling should be animated, not an immediate jump"
    );
    let distance = initial_offset - settled_offset;
    assert!((distance - viewport.width() * 0.65).abs() < 2.0,
        "distance={distance}, viewport_width={}, initial_offset={initial_offset}, settled_offset={settled_offset}", viewport.width());
    assert!(
        (distance - 220.0).abs() > 10.0,
        "Must not page one tab at a time"
    );
    assert_eq!(logo(), pinned);
    assert_eq!(app.active_tab, app.tabs.len());
    click(&mut app, arrow("Tabs nach rechts").center());
    for _ in 0..60 {
        let _ = draw(&mut app, vec![]);
    }
    assert!((scroll().2 - initial_offset).abs() < 1.0);
    // A regular wheel and horizontal trackpad input both scroll the tab strip.
    for delta in [egui::vec2(0.0, 37.0), egui::vec2(37.0, 0.0)] {
        let before = scroll().2;
        let _ = draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(viewport.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        for _ in 0..60 {
            let _ = draw(&mut app, vec![]);
        }
        assert!(scroll().2 < before);
    }
    width.set(1200.0);
    let _ = draw(&mut app, vec![]);
    assert_rows();
    let active = app.active_tab;
    let open_tabs = app.tabs.len();
    assert!(
        active > 1,
        "Back must return to the menu page even with multiple open tabs"
    );
    let back = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-back")))
        .unwrap();
    let page = app.page();
    click(&mut app, back.center());
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.page(), page);
    assert_eq!(app.tabs.len(), open_tabs);
    assert_eq!(logo(), pinned);
}
