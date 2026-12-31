#[test]
fn project_settings_keep_general_and_limit_drafts_without_runner_mapping() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let project = app.settings.project.unwrap();
    let title = crate::tr!("Projekteinstellungen - {}", app.project().unwrap().name);
    let mut dialog = Dialog::project_settings(project);
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for section in [ProjectSection::General, ProjectSection::Limits] {
            if let Dialog::ProjectSettings(settings) = &mut dialog {
                settings.selected = section;
            }
            for frame in 0..5 {
                let output = ctx.run(frame_input(size, vec![]), |ctx| {
                    dialog.show(ctx, &mut app);
                });
                let text = frame_text(&output);
                if frame == 4 {
                    assert!(text.contains(&title), "{text:?}");
                    assert!(
                        !text
                            .iter()
                            .any(|label| label == crate::tr!("Runner-Zuordnung")),
                        "{text:?}"
                    );
                    // In Allgemein the existing name is still painted inside its text field.
                    let name_count = text
                        .iter()
                        .filter(|item| *item == &app.project().unwrap().name)
                        .count();
                    assert!(
                        name_count <= usize::from(section == ProjectSection::General),
                        "{text:?}"
                    );
                    assert!(!text
                        .iter()
                        .any(|item| item == "Einrichtung" || item == "Modell und Ausführung"));
                }
            }
            let rect = ctx
                .memory(|m| m.area_rect(egui::Id::new(("factory-project-settings", Some(project)))))
                .unwrap();
            assert!(
                rect.left() >= 30.0
                    && rect.top() >= 30.0
                    && rect.right() <= size.x - 30.0
                    && rect.bottom() <= size.y - 30.0,
                "{size:?}: {rect:?} {:?}",
                ctx.data_mut(
                    |data| data.get_temp::<(f32, egui::Rect, egui::Rect)>(egui::Id::new(
                        "test-settings-geometry"
                    ))
                )
            );
            if let Dialog::ProjectSettings(settings) = &mut dialog {
                if let Dialog::Form(form) = settings
                    .panes
                    .get_mut(&section)
                    .unwrap()
                    .last_mut()
                    .unwrap()
                {
                    match section {
                        ProjectSection::General => form.body["name"] = json!("Mein Projekt"),
                        _ => form.body["max_sessions"] = json!(3),
                    }
                }
            }
        }
    }
    dialog.persist_drafts(&mut app);
    assert!(app.settings.form_drafts.iter().any(|d| d.path
        == format!("/v1/projects/{project}/session-limit")
        && d.body["max_sessions"] == 3));
    assert!(app
        .settings
        .form_drafts
        .iter()
        .any(|d| d.path == format!("/v1/projects/{project}")
            && d.body["name"] == "Mein Projekt"
            && d.body.get("runner_mapping").is_none()));
    assert!(!app
        .settings
        .form_drafts
        .iter()
        .any(|d| d.path == format!("/v1/projects/{project}")
            && d.body.get("runner_mapping").is_some()));
    let mut restored = Dialog::project_settings(project);
    if let Dialog::ProjectSettings(settings) = &mut restored {
        settings.selected = ProjectSection::Limits;
    }
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        restored.show(ctx, &mut app);
    });
    if let Dialog::ProjectSettings(settings) = restored {
        if let Dialog::Form(form) = settings.panes[&ProjectSection::Limits].last().unwrap() {
            assert_eq!(form.body["max_sessions"], 3);
        }
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn internet_globe_marks_public_or_tunnel_connections_in_details_but_not_overview() {
    let mut app = fixture();
    app.settings.page = Page::Overview;
    app.server = "http://127.0.0.1:17432".into();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::ConnectionInfo;
    let input = || frame_input(egui::vec2(1360.0, 900.0), vec![]);
    for (peer, tunnel, online, expected) in [
        (Some("8.8.8.8"), None, true, true),
        (Some("2001:4860::8844"), None, true, true),
        (Some("::ffff:192.168.1.1"), None, true, false),
        (Some("100.64.0.1"), None, true, false),
        (Some("127.0.0.1"), None, true, false),
        (
            Some("127.0.0.1"),
            Some("http://127.0.0.1:17432"),
            true,
            true,
        ),
        (
            Some("127.0.0.1"),
            Some("http://127.0.0.1:17433"),
            true,
            false,
        ),
        (
            Some("127.0.0.1"),
            Some("http://127.0.0.1:17432"),
            false,
            false,
        ),
        (Some("8.8.8.8"), None, false, false),
        (None, None, true, false),
    ] {
        app.server_peer = peer.map(|ip| ip.parse().unwrap());
        app.internet_tunnel_endpoint = tunnel.map(str::to_owned);
        app.online = online;
        let overview = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let mut details = egui::FullOutput::default();
        for _ in 0..3 {
            details = ctx.run(input(), |ctx| {
                dialog.show(ctx, &mut app);
            });
        }
        for (output, expected) in [(overview, false), (details, expected)] {
            let text = frame_text(&output);
            assert_eq!(
                text.iter()
                    .any(|v| v == crate::connection_info::INTERNET_ICON),
                expected,
                "{peer:?}, {tunnel:?}, online={online}",
            );
        }
    }
}

#[test]
fn disconnected_connection_overview_uses_only_onboarding_tiles() {
    let mut app = fixture();
    app.online = false;
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::ConnectionInfo;
    for _ in 0..3 {
        let _ = ctx.run(frame_input(egui::vec2(1360.0, 900.0), vec![]), |ctx| {
            dialog.show(ctx, &mut app);
        });
    }
    let output = ctx.run(frame_input(egui::vec2(1360.0, 900.0), vec![]), |ctx| {
        dialog.show(ctx, &mut app);
    });
    let text = frame_text(&output);
    for expected in [
        "Willkommen bei YoloForge",
        "Lokale Factory starten",
        "Mit laufender Factory verbinden",
    ] {
        assert!(text.iter().any(|v| v == expected), "{expected}: {text:?}");
    }
    assert!(!text
        .iter()
        .any(|v| v.contains("OpenCode") || v.contains("Präsenz")));
    assert!(!text
        .iter()
        .any(|v| v == "Verbinden…" || v == "Lokale Factory" || v == "Dieser Desktop"));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn factory_settings_sections_have_equal_width_and_do_not_submit_requests() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.set_page(Page::Settings);
    app.factory_settings = Some(crate::project_settings::ProjectSettings::factory());
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for section in ProjectSection::FACTORY {
            if let Some(settings) = &mut app.factory_settings {
                settings.selected = section;
                assert!(settings.project.is_none());
            }
            for _ in 0..4 {
                let _ = ctx.run(frame_input(size, vec![]), |ctx| {
                    app.draw_shell(ctx);
                    if let Some(mut dialog) = app.dialog.take() {
                        if !dialog.show(ctx, &mut app) {
                            app.dialog = Some(dialog);
                        }
                    }
                });
            }
            assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
            let (_, nav, pane) = ctx
                .data_mut(|d| {
                    d.get_temp::<(f32, egui::Rect, egui::Rect)>(egui::Id::new(
                        "test-settings-geometry",
                    ))
                })
                .unwrap();
            assert!(nav.left() >= 32.0 && pane.left() > nav.right());
            assert!(pane.right() <= size.x, "{section:?}: {nav:?} {pane:?}");
            let rows: Vec<egui::Rect> = ProjectSection::FACTORY
                .iter()
                .map(|s| {
                    ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-project-section", s.title()))))
                        .unwrap()
                })
                .collect();
            for row in &rows {
                assert!((row.width() - rows[0].width()).abs() < 1.0);
                assert_eq!(row.height(), crate::design::LIST_ROW_HEIGHT);
            }
            assert!(app.settings.pending.is_empty());
        }
    }
}

