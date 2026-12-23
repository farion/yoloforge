use super::*;

fn frame(app: &mut App, size: egui::Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
    let ctx = app.backend.context().clone();
    ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx))
}

fn rect(app: &App, key: impl std::hash::Hash) -> egui::Rect {
    app.backend.context().data(|d| d.get_temp(egui::Id::new(key))).unwrap()
}

#[test]
fn sidebar_rail_toggle_persists_both_widths_and_does_not_expand_on_hover() {
    let mut app = fixture();
    let size = egui::vec2(1360.0, 900.0);
    for collapsed in [false, true, false] {
        frame(&mut app, size, vec![]);
        assert_eq!(rect(&app, "test-sidebar-panel").width(), if collapsed { 56.0 } else { 300.0 });
        assert_eq!(app.settings.sidebar_collapsed, collapsed);
        let encoded = serde_json::to_value(&app.settings).unwrap();
        let restored: crate::persistence::Settings = serde_json::from_value(encoded).unwrap();
        assert_eq!(restored.sidebar_collapsed, collapsed);
        let toggle = rect(&app, "test-sidebar-toggle").center();
        frame(&mut app, size, vec![egui::Event::PointerMoved(toggle)]);
        assert_eq!(app.settings.sidebar_collapsed, collapsed);
        frame(&mut app, size, click_events(toggle));
        assert_eq!(app.settings.sidebar_collapsed, !collapsed);
        assert!(app.settings_dirty);
    }
    let old: crate::persistence::Settings = serde_json::from_value(json!({})).unwrap();
    assert!(!old.sidebar_collapsed);
}

#[test]
fn sidebar_rail_navigation_and_creation_have_separate_targets() {
    let mut app = fixture();
    app.settings.sidebar_collapsed = true;
    app.settings.page = Page::Overview;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(factory_protocol::directs::CAPABILITY.into());
    let size = egui::vec2(1360.0, 1100.0);
    frame(&mut app, size, vec![]);
    let ctx = app.backend.context().clone();
    let action = |page| ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-rail-add", page)))).unwrap();
    for page in [Page::Sessions, Page::Tasks] {
        let nav = rect(&app, ("test-project-navigation", page));
        let (add, enabled) = action(page);
        assert!(enabled);
        assert_eq!(nav.width(), 44.0);
        assert_eq!(nav.height(), 48.0);
        assert!(add.top() >= nav.bottom());
        assert!(!nav.intersects(add));
        frame(&mut app, size, click_events(nav.center()));
        assert_eq!(app.settings.page, page);
        assert!(app.dialog.is_none(), "Navigation must not create an Intent");
    }
    let (add, _) = action(Page::Tasks);
    frame(&mut app, size, click_events(add.center()));
    assert!(matches!(app.dialog, Some(Dialog::Task(_))));
    app.dialog = None;
    let page_before_create = app.settings.page;
    let (add, _) = action(Page::Sessions);
    frame(&mut app, size, click_events(add.center()));
    assert_eq!(app.settings.page, page_before_create);
    assert!(app.settings.pending.iter().any(|write| write.path == "/v1/directs"));
    app.online = false;
    frame(&mut app, size, vec![]);
    assert!(!action(Page::Sessions).1, "Offline chat creation keeps its permission");
}

#[test]
fn sidebar_rail_small_window_scrolls_footer_but_keeps_toggle_visible() {
    let mut app = fixture();
    app.settings.sidebar_collapsed = true;
    let size = egui::vec2(760.0, 360.0);
    frame(&mut app, size, vec![]);
    let toggle = rect(&app, "test-sidebar-toggle");
    let viewport = rect(&app, "test-sidebar-viewport");
    assert!(rect(&app, "test-sidebar-version").bottom() > viewport.bottom());
    frame(&mut app, size, vec![
        egui::Event::PointerMoved(viewport.center()),
        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -2000.0),
            modifiers: egui::Modifiers::NONE },
    ]);
    for _ in 0..30 { frame(&mut app, size, vec![]); }
    assert!(viewport.contains_rect(rect(&app, "test-sidebar-version")));
    assert_eq!(rect(&app, "test-sidebar-toggle"), toggle);
}

