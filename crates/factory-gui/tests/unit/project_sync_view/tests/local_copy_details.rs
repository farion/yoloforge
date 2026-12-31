#[test]
fn comparison_belongs_to_the_current_factory_head_and_copy() {
    let state = wire::State {
        head: Some("head".into()),
        ..Default::default()
    };
    let mut comparison = wire::CommitComparison {
        head: "head".into(),
        distances: BTreeMap::from([
            (
                "copy".into(),
                wire::CommitDistance {
                    ahead: 0,
                    behind: 3,
                },
            ),
            (
                "fork".into(),
                wire::CommitDistance {
                    ahead: 2,
                    behind: 1,
                },
            ),
        ]),
        ..Default::default()
    };
    assert_eq!(
        distance_label(&state, Some("copy"), Some(&comparison)),
        crate::tr!("{count} Commits zurück", count = 3)
    );
    assert_eq!(
        distance_label(&state, Some("fork"), Some(&comparison)),
        crate::tr!("Abgezweigt: +{ahead} / −{behind}", ahead = 2, behind = 1)
    );
    assert_eq!(
        distance_label(&state, Some("head"), None),
        crate::tr!("Aktuell")
    );
    comparison.head = "old".into();
    assert_eq!(
        distance_label(&state, Some("copy"), Some(&comparison)),
        crate::tr!("Kein Git-Abstand vorhanden")
    );
}

#[test]
fn distance_status_describes_only_observed_work_and_concrete_errors() {
    let state = wire::State {
        head: Some("head".into()),
        ..Default::default()
    };
    let mut comparison = wire::CommitComparison {
        head: "head".into(),
        ..Default::default()
    };
    assert_eq!(
        distance_label(&state, Some("copy"), Some(&comparison)),
        crate::tr!("Kein Git-Abstand vorhanden")
    );
    comparison
        .observations
        .insert("copy".into(), wire::ObservationStatus::Pending);
    assert_eq!(
        distance_label(&state, Some("copy"), Some(&comparison)),
        crate::tr!("Kein Git-Abstand vorhanden")
    );
    comparison
        .observations
        .insert("copy".into(), wire::ObservationStatus::Running);
    assert_eq!(
        distance_label(&state, Some("copy"), Some(&comparison)),
        crate::tr!("Berechne Git-Abstand")
    );
    comparison
        .observations
        .insert("copy".into(), wire::ObservationStatus::Failed);
    comparison
        .errors
        .insert("copy".into(), "fatal: bad object copy".into());
    assert_eq!(
        distance_label(&state, Some("copy"), Some(&comparison)),
        "fatal: bad object copy"
    );
    comparison.head = "old".into();
    assert_eq!(
        distance_label(&state, Some("copy"), Some(&comparison)),
        crate::tr!("Kein Git-Abstand vorhanden")
    );
    assert_eq!(Status::Unknown.color(), MUTED);
    assert_eq!(Status::Retrying.color(), RED);
}

