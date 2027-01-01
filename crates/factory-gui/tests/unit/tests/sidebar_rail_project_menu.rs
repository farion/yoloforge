use super::*;

#[test]
fn sidebar_rail_combined_project_menu_scrolls_in_both_directions() {
    let mut app = fixture();
    app.settings.sidebar_collapsed = true;
    let size = egui::vec2(760.0, 360.0);
    frame(&mut app, size, vec![]);
    let selector = rect(&app, "test-project-selector");
    frame(&mut app, size, click_events(selector.center()));
    frame(&mut app, size, vec![]);
    let popup = rect(&app, "test-rail-project-popup");
    assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(popup));
    for delta in [-2000.0, 2000.0] {
        frame(
            &mut app,
            size,
            vec![
                egui::Event::PointerMoved(popup.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, delta),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        for _ in 0..30 {
            frame(&mut app, size, vec![]);
        }
        let rows = app
            .backend
            .context()
            .data(|d| d.get_temp::<[egui::Rect; 5]>(egui::Id::new("test-project-menu-rows")))
            .unwrap();
        if delta < 0.0 {
            assert!(
                popup.contains_rect(rows[4]),
                "Last project option is reachable by scrolling"
            );
        } else {
            assert!(
                popup.contains_rect(rows[1]),
                "Project settings remain reachable after scrolling back"
            );
            frame(&mut app, size, click_events(rows[1].center()));
            assert!(matches!(app.dialog, Some(Dialog::ProjectSettings(_))));
        }
    }
}

#[test]
fn sidebar_rail_combined_project_menu_keeps_offline_switching() {
    let mut app = fixture();
    app.settings.sidebar_collapsed = true;
    app.online = false;
    let mut second = app.fixture_snapshot_mut().projects[0].clone();
    second.id = ProjectId::new();
    let second_id = second.id;
    app.fixture_snapshot_mut().projects.push(second);
    let size = egui::vec2(760.0, 800.0);
    frame(&mut app, size, vec![]);
    let selector = rect(&app, "test-project-selector");
    frame(&mut app, size, click_events(selector.center()));
    let output = frame(&mut app, size, vec![]);
    assert!(crate::tests::frame_text(&output)
        .iter()
        .any(|text| text == crate::tr!("Projekteinstellungen …")));
    let rows = app
        .backend
        .context()
        .data(|d| d.get_temp::<[egui::Rect; 5]>(egui::Id::new("test-project-menu-rows")))
        .unwrap();
    frame(&mut app, size, click_events(rows[1].center()));
    assert!(
        app.dialog.is_none(),
        "Project actions remain disabled offline"
    );
    assert!(!egui::Popup::is_any_open(app.backend.context()));
    // Let egui retire the closed popup layer before clicking the sidebar again.
    frame(&mut app, size, vec![]);
    frame(&mut app, size, click_events(selector.center()));
    frame(&mut app, size, vec![]);
    assert!(egui::Popup::is_any_open(app.backend.context()));
    let (option, clip) = app
        .backend
        .context()
        .data(|d| {
            d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new((
                "test-project-picker-option",
                second_id,
            )))
        })
        .unwrap();
    assert!(clip.contains_rect(option));
    frame(&mut app, size, click_events(option.center()));
    assert_eq!(
        app.settings.project,
        Some(second_id),
        "Project switching remains available offline"
    );
}