#[test]
fn sidebar_rail_project_switch_menu_and_empty_list() {
    let mut app = fixture();
    app.settings.sidebar_collapsed = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let first = snapshot.projects[0].id;
    snapshot.projects[0].logo = None;
    let mut second = snapshot.projects[0].clone();
    second.id = ProjectId::new();
    second.name = "Zweites Projekt ohne Logo".into();
    let second_id = second.id;
    snapshot.projects.push(second);
    let size = egui::vec2(760.0, 420.0);
    let output = frame(&mut app, size, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == "P"), "Neutral initial tile without logo");
    let controls = || app.backend.context().data(|d|
        d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))).unwrap();
    let (selector, menu) = controls();
    assert!(menu.top() >= selector.bottom());
    frame(&mut app, size, click_events(selector.center()));
    frame(&mut app, size, vec![]);
    let popup = rect(&app, "test-rail-project-popup");
    assert!(popup.left() >= 56.0);
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(popup));
    let (option, clip) = app.backend.context().data(|d|
        d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new(("test-project-picker-option", second_id)))).unwrap();
    assert!(clip.contains_rect(option));
    frame(&mut app, size, click_events(option.center()));
    assert_eq!(app.settings.project, Some(second_id));
    assert_ne!(app.settings.project, Some(first));
    frame(&mut app, size, vec![]);
    let (_, menu) = app.backend.context().data(|d|
        d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))).unwrap();
    frame(&mut app, size, click_events(menu.center()));
    frame(&mut app, size, vec![]);
    let rows = app.backend.context().data(|d| d.get_temp::<[egui::Rect; 5]>(
        egui::Id::new("test-project-menu-rows"))).unwrap();
    assert!(rows.iter().all(|row| egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(*row)));
    frame(&mut app, size, click_events(rows[1].center()));
    assert!(app.dialog.is_some(), "Project settings remain reachable");
    app.dialog = None;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.clear();
    let size = egui::vec2(760.0, 1100.0);
    frame(&mut app, size, vec![]);
    frame(&mut app, size, vec![]);
    let (create, enabled) = app.backend.context().data(|d|
        d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-create-first-project"))).unwrap();
    assert!(enabled);
    assert!(create.width() <= 44.0);
    frame(&mut app, size, click_events(create.center()));
    assert!(app.dialog.is_some(), "Project creation opens setup or the project editor");
}

#[test]
fn sidebar_rail_project_logo_and_wrapped_names_stay_inside_short_popover() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    let mut projects = app.snapshot.as_ref().unwrap().projects.clone();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(128, 128).write_to(&mut png, image::ImageFormat::Png).unwrap();
    projects[0].logo = Some(ProjectLogo::from_png(png.get_ref()).unwrap());
    projects[0].name = "Ein Projekt mit einem sehr langen vollständigen Namen, der im Picker umbricht".into();
    for n in 1..20 {
        let mut project = projects[0].clone();
        project.id = ProjectId::new();
        project.name = format!("Projekt {n}");
        projects.push(project);
    }
    let mut selected = Some(projects[0].id);
    let draw = |selected: &mut Option<ProjectId>, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 360.0))),
        events, ..Default::default()
    }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(220.0);
            let picker = crate::project_logo::rail_picker(ui, &projects, selected, |_| None, false);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("picker"), picker.rect));
        });
    });
    let _ = draw(&mut selected, vec![]);
    let trigger = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("picker"))).unwrap();
    let _ = draw(&mut selected, click_events(trigger.center()));
    let output = draw(&mut selected, vec![]);
    let popup = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-rail-project-popup"))).unwrap();
    assert!(ctx.content_rect().contains_rect(popup));
    let long = output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(text) if text.galley.job.text == projects[0].name => Some(text),
        _ => None,
    }).unwrap();
    assert!(long.galley.rows.len() > 1);
    assert!(!long.galley.job.text.contains('…'));
    let (last, clip) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(
        egui::Id::new(("test-project-picker-option", projects.last().unwrap().id)))).unwrap();
    assert!(last.bottom() > clip.bottom(), "Long lists scroll inside the window");
}

#[test]
fn sidebar_rail_badges_keep_counts_status_priority_selection_and_glyph_clear() {
    let ctx = egui::Context::default();
    let title = "Navigation";
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            design::navigation_icon(ui, Page::Tasks.icon(), title, true,
                &[(120, crate::app::MUTED), (2, crate::app::RED), (3, crate::app::PURPLE)],
                Some(design::RowIndicator::Activity(crate::app::BLUE, "Working")),
                "120 Drafts\n2 Errors\n3 Questions");
        });
    });
    let (target, glyph, selected, badge, status, details) = ctx.data(|d|
        d.get_temp::<(egui::Rect, egui::Rect, bool, Option<String>, Option<(String, egui::Color32)>, String)>(
            egui::Id::new(("test-rail-icon", title)))).unwrap();
    assert!(selected);
    assert_eq!(badge.as_deref(), Some("99+"));
    assert_eq!(status.unwrap().1, crate::app::RED);
    assert!(details.contains("120 Drafts\n2 Errors\n3 Questions"));
    assert!(details.contains("Working"));
    assert!(glyph.top() > target.top() + 10.0);
    assert!(glyph.right() < target.right() - 10.0);
    assert!(glyph.bottom() < target.bottom() - 10.0);
}