#[test]
fn local_copy_details_remove_only_the_selected_registration_after_confirmation() {
    for language in [
        crate::i18n::Language::German,
        crate::i18n::Language::English,
    ] {
        for (size, supported, online) in [
            (egui::vec2(820.0, 560.0), true, true),
            (egui::vec2(1440.0, 900.0), true, true),
            (egui::vec2(820.0, 560.0), false, true),
            (egui::vec2(820.0, 560.0), true, false),
        ] {
            let mut app = fixture();
            crate::i18n::set_language(language);
            let project = app.settings.project.unwrap();
            let old = RequestId::new();
            let current = RequestId::new();
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot
                .server_capabilities
                .push(wire::TARGETS_CAPABILITY.into());
            if supported {
                snapshot
                    .server_capabilities
                    .push(wire::REMOVE_TARGET_CAPABILITY.into());
            }
            app.sync_details = Details {
                project: Some(project),
                generation: app.backend.generation,
                boot: Some(app.snapshot.as_ref().unwrap().boot_id),
                targets: Some(wire::TargetPage {
                    entries: vec![
                        wire::LocalTarget {
                            error: None,
                            connected: None,
                            auto_submit_at_ms: None,
                            desktop: old,
                            name: "Old desktop".into(),
                            path: "/old/checkout".into(),
                            commit: Some("b".repeat(40)),
                            phase: wire::TargetPhase::Current,
                            seen_ms: 0,
                            operating_system: None,
                        },
                        wire::LocalTarget {
                            error: None,
                            connected: None,
                            auto_submit_at_ms: None,
                            desktop: current,
                            name: "Current desktop".into(),
                            path: "/current/checkout".into(),
                            commit: Some("a".repeat(40)),
                            phase: wire::TargetPhase::Current,
                            seen_ms: 0,
                            operating_system: Some("Linux".into()),
                        },
                    ],
                    next: None,
                    comparison: None,
                }),
                ..Default::default()
            };
            for _ in 0..3 {
                frame(&mut app, size, vec![]);
            }
            let ctx = app.backend.context().clone();
            let title = format!("Old desktop ({})", crate::tr!("OS nicht gemeldet"));
            let tile = ctx
                .data(|d| {
                    d.get_temp::<(egui::Rect, Color32)>(egui::Id::new((
                        "test-sync-tile",
                        title.as_str(),
                    )))
                })
                .unwrap()
                .0;
            frame(&mut app, size, crate::tests::click_events(tile.center()));
            let Some(crate::dialogs::Dialog::Form(form)) = &app.dialog else {
                panic!("Copy click must open details")
            };
            assert!(form.help.contains("/old/checkout"));
            assert_eq!(
                local_target_removal(&form.method, &form.path),
                Some((project, old))
            );
            assert!(
                app.settings.pending.is_empty(),
                "Opening details must not delete"
            );
            let modal = egui::Id::new(("factory-form", form.id));
            app.online = online;
            let detail_frame = |app: &mut App, events| {
                app.receive();
                ctx.run(crate::tests::frame_input(size, events), |ctx| {
                    app.draw_dialog(ctx)
                })
            };
            detail_frame(&mut app, vec![]);
            let (body,_) = ctx.data(|d| d.get_temp::<(egui::Rect,bool)>(
                modal.with("test-confirmation-body"))).unwrap_or_else(||
                    panic!("Missing details body: {language:?} {size:?} supported={supported} online={online} dialog={}",
                        app.dialog.is_some()));
            let confirm = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new("test-local-target-remove-confirm"))
                })
                .unwrap();
            assert!(body.bottom() <= confirm.top());
            assert!(
                confirm.top() - body.bottom() < 64.0,
                "Footer must follow content"
            );
            assert!(
                confirm.bottom() < size.y - 24.0,
                "Actions must fit the viewport"
            );
            detail_frame(&mut app, vec![]);
            let confirm = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new("test-local-target-remove-confirm"))
                })
                .unwrap();
            detail_frame(&mut app, crate::tests::click_events(confirm.center()));
            if !supported || !online {
                assert!(app.settings.pending.is_empty());
                continue;
            }
            assert_eq!(app.settings.pending.len(), 1);
            let request = app.settings.pending[0].clone();
            assert_eq!(
                local_target_removal(&request.method, &request.path),
                Some((project, old))
            );
            app.backend.emit_for_test(crate::backend::Event::Request(
                request.id,
                Ok(serde_json::Value::Null),
            ));
            detail_frame(&mut app, vec![]);
            let remaining = &app.sync_details.targets.as_ref().unwrap().entries;
            assert_eq!(
                remaining.iter().map(|t| t.desktop).collect::<Vec<_>>(),
                vec![current]
            );
            assert!(app.dialog.is_none());
        }
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn local_target_removal_path_requires_exact_project_and_desktop_ids() {
    let project = ProjectId::new();
    let desktop = RequestId::new();
    let path = format!("/v1/projects/{project}/local-targets/{desktop}");
    assert_eq!(
        local_target_removal("DELETE", &path),
        Some((project, desktop))
    );
    assert!(local_target_removal("GET", &path).is_none());
    for path in [
        format!("{path}/extra"),
        format!("/v1/projects/{project}/local-targets"),
        format!("/v1/projects/not-a-project/local-targets/{desktop}"),
        format!("/v1/projects/{project}/local-targets/not-a-desktop"),
    ] {
        assert!(local_target_removal("DELETE", &path).is_none());
    }
}