#[test]
fn managed_factory_offers_setup_upfront_and_retains_new_task_model_override() {
    use factory_protocol::models::ModelSelection;
    let mut app = fixture();
    crate::model_settings::seed(&mut app, false);
    app.new_task();
    assert!(matches!(app.dialog, Some(Dialog::ModelSetupRequired)));
    assert!(app.factory_settings.is_none());
    assert!(app.settings.pending.is_empty());
    crate::model_settings::seed(&mut app, true);
    app.new_task();
    let Some(Dialog::Task(mut task)) = app.dialog.take() else {
        panic!("expected task");
    };
    assert!(
        task.draft.implementer.is_none(),
        "new tasks inherit Default"
    );
    let model = ModelSelection {
        access_id: "factory-test".into(),
        model_id: "demo".into(),
    };
    task.draft.implementer = Some(model.clone());
    task.persist(&mut app);
    app.new_task();
    let Some(Dialog::Task(task)) = &app.dialog else {
        panic!("expected restored task");
    };
    assert_eq!(task.draft.implementer, Some(model));
}

#[test]
fn empty_factory_has_one_primary_project_action_and_disables_all_project_navigation() {
    for default_model in [true, false] {
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .projects
            .clear();
        app.settings.project = None;
        app.settings.cached_projects.clear();
        app.access = Some(AccessView {
            role: DeviceRole::Admin,
            device_id: None,
            runner_id: None,
        });
        crate::model_settings::seed(&mut app, default_model);
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| shell_frame(app, egui::vec2(1100.0, 800.0), events);
        let _ = render(&mut app, vec![]);
        let output = render(&mut app, vec![]);
        let text = frame_text(&output);
        assert!(text.iter().any(|text| text == "Noch kein Projekt angelegt"));
        assert_eq!(
            text.iter()
                .filter(|text| text.as_str() == "Projekt anlegen")
                .count(),
            1
        );
        assert!(!text
            .iter()
            .any(|text| text == "Projekt auswählen" || text == "Projekt anlegen …"));
        assert!(ctx
            .data_mut(|data| data
                .get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls")))
            .is_none());
        for page in [
            Page::Sessions,
            Page::Tasks,
            Page::Overview,
            Page::Releases,
            Page::ProjectActivity,
            Page::Synchronization,
        ] {
            let enabled = ctx
                .data_mut(|data| {
                    data.get_temp::<bool>(egui::Id::new(("test-project-navigation-enabled", page)))
                })
                .unwrap();
            assert!(!enabled, "{page:?}");
            let row: egui::Rect = ctx
                .data_mut(|data| data.get_temp(egui::Id::new(("test-project-navigation", page))))
                .unwrap();
            let before = app.page();
            let _ = render(&mut app, click_events(row.center()));
            assert_eq!(app.page(), before);
        }
        let (create, enabled): (egui::Rect, bool) = ctx
            .data_mut(|data| data.get_temp(egui::Id::new("test-create-first-project")))
            .unwrap();
        assert!(enabled);
        let _ = render(&mut app, click_events(create.center()));
        if default_model {
            assert!(
                matches!(app.dialog, Some(Dialog::Form(ref form)) if form.path == "/v1/projects")
            );
        } else {
            assert!(matches!(app.dialog, Some(Dialog::ModelSetupRequired)));
        }
    }
}

#[test]
fn connection_without_default_starts_the_provider_wizard_without_opening_settings() {
    let mut app = fixture();
    app.online = true;
    app.access = Some(AccessView {
        role: DeviceRole::Admin,
        device_id: None,
        runner_id: None,
    });
    crate::model_settings::seed(&mut app, false);
    crate::model_settings::tick(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::ModelSetupRequired)));
    let ctx = app.backend.context().clone();
    let mut dialog = app.dialog.take().unwrap();
    let draw = |app: &mut App, dialog: &mut Dialog, events| {
        ctx.run(frame_input(egui::vec2(900.0, 1050.0), events), |ctx| {
            dialog.show(ctx, app);
        })
    };
    let _ = draw(&mut app, &mut dialog, vec![]);
    let text = frame_text(&draw(&mut app, &mut dialog, vec![]));
    assert!(text
        .iter()
        .any(|s| s == "Schritt 1: Modellprovider hinzufügen"));
    assert!(!text
        .iter()
        .any(|s| s == "Später" || s == "Zu den Model Providern"));
    assert!(app.factory_settings.is_none());
    let (button, enabled): (egui::Rect, bool) = ctx
        .data_mut(|data| data.get_temp(egui::Id::new("test-model-setup-next")))
        .unwrap();
    assert!(enabled);
    let modal: egui::Rect = ctx
        .data_mut(|data| data.get_temp(egui::Id::new("test-model-setup-rect")))
        .unwrap();
    assert!(modal.height() < 440.0, "{modal:?}");
    assert!(
        modal.bottom() - button.bottom() < 40.0,
        "{modal:?} {button:?}"
    );
    let pos = button.center();
    let _ = draw(
        &mut app,
        &mut dialog,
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
    assert!(app.factory_settings.is_none());
    assert_ne!(app.page(), Page::Settings);
    assert!(ctx
        .memory(|memory| memory.area_rect(egui::Id::new("name-model-access")))
        .is_some());
    crate::model_settings::tick(&mut app);
    assert!(
        app.dialog.is_none(),
        "don't repeat the reminder for the same connection"
    );
}
