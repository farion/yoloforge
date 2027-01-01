#[test]
fn global_header_uses_shared_tabs_and_close_only_removes_the_view() {
    let mut app = fixture();
    app.fixture_snapshot_mut().tickets[0].status = TicketState::ImplementationNeedsReply;
    app.set_page(Page::Infrastructure);
    let project = app.settings.project.unwrap();
    let snapshot = app.snapshot.as_ref().unwrap();
    let command = snapshot.commands[0].clone();
    let runner_id = snapshot.runners[0].id;
    let intent = &mut app.fixture_snapshot_mut().tickets[0];
    intent.title = format!("Titel\n{}", "Ein sehr langer Intent-Titel ".repeat(12));
    intent.key = "YOLO-123".into();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(820.0, 560.0), events);
    let rect = |name| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name)))
            .unwrap()
    };
    let runner = || {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-header-runner", runner_id))))
            .unwrap()
    };
    let without_tabs = draw(&mut app, vec![]);
    let header_without_tabs = rect("test-global-header");
    let sidebar_without_tabs = rect("test-sidebar-panel");
    let runner_without_tabs = runner();
    app.open_session(project, command.session_root());
    let first_with_tab = draw(&mut app, vec![]);
    let tab = |index| {
        ctx.data_mut(|d| {
            d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-header-tab", index)))
        })
        .unwrap()
    };
    let session = tab(1usize);
    assert!(session.1);
    let global_header = rect("test-global-header");
    let sidebar = rect("test-sidebar-panel");
    let header = rect("test-page-header");
    let back = rect("test-session-back");
    let workspace = ctx
        .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-workspace-button")))
        .unwrap()
        .0;
    let title = rect("test-intent-title");
    assert!(header.contains_rect(workspace));
    assert!(workspace.left() > title.right());
    assert!(workspace.center().x > header.center().x);
    assert!(
        (header.right() - workspace.right() - (back.left() - header.left())).abs() < 1.0,
        "The folder and back controls must align with opposite content edges"
    );
    assert!((back.center().y - workspace.center().y).abs() < 1.0);
    assert!(global_header.contains_rect(session.0));
    assert!((session.0.left() - sidebar.right() - 10.0).abs() < 1.0);
    assert!((global_header.bottom() - sidebar.top()).abs() < 1.0);
    assert!((global_header.bottom() - header.top()).abs() < 1.0);
    assert_eq!(global_header, header_without_tabs);
    assert_eq!(sidebar, sidebar_without_tabs);
    assert_eq!(runner(), runner_without_tabs);
    let row_gap = session.0.top() - runner().bottom();
    assert!(
        (0.0..=3.0).contains(&row_gap),
        "The tab row must sit just below the Runner buttons: {row_gap} pt"
    );
    assert!((header.left() - sidebar.right()).abs() < 1.0);
    assert!(header.contains_rect(back));
    let logo = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-logo")))
        .unwrap();
    assert!(global_header.contains_rect(logo) && logo.right() < sidebar.right());
    assert!((logo.height() - (56.0 * 4.0 / 3.0 - 20.0)).abs() < 1.0);
    assert_eq!(session.0.height(), crate::design::SECTION_TAB_HEIGHT);
    let navigation_rect = |group, page| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((group, page))))
            .unwrap()
    };
    let is_selected = |output: &egui::FullOutput, row| {
        output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect == row && rect.fill == crate::design::SELECTED_FILL
    ))
    };
    let infrastructure = || navigation_rect("test-factory-navigation", Page::Infrastructure);
    let overview = || navigation_rect("test-project-navigation", Page::Overview);
    let output = draw(&mut app, vec![]);
    assert!(
        !is_selected(&output, infrastructure()),
        "The active session tab replaces the Factory menu selection"
    );
    let full_width_separator = |shape: &egui::epaint::ClippedShape| {
        matches!(&shape.shape,
            egui::Shape::LineSegment { points: [start, end], stroke }
                if (start.x - global_header.left()).abs() < 1.0 && end.x >= 819.0 && start.y == end.y
                    && stroke.color == crate::design::SEPARATOR_COLOR
                    && (start.y + stroke.width / 2.0 - session.0.bottom()).abs() < 1.0
        )
    };
    assert!(
        without_tabs.shapes.iter().any(full_width_separator),
        "The separator must stay in the same position without tabs"
    );
    assert!(
        first_with_tab.shapes.iter().any(full_width_separator),
        "The header separator must run below the tabs from the first frame"
    );
    assert!(
        !output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::LineSegment { points: [start, end], stroke }
                if start.x == global_header.left() && end.x >= 819.0 && start.y == end.y
                    && stroke.color == crate::design::SEPARATOR_COLOR && start.y < session.0.top()
        )),
        "No window-wide separator may split the header above the tabs"
    );
    let header_text: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| {
            if let egui::epaint::Shape::Text(text) = &shape.shape {
                Some(text)
            } else {
                None
            }
        })
        .collect();
    let factory = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-connect")))
        .unwrap();
    assert!(header_text
        .iter()
        .filter(|text| text.galley.job.text == "Factory" && text.pos.y < session.0.bottom())
        .all(|text| factory.contains(text.pos)));
    assert!(!header_text.iter().any(|text| text.galley.job.text
        == egui_phosphor::regular::TERMINAL_WINDOW
        && text.pos.y <= session.0.bottom()));
    let status = task_display_status(
        app.snapshot.as_ref().unwrap(),
        &app.snapshot.as_ref().unwrap().tickets[0],
    );
    assert!(!header_text
        .iter()
        .any(|text| text.galley.job.text == status && text.pos.y < session.0.bottom()));
    let question = header_text
        .iter()
        .find(|text| {
            text.galley.job.text == egui_phosphor::regular::QUESTION && session.0.contains(text.pos)
        })
        .unwrap();
    assert_eq!(
        question.galley.job.sections[0].format.color,
        crate::app::PURPLE
    );
    let tab_title = header_text
        .iter()
        .find(|text| {
            text.galley.job.text.starts_with("YOLO-123:") && text.pos.y < session.0.bottom()
        })
        .unwrap();
    assert!(question.pos.x + question.galley.size().x < tab_title.pos.x);
    assert!(!header_text
        .iter()
        .any(|text| text.galley.job.text == "Ansicht und Archiv"));
    assert!(
        session.0.width() <= 190.0,
        "Tabs stay compact even with spare space"
    );
    assert!(header.top() >= session.0.bottom() - 1.0);
    for (in_tab_strip, font) in [
        (true, egui::FontId::proportional(14.0)),
        (
            false,
            egui::FontId::proportional(crate::design::PAGE_TITLE_FONT_SIZE),
        ),
    ] {
        let title = header_text
            .iter()
            .find(|text| {
                text.galley.job.text.starts_with("YOLO-123:")
                    && (text.pos.y < session.0.bottom()) == in_tab_strip
            })
            .unwrap();
        assert_eq!(title.galley.job.sections[0].format.font_id, font);
        assert_eq!(title.galley.rows.len(), 1);
        let displayed: String = title.galley.rows[0]
            .glyphs
            .iter()
            .map(|glyph| glyph.chr)
            .collect();
        assert!(
            displayed.starts_with("YOLO-123: Titel"),
            "{displayed}; in_tab_strip={in_tab_strip}, tab_width={}, text_width={}",
            session.0.width(),
            title.galley.size().x
        );
        if in_tab_strip {
            assert!(!displayed.ends_with('…') && displayed.len() < 30);
            let alpha: Vec<_> = title
                .galley
                .job
                .sections
                .iter()
                .map(|s| s.format.color.a())
                .collect();
            assert_eq!(alpha.len(), 6);
            assert_eq!(alpha[0], 255);
            assert!(
                alpha.windows(2).all(|a| a[0] > a[1]) && alpha[5] <= 20,
                "{alpha:?}"
            );
        } else {
            assert!(title.galley.elided && displayed.ends_with('…'));
            assert!(title.pos.x >= back.right());
        }
    }
    assert!(
        first_with_tab.shapes.iter().any(|s| matches!(&s.shape,
            egui::epaint::Shape::Rect(r) if r.fill == crate::app::BLUE
                && (r.rect.bottom() - session.0.bottom()).abs() < 1.0
                && (r.rect.width() - session.0.width()).abs() < 1.0
                && s.clip_rect.contains_rect(r.rect)
        )),
        "Active header tab needs the shared blue underline"
    );
    let click = crate::tests::click_events;
    let _ = draw(&mut app, click(back.center()));
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.page(), Page::Infrastructure);
    assert_eq!(app.tabs.len(), 1);
    assert!(app.dialog.is_none());
    let output = draw(&mut app, vec![egui::Event::PointerGone]);
    assert!(
        is_selected(&output, infrastructure()),
        "Back restores the Factory menu selection"
    );
    assert_eq!(rect("test-sidebar-panel"), sidebar);
    assert!((rect("test-page-header").top() - header.top()).abs() < 1.0);
    let _ = draw(&mut app, click(session.0.center()));
    assert_eq!(app.active_tab, 1);
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, click(overview().center()));
    assert_eq!(app.page(), Page::Overview);
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.tabs.len(), 1);
    let _ = draw(&mut app, click(session.0.center()));
    assert_eq!(app.active_tab, 1);
    let output = draw(&mut app, vec![]);
    assert!(
        !is_selected(&output, overview()),
        "The active session tab replaces the project menu selection"
    );
    let closing = draw(
        &mut app,
        click(egui::pos2(session.0.right() - 18.0, session.0.center().y)),
    );
    assert!(app.tabs.is_empty());
    assert_eq!(app.active_tab, 0);
    assert_eq!(rect("test-global-header"), header_without_tabs);
    assert!(closing.shapes.iter().any(full_width_separator));
    let output = draw(&mut app, vec![]);
    assert_eq!(rect("test-global-header"), header_without_tabs);
    assert_eq!(rect("test-sidebar-panel"), sidebar_without_tabs);
    assert!(output.shapes.iter().any(full_width_separator));
    assert!(
        is_selected(&output, overview()),
        "Closing the active tab restores the project menu selection"
    );
    assert_eq!(app.snapshot.as_ref().unwrap().commands[0], command);
    assert!(
        app.settings.pending.is_empty(),
        "Closing a view must not issue a command"
    );
}