#[test]
fn factory_then_local_copy_then_runner_with_ip_and_normal_runner_click() {
    let size = egui::vec2(1250.0, 900.0);
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(wire::TARGETS_CAPABILITY.into());
    snapshot.runners[0].ip = Some("192.0.2.14".parse().unwrap());
    let runner = snapshot.runners[0].id;
    let desktop = RequestId::new();
    app.backend.desktop_id = Some(desktop);
    app.settings
        .local_copies
        .push(crate::persistence::LocalCopy {
            import_existing: false,
            server: app.server.clone(),
            project,
            path: "/my/checkout".into(),
        });
    app.local_copy_status.insert(
        project,
        wire::TargetReport {
            auto_submit_at_ms: None,
            name: "Laptop".into(),
            path: "/my/checkout".into(),
            commit: Some("b".repeat(40)),
            phase: wire::TargetPhase::Syncing,
        },
    );
    app.sync_details = Details {
        project: Some(project),
        generation: app.backend.generation,
        boot: Some(app.snapshot.as_ref().unwrap().boot_id),
        targets: Some(wire::TargetPage {
            entries: vec![wire::LocalTarget {
                error: None,
                connected: None,
                auto_submit_at_ms: None,
                desktop: RequestId::new(),
                name: "Other PC".into(),
                path: "/other/checkout".into(),
                commit: None,
                phase: wire::TargetPhase::Waiting,
                seen_ms: 0,
                operating_system: Some("Linux".into()),
            }],
            next: None,
            comparison: None,
        }),
        ..Default::default()
    };
    frame(&mut app, size, vec![]);
    let earlier = frame(&mut app, size, vec![]);
    let output = frame(&mut app, size, vec![]);
    let ctx = app.backend.context().clone();
    let tile = |title: &str| {
        ctx.data(|d| d.get_temp::<(egui::Rect, Color32)>(egui::Id::new(("test-sync-tile", title))))
            .unwrap()
    };
    let (factory, _) = tile(crate::tr!("Projektstand"));
    let (local, color) = tile(&format!(
        "Laptop ({})",
        factory_protocol::client_operating_system()
    ));
    let (other, _) = tile("Other PC (Linux)");
    let bounds = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-runner-row", runner))))
        .unwrap();
    assert_eq!(color, BLUE);
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
        if r.rect == local && r.fill == design::FLOW_TASK_FILL.lerp_to_gamma(BLUE, 0.19).gamma_multiply(0.8))));
    let heading = |title: &str| {
        assert!(shows(&output, title));
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-heading", title))))
            .unwrap()
    };
    let stack = [
        heading(crate::tr!("Factory")),
        factory,
        heading(crate::tr!("Lokale Kopien")),
        local,
        other,
        heading(crate::tr!("Runner")),
        bounds,
    ];
    for (index, pair) in stack.windows(2).enumerate() {
        let gap = pair[1].top() - pair[0].bottom();
        let expected = if index == 1 || index == 4 {
            design::SYNC_SECTION_GAP
        } else {
            design::SYNC_ITEM_GAP
        };
        assert!(
            (gap - expected).abs() < 1.0,
            "Expected gap {expected}, got {gap} between {pair:?}"
        );
    }
    assert!(shows(&output, "/my/checkout") && shows(&output, "192.0.2.14"));
    for (area, label, size) in [
        (stack[0], crate::tr!("Factory"), design::SYNC_HEADING_SIZE),
        (
            stack[2],
            crate::tr!("Lokale Kopien"),
            design::SYNC_HEADING_SIZE,
        ),
        (stack[5], crate::tr!("Runner"), design::SYNC_HEADING_SIZE),
        (
            factory,
            crate::tr!("Projektstand"),
            design::LIST_CARD_TITLE_SIZE,
        ),
        (factory, "aaaaaaaa…", design::LIST_CARD_DETAIL_SIZE),
        (
            factory,
            crate::tr!("Referenzstand"),
            design::LIST_CARD_DETAIL_SIZE,
        ),
        (local, "/my/checkout", design::LIST_CARD_DETAIL_SIZE),
        (bounds, "192.0.2.14", design::LIST_CARD_DETAIL_SIZE),
    ] {
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
            if area.contains(text.pos) && text.galley.job.text == label
                && text.galley.job.sections[0].format.font_id.size == size)),
            "{label} must use the shared list-card font size {size}"
        );
    }
    let gear_angle = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(text)
                    if local.contains(text.pos)
                        && text.galley.job.text == egui_phosphor::regular::GEAR_SIX =>
                {
                    Some(text.angle)
                }
                _ => None,
            })
            .unwrap()
    };
    assert_ne!(gear_angle(&earlier), gear_angle(&output));
    frame(&mut app, size, crate::tests::click_events(bounds.center()));
    assert!(matches!(
        app.dialog,
        Some(crate::dialogs::Dialog::RunnerDetails(_))
    ));
    app.dialog = None;
    frame(&mut app, size, vec![]);
    frame(&mut app, size, crate::tests::click_events(local.center()));
    assert!(
        matches!(app.dialog,Some(crate::dialogs::Dialog::LocalCopy {project:id,..}) if id==project)
    );
    assert!(app.settings.pending.is_empty());
}

