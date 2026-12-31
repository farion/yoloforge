#[test]
fn agents_menu_counter_renders_in_both_sidebar_modes_and_clears_stale_totals() {
    use factory_protocol::desktop_reads::NavigationCounts;

    for collapsed in [false, true] {
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .server_capabilities
            .push(factory_protocol::desktop_reads::CAPABILITY.into());
        app.settings.page = Page::Overview;
        app.settings.sidebar_collapsed = collapsed;
        let project = app.settings.project.unwrap();
        let ctx = app.backend.context().clone();
        let counts = NavigationCounts {
            project_id: project,
            working_agents: Some(7),
            activity_working: 9,
            ..Default::default()
        };
        for (online, navigation, expected) in [
            (true, Some(counts.clone()), Some(7)),
            (
                true,
                Some(NavigationCounts {
                    working_agents: Some(0),
                    ..counts.clone()
                }),
                None,
            ),
            (true, Some(counts.clone()), Some(7)),
            (false, Some(counts.clone()), None),
            (
                true,
                Some(NavigationCounts {
                    project_id: ProjectId::new(),
                    ..counts.clone()
                }),
                None,
            ),
            (true, None, None),
        ] {
            app.online = online;
            app.navigation_counts = navigation;
            let mut output = None;
            for _ in 0..3 {
                output = Some(shell_frame(&mut app, egui::vec2(1360.0, 1200.0), vec![]));
            }
            let row = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new((
                        "test-project-navigation",
                        Page::ProjectActivity,
                    )))
                })
                .unwrap();
            let numbers: Vec<_> = output
                .unwrap()
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if row.contains_rect(text.visual_bounding_rect()) => {
                        text.galley.text().parse::<usize>().ok()
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                numbers,
                expected.into_iter().collect::<Vec<_>>(),
                "collapsed={collapsed}, online={online}"
            );
        }
    }
}
