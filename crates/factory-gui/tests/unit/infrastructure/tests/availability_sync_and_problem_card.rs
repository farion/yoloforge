#[test]
fn runner_card_separates_availability_sync_problems_and_measures_all_content() {
    for language in [
        crate::i18n::Language::German,
        crate::i18n::Language::English,
    ] {
        crate::i18n::set_language(language);
        let mut app = live_fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].opencode = OpenCodeStatus::Ready {
            version: "2.4.1".into(),
        };
        snapshot.runners[0].resources = Some(resource_sample());
        snapshot.runners[0].issues = vec![
            RunnerIssue {
                operation: "Historical statistics source".into(),
                message: "snapshot cannot be read ".repeat(20),
                retrying: Some(false),
            },
            RunnerIssue {
                operation: "Intent worktree cleanup".into(),
                message: "Factory request failed".into(),
                retrying: Some(true),
            },
        ];
        snapshot.runners[0].project_sync = Some(factory_protocol::project_sync::RunnerStatus {
            projects: 1,
            behind: 0,
            blocked: 0,
            syncing: false,
        });
        let node = workers(&app, None, false, now_ms()).columns[0].1.remove(0);
        assert_eq!(node.status, "Online");
        assert_eq!(node.color, GREEN);
        assert_eq!(node.sync.as_ref().unwrap().1, GREEN);
        assert_eq!(node.problems.len(), 2);
        assert_eq!(node.problems[0].1, RED);
        assert_eq!(node.problems[1].1, AMBER);
        let ctx = app.backend.context().clone();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| problem_tooltip(ui, &node));
        });
        let texts: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                node.icon.to_string(),
                node.title.clone(),
                crate::tr!("Probleme").into(),
                node.problems[0].0.clone(),
                node.problems[1].0.clone()
            ]
        );
        for width in [200.0, 280.0] {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let layout = card_layout(ui, &node, width);
                    assert_eq!(
                        layout.rows.iter().map(|row| row.key).collect::<Vec<_>>(),
                        [
                            "address",
                            "availability",
                            "version",
                            "runner-type",
                            "sync",
                            "problems",
                            "resources",
                            "host-resources"
                        ]
                    );
                    let mut bottom = 35.0;
                    for row in &layout.rows {
                        assert!(row.y > bottom);
                        assert!(row.galley.size().x <= width - 28.0 + 0.1);
                        bottom = row.y + row.galley.size().y;
                    }
                    assert!(layout.height > bottom);
                    assert_eq!(layout.rows[5].galley.text(), &crate::tr!("{} Probleme", 2));
                    assert_eq!(layout.rows[5].galley.rows.len(), 1);
                    assert!(!layout
                        .rows
                        .iter()
                        .any(|row| row.galley.text().contains("snapshot cannot be read")));
                    let resources = layout.rows[6].galley.text();
                    assert!(
                        resources.contains("CPU")
                            && resources.contains("RAM")
                            && !resources.contains("Host")
                    );
                    let host = layout.rows[7].galley.text();
                    assert!(host.starts_with("Host: CPU") && host.contains("RAM"));
                });
            });
        }
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn cleanup_action_is_visible_once_on_card_and_paths_stay_in_details() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0].issues = ["/first", "/second"]
        .map(|path| RunnerIssue {
            operation: "Intent-Bereinigung".into(),
            message: format!("Ignorierte Dateien verschieben: .factory-data/\n{path}"),
            retrying: Some(true),
        })
        .to_vec();
    let node = workers(&app, None, false, now_ms()).columns[0].1.remove(0);
    let ctx = app.backend.context().clone();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let layout = card_layout(ui, &node, 200.0);
            let actions = layout
                .rows
                .iter()
                .filter(|row| row.key == "cleanup")
                .map(|row| row.galley.text())
                .collect::<Vec<_>>();
            assert_eq!(
                actions,
                ["Intent-Bereinigung: Ignorierte Dateien verschieben: .factory-data/"]
            );
        });
    });
    for path in ["/first", "/second"] {
        assert!(node
            .problems
            .iter()
            .any(|(message, _)| message.ends_with(path)));
    }
}

#[test]
fn diagnostics_remain_visible_when_the_runner_disconnects_but_do_not_define_either_status() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0].issues = vec![RunnerIssue {
        operation: "Historical statistics source".into(),
        message: "snapshot cannot be read".into(),
        retrying: Some(false),
    }];
    snapshot.runners[0].project_sync = Some(factory_protocol::project_sync::RunnerStatus {
        projects: 1,
        behind: 0,
        blocked: 0,
        syncing: false,
    });
    for online in [true, false] {
        app.online = online;
        let node = workers(&app, None, false, now_ms()).columns[0].1.remove(0);
        assert_eq!(node.color, if online { GREEN } else { MUTED });
        assert_eq!(
            node.sync.as_ref().unwrap().1,
            if online { GREEN } else { MUTED }
        );
        assert!(
            node.problems
                .iter()
                .any(|(problem, _)| problem
                    == "Historical statistics source: snapshot cannot be read")
        );
    }
}