#[test]
fn sync_tiles_fill_the_width_with_integrator_only_in_the_header() {
    for (size, target_confirmed) in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)]
        .into_iter()
        .flat_map(|size| [false, true].map(move |confirmed| (size, confirmed)))
    {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .server_capabilities
            .extend([
                wire::INTEGRATION_CAPABILITY.into(),
                wire::TARGETS_CAPABILITY.into(),
                wire::MAIN_DELIVERY_CAPABILITY.into(),
            ]);
        app.sync_details=Details {project:Some(project),generation:app.backend.generation,
            boot:Some(app.snapshot.as_ref().unwrap().boot_id),
            head:Some("a".repeat(40)),page:Some(wire::IntegrationPage {
                entries:vec![wire::Integration {
                    target_confirmed,delivery_reason:(!target_confirmed).then(||
                        "Die Arbeitskopie wird gerade abgeglichen. Der Zielbranch-Abgleich wird automatisch fortgesetzt.".into()),
                    sequence:1,source:"desktop/previous".into(),command:None,oid:"d".repeat(40),
                    status:wire::IntegrationStatus::Integrated,base:None,resolution:None,result:Some("d".repeat(40)),
                    merger_retry_available:false,working:false,blocker:None,
                }],next_before:Some(1),factory_git_path:None,factory_filesystem:Default::default(),runner_storage:Default::default(),
            }),..Default::default()};
        let mut output = frame(&mut app, size, vec![]);
        for _ in 0..2 {
            output = frame(&mut app, size, vec![]);
        }
        let ctx = app.backend.context();
        let (tile, color) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, Color32)>(egui::Id::new((
                    "test-sync-tile",
                    crate::tr!("Projektstand"),
                )))
            })
            .unwrap();
        let button = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-integrator")))
            .unwrap();
        let header = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-page-header")))
            .unwrap();
        assert!(
            header.contains_rect(button),
            "{header:?} must contain {button:?}"
        );
        assert!(
            button.center().x > header.center().x,
            "Integrator must be on the right"
        );
        assert!(
            button.bottom() < tile.top(),
            "Integrator must stay above the scrollable tiles"
        );
        assert_eq!(button.height(), design::ICON_BUTTON_SIZE);
        assert_eq!(button.width(), design::ICON_BUTTON_SIZE);
        let caption = egui_phosphor::regular::PLUGS_CONNECTED;
        assert_eq!(
            output
                .shapes
                .iter()
                .filter(|shape| matches!(&shape.shape, egui::Shape::Text(text)
            if text.galley.text() == caption
                && button.contains(text.pos)))
                .count(),
            1
        );
        assert!(!shows(&output, crate::tr!("Zum Integrator")));
        assert!(!shows(&output, crate::tr!("Integrator")));
        assert_eq!(occurrences(&output, crate::tr!("Integrator öffnen")), 0);
        assert!(!output.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t)
            if t.pos.y < tile.top() && t.pos.x >= tile.left() && t.galley.job.text == summary(&app).label())));
        assert_eq!(
            color, GREEN,
            "Personal checkout state must not change Factory status"
        );
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
            if r.rect == tile && r.fill == design::FLOW_TASK_FILL.gamma_multiply(0.8))),
            "Idle Sync tiles must use the shared 80% opacity background"
        );
        assert_eq!(
            occurrences(&output, crate::tr!("Zielbranch wird abgeglichen")),
            0
        );
        let width = ctx
            .data(|d| {
                d.get_temp::<f32>(egui::Id::new((
                    "test-sync-tile-width",
                    crate::tr!("Projektstand"),
                )))
            })
            .unwrap();
        assert!(
            (tile.width() - width).abs() < 1.0,
            "Tile must occupy the content width: {tile:?}, {width}"
        );
        assert_eq!(
            occurrences(&output, &"d".repeat(8)),
            0,
            "Local-copy commit history must not be rendered"
        );
        assert_eq!(occurrences(&output, crate::tr!("Ältere Integrationen")), 0);
        frame(&mut app, size, crate::tests::click_events(button.center()));
        assert!(app.active_tab > 0);
        assert!(app.tabs[app.active_tab - 1].merger);
        assert_eq!(app.tabs[app.active_tab - 1].project, project);
        app.active_tab = 0;
        frame(&mut app, size, vec![]);
        frame(&mut app, size, crate::tests::click_events(button.center()));
        assert_eq!(
            app.tabs
                .iter()
                .filter(|tab| tab.merger && tab.project == project)
                .count(),
            1
        );
    }
}