#[test]
fn header_tab_gear_uses_pill_color_and_rotates_only_during_agent_work() {
    let mut app = fixture();
    app.fixture_snapshot_mut().tickets[0].status = TicketState::ImplementationNeedsReply;
    let project = app.settings.project.unwrap();
    let root = app.snapshot.as_ref().unwrap().commands[0].id;
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, time| {
        ctx.run(
            egui::RawInput {
                time: Some(time),
                ..frame_input(egui::vec2(820.0, 560.0), vec![])
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    let gear = |output: &egui::FullOutput| {
        let (tab, _) = ctx
            .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-header-tab", 1usize))))
            .unwrap();
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if tab.contains(t.pos) && t.galley.job.text == egui_phosphor::regular::GEAR_SIX =>
            {
                Some((t.angle, t.galley.job.sections[0].format.color))
            }
            _ => None,
        })
    };
    assert!(gear(&draw(&mut app, 0.0)).is_none());
    let snapshot = app.fixture_without_questions();
    snapshot.tickets[0].status = TicketState::InProgress;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let color = crate::views::intent_pill_color(snapshot.tickets[0].status);
    let first = gear(&draw(&mut app, 0.2)).unwrap();
    let second = gear(&draw(&mut app, 0.4)).unwrap();
    assert_ne!(first.0, second.0);
    assert_eq!((first.1, second.1), (color, color));
    let snapshot = app.fixture_snapshot_mut();
    snapshot.tickets[0].status = TicketState::ImplementationQueued;
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Pending;
    assert!(gear(&draw(&mut app, 0.6)).is_none());
    let snapshot = app.fixture_snapshot_mut();
    snapshot.tickets[0].status = TicketState::WaitingAcceptance;
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert!(gear(&draw(&mut app, 0.8)).is_none());
}

#[test]
fn header_shows_connection_attempts_and_live_server_details() {
    use crate::backend::Event;

    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.server = "https://yoloforge.trigon-media.com:443".into();
    let draw = |app: &mut App| shell_frame(app, egui::vec2(820.0, 560.0), vec![]);
    let has_status = |output: &egui::FullOutput, label: &str| {
        let status = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-connect")))
            .unwrap();
        output.shapes.iter().any(|shape| {
            matches!(&shape.shape,
            egui::Shape::Text(text) if status.contains(text.pos) && text.galley.job.text == label
                && text.galley.rows.len() == 1 && !text.galley.elided)
        })
    };
    let snapshot = app.fixture_snapshot_mut();
    snapshot.server_version = "0.1.11".into();
    let mut runner = snapshot.runners[0].clone();
    runner.id = RunnerId::new();
    runner.connection = ConnectionState::Unreachable;
    snapshot.runners.push(runner);
    let output = draw(&mut app);
    assert!(has_status(&output, "Factory"));
    assert!(has_status(&output, "v0.1.11"));
    let snapshot = app.fixture_snapshot_mut();
    snapshot.server_version = "v0.1.12".into();
    snapshot.runners.pop();
    let output = draw(&mut app);
    assert!(has_status(&output, "Factory"));
    assert!(has_status(&output, "v0.1.12"));
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    let connecting = "Verbinde ... yoloforge.trigon-media.com";
    app.backend.use_manual_snapshots_for_test();
    app.backend.connect(&app.server, &"x".repeat(32)).unwrap();
    app.backend
        .emit_for_test(Event::Snapshot(Err("Server nicht erreichbar".into())));
    app.receive();
    assert!(has_status(&draw(&mut app), connecting));
    crate::i18n::set_language(crate::i18n::Language::English);
    assert!(has_status(
        &draw(&mut app),
        "Connecting ... yoloforge.trigon-media.com"
    ));
    crate::i18n::set_language(crate::i18n::Language::German);

    for error in ["Server nicht erreichbar", "Zeitüberschreitung"] {
        app.backend
            .emit_for_test(Event::Snapshot(Err(error.into())));
        app.receive();
        assert!(has_status(&draw(&mut app), connecting));
        assert!(!app.online, "Cached data must not enable online actions");
    }

    app.backend
        .emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    let output = draw(&mut app);
    assert!(!app.connecting);
    assert!(has_status(&output, "v0.1.12"));

    app.backend
        .emit_for_test(Event::Snapshot(Err("Server nicht erreichbar".into())));
    app.receive();
    assert!(has_status(&draw(&mut app), connecting));
    app.backend
        .emit_for_test(Event::SnapshotAuthRejected("HTTP 401".into()));
    app.receive();
    assert!(!app.connection_active());
    assert!(has_status(&draw(&mut app), "Nicht verbunden"));

    app.connect(app.server.clone(), "x".repeat(32)).unwrap();
    // A snapshot queued before disconnect must not change the header afterward.
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.disconnect();
    app.receive();
    let output = draw(&mut app);
    assert!(has_status(&output, "Nicht verbunden"));
}
