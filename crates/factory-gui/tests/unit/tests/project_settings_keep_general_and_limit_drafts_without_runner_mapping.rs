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
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        dialog.show(ctx, &mut app);
                    },
                );
                let mut text = Vec::new();
                for shape in &output.shapes {
                    shape_text(&shape.shape, &mut text);
                }
                if frame == 4 {
                    assert!(text.contains(&title), "{text:?}");
                    assert!(!text.iter().any(|label| label == crate::tr!("Runner-Zuordnung")), "{text:?}");
                    // In Allgemein the existing name is still painted inside its text field.
                    let name_count = text.iter().filter(|item| *item == &app.project().unwrap().name).count();
                    assert!(name_count <= usize::from(section == ProjectSection::General), "{text:?}");
                    assert!(!text.iter().any(|item| item == "Einrichtung" || item == "Modell und Ausführung"));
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
    assert!(app
        .settings
        .form_drafts
        .iter()
        .any(|d| d.path == format!("/v1/projects/{project}/session-limit") && d.body["max_sessions"] == 3));
    assert!(app
        .settings
        .form_drafts
        .iter()
        .any(|d| d.path == format!("/v1/projects/{project}") && d.body["name"] == "Mein Projekt" && d.body.get("runner_mapping").is_none()));
    assert!(!app.settings.form_drafts.iter().any(|d| d.path == format!("/v1/projects/{project}")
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
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        ..Default::default()
    };
    for (peer, tunnel, online, expected) in [
        (Some("8.8.8.8"), None, true, true),
        (Some("2001:4860::8844"), None, true, true),
        (Some("::ffff:192.168.1.1"), None, true, false),
        (Some("100.64.0.1"), None, true, false),
        (Some("127.0.0.1"), None, true, false),
        (Some("127.0.0.1"), Some("http://127.0.0.1:17432"), true, true),
        (Some("127.0.0.1"), Some("http://127.0.0.1:17433"), true, false),
        (Some("127.0.0.1"), Some("http://127.0.0.1:17432"), false, false),
        (Some("8.8.8.8"), None, false, false),
        (None, None, true, false),
    ] {
        app.server_peer = peer.map(|ip| ip.parse().unwrap());
        app.internet_tunnel_endpoint = tunnel.map(str::to_owned);
        app.online = online;
        let overview = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let mut details = egui::FullOutput::default();
        for _ in 0..3 {
            details = ctx.run(input(), |ctx| { dialog.show(ctx, &mut app); });
        }
        for (output, expected) in [(overview, false), (details, expected)] {
            let mut text = vec![];
            for shape in &output.shapes {
                shape_text(&shape.shape, &mut text);
            }
            assert_eq!(
                text.iter().any(|v| v == crate::connection_info::INTERNET_ICON),
                expected, "{peer:?}, {tunnel:?}, online={online}",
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
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        );
    }
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1360.0, 900.0),
            )),
            ..Default::default()
        },
        |ctx| {
            dialog.show(ctx, &mut app);
        },
    );
    let mut text = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    for expected in [
        "Willkommen bei YoloForge",
        "Lokale Factory starten",
        "Mit laufender Factory verbinden",
    ] {
        assert!(text.iter().any(|v| v == expected), "{expected}: {text:?}");
    }
    assert!(!text.iter().any(|v| v.contains("OpenCode") || v.contains("Präsenz")));
    assert!(!text.iter().any(|v| v == "Verbinden…" || v == "Lokale Factory" || v == "Dieser Desktop"));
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
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        app.draw_shell(ctx);
                        if let Some(mut dialog) = app.dialog.take() {
                            if !dialog.show(ctx, &mut app) {
                                app.dialog = Some(dialog);
                            }
                        }
                    },
                );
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
    let Some(Dialog::Task(mut task)) = app.dialog.take() else { panic!("expected task"); };
    assert!(task.draft.implementer.is_none(), "new tasks inherit Default");
    let model = ModelSelection { access_id: "factory-test".into(), model_id: "demo".into() };
    task.draft.implementer = Some(model.clone());
    task.persist(&mut app);
    app.new_task();
    let Some(Dialog::Task(task)) = &app.dialog else { panic!("expected restored task"); };
    assert_eq!(task.draft.implementer, Some(model));
}

#[test]
fn empty_factory_has_one_primary_project_action_and_disables_all_project_navigation() {
    for default_model in [true, false] {
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.clear();
        app.settings.project = None;
        app.settings.cached_projects.clear();
        app.access = Some(AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        crate::model_settings::seed(&mut app, default_model);
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = render(&mut app, vec![]);
        let output = render(&mut app, vec![]);
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|text| text == "Noch kein Projekt angelegt"));
        assert_eq!(text.iter().filter(|text| text.as_str() == "Projekt anlegen").count(), 1);
        assert!(!text.iter().any(|text| text == "Projekt auswählen" || text == "Projekt anlegen …"));
        assert!(ctx.data_mut(|data| data.get_temp::<(egui::Rect, egui::Rect)>(
            egui::Id::new("test-project-controls"))).is_none());
        for page in [Page::Sessions, Page::Tasks, Page::Overview, Page::Releases, Page::ProjectActivity, Page::Synchronization] {
            let enabled = ctx.data_mut(|data| data.get_temp::<bool>(
                egui::Id::new(("test-project-navigation-enabled", page)))).unwrap();
            assert!(!enabled, "{page:?}");
            let row: egui::Rect = ctx.data_mut(|data| data.get_temp(
                egui::Id::new(("test-project-navigation", page)))).unwrap();
            let before = app.page();
            let _ = render(&mut app, click_events(row.center()));
            assert_eq!(app.page(), before);
        }
        let (create, enabled): (egui::Rect, bool) = ctx.data_mut(|data| data.get_temp(
            egui::Id::new("test-create-first-project"))).unwrap();
        assert!(enabled);
        let _ = render(&mut app, click_events(create.center()));
        if default_model {
            assert!(matches!(app.dialog, Some(Dialog::Form(ref form)) if form.path == "/v1/projects"));
        } else {
            assert!(matches!(app.dialog, Some(Dialog::ModelSetupRequired)));
        }
    }
}

#[test]
fn connection_without_default_starts_the_provider_wizard_without_opening_settings() {
    let mut app = fixture();
    app.online = true;
    app.access = Some(AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
    crate::model_settings::seed(&mut app, false);
    crate::model_settings::tick(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::ModelSetupRequired)));
    let ctx = app.backend.context().clone();
    let mut dialog = app.dialog.take().unwrap();
    let draw = |app: &mut App, dialog: &mut Dialog, events| {
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 1050.0))),
            events,
            ..Default::default()
        }, |ctx| { dialog.show(ctx, app); })
    };
    let _ = draw(&mut app, &mut dialog, vec![]);
    let mut text = vec![];
    for shape in draw(&mut app, &mut dialog, vec![]).shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(text.iter().any(|s| s == "Schritt 1: Modellprovider hinzufügen"));
    assert!(!text.iter().any(|s| s == "Später" || s == "Zu den Model Providern"));
    assert!(app.factory_settings.is_none());
    let (button, enabled): (egui::Rect, bool) = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-model-setup-next"))).unwrap();
    assert!(enabled);
    let modal: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-model-setup-rect"))).unwrap();
    assert!(modal.height() < 440.0, "{modal:?}");
    assert!(modal.bottom() - button.bottom() < 40.0, "{modal:?} {button:?}");
    let pos = button.center();
    let _ = draw(&mut app, &mut dialog, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    assert!(app.factory_settings.is_none());
    assert_ne!(app.page(), Page::Settings);
    assert!(ctx.memory(|memory| memory.area_rect(egui::Id::new("name-model-access"))).is_some());
    crate::model_settings::tick(&mut app);
    assert!(app.dialog.is_none(), "don't repeat the reminder for the same connection");
}

#[test]
fn project_pause_submits_directly_and_waits_for_confirmed_state() {
    let mut app = fixture();
    app.online = true;
    let mut project = app.project().unwrap().clone();
    app.toggle_project_pause(&project);
    app.toggle_project_pause(&project);
    assert!(app.dialog.is_none());
    assert_eq!(app.settings.pending.len(), 1);
    let request = &app.settings.pending[0];
    assert_eq!(request.path, format!("/v1/projects/{}/pause", project.id));
    assert_eq!(request.body["paused"], true);
    assert!(!app.project().unwrap().paused);
    let id = request.id;
    project.paused = true;
    project.revision.0 += 1;
    app.backend.emit_for_test(crate::backend::Event::Request(id, Ok(json!(project))));
    app.receive();
    assert!(app.project().unwrap().paused);
    assert!(app.settings.pending.is_empty());
    app.toggle_project_pause(&project);
    assert_eq!(app.settings.pending[0].body["paused"], false);
    assert!(app.dialog.is_none());
}

#[test]
fn devices_show_only_active_accesses_and_revoke_without_raw_management_forms() {
    use crate::project_settings::{ProjectSection, ProjectSettings};
    let mut app = fixture();
    app.online = true;
    let desktop = Device {
        id: DeviceId::new(), name: "Mein Desktop".into(), role: DeviceRole::Admin,
        runner_id: None, revoked: false, created_unix_ms: 1,
    };
    let mut runner = Device {
        id: DeviceId::new(), name: "Lokaler Test-Runner".into(), role: DeviceRole::Runner,
        runner_id: Some(RunnerId::new()), revoked: false, created_unix_ms: 2,
    };
    let old = Device {
        id: DeviceId::new(), name: "Bereits entfernter Zugang".into(), role: DeviceRole::Operator,
        runner_id: None, revoked: true, created_unix_ms: 0,
    };
    app.access = Some(AccessView { role: DeviceRole::Admin, device_id: Some(desktop.id), runner_id: None });
    let read = 900;
    app.responses.insert(read, Ok(json!([desktop, runner, old])));
    let mut settings = ProjectSettings::factory();
    settings.selected = ProjectSection::Devices;
    settings.panes.insert(ProjectSection::Devices, vec![Dialog::Read {
        title: "Geräte und Zugänge".into(), request: read, path: "/v1/devices".into(),
    }]);
    app.factory_settings = Some(settings);
    let mut dialog = Dialog::FactorySettings;
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| { assert!(!dialog.show(ctx, app)); });
    for _ in 0..3 { let _ = render(&mut dialog, &mut app, vec![]); }
    let output = render(&mut dialog, &mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|t| t == "Mein Desktop"));
    assert!(text.iter().any(|t| t == "Dieser Desktop"));
    assert!(text.iter().any(|t| t == "Lokaler Test-Runner"));
    assert_eq!(text.iter().filter(|t| t.as_str() == ProjectSection::Devices.title()).count(), 2,
        "Devices needs both a sidebar entry and a heading above its list");
    assert!(!text.iter().any(|t| t.contains("Bereits entfernter Zugang") || t.contains(&runner.id.to_string()) || t == "Exportieren …"));
    app.access.as_mut().unwrap().device_id = None;
    let mut shared_access_text = vec![];
    for shape in render(&mut dialog, &mut app, vec![]).shapes {
        shape_text(&shape.shape, &mut shared_access_text);
    }
    assert!(!shared_access_text.iter().any(|t| [
        crate::tr!("Vollständige Daten"), crate::tr!("Aktualisieren"),
        crate::tr!("Dieser Desktop: gemeinsamer Factory-Zugang, nicht einzeln widerrufbar."),
    ].contains(&t.as_str())));
    app.access.as_mut().unwrap().device_id = Some(desktop.id);
    let revoke: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-device-revoke", runner.id)))).unwrap();
    let click = |dialog: &mut Dialog, app: &mut App, pos| {
        let _ = render(dialog, app, vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]);
        render(dialog, app, vec![])
    };
    let output = click(&mut dialog, &mut app, revoke.center());
    assert!(app.settings.pending.is_empty(), "Revocation requires explicit confirmation");
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|t| t.contains("Vollständige Anfragedaten") || t == "null"));
    let confirm: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-device-revoke-confirm"))).unwrap();
    let _ = click(&mut dialog, &mut app, confirm.center());
    assert_eq!(app.settings.pending.len(), 1);
    let request = app.settings.pending[0].clone();
    assert_eq!(request.path, format!("/v1/devices/{}/revoke", runner.id));
    runner.revoked = true;
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(runner))));
    app.receive();
    for _ in 0..3 { let _ = render(&mut dialog, &mut app, vec![]); }
    let output = render(&mut dialog, &mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|t| t == "Lokaler Test-Runner"));
    assert!(text.iter().any(|t| t == "Mein Desktop"));
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.notices.last().unwrap().0, "Gerätezugang widerrufen.");
}

#[test]
fn project_delete_only_asks_for_name_and_closes_with_a_toast_after_confirmation() {
    let mut app = fixture();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.clear();
    let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
    let mut dialog = Dialog::form(
        crate::tr!("Projekt löschen"), "Projekt entfernen.", "DELETE",
        format!("/v1/projects/{}", project.id),
        json!(DeleteProject { request_id: RequestId::new(), expected_revision: project.revision, confirm_name: String::new() }),
    );
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| {
        let mut closed = false;
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            events, ..Default::default()
        }, |ctx| { closed = dialog.show(ctx, app); });
        (output, closed)
    };
    for _ in 0..3 { let _ = render(&mut dialog, &mut app, vec![]); }
    let (output, closed) = render(&mut dialog, &mut app, vec![]);
    assert!(!closed);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == crate::tr!("Projektname zur Bestätigung")));
    assert!(!text.iter().any(|text| text.contains("Serverrevision") || text.contains("Anfragedaten") || text == crate::tr!("Schließen")));
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm"))).unwrap();
    let right: f32 = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-right"))).unwrap();
    assert!((button.right() - right).abs() < 1.0, "Delete action must align with the content's right edge");
    let _ = render(&mut dialog, &mut app, click_events(button.center()));
    assert!(app.settings.pending.is_empty(), "The full project name is required");
    let Dialog::Form(form) = &mut dialog else { unreachable!() };
    form.body["confirm_name"] = json!(project.name);
    let _ = render(&mut dialog, &mut app, vec![]);
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm"))).unwrap();
    let (_, closed) = render(&mut dialog, &mut app, click_events(button.center()));
    assert!(!closed, "Do not close before the server confirms deletion");
    let request = app.settings.pending.last().unwrap().clone();
    assert_eq!(request.body["expected_revision"], json!(project.revision));
    assert_eq!(request.body["confirm_name"], json!(project.name));
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Err(crate::backend::Failure {
        message: "HTTP technical diagnostic".into(), uncertain: false,
    })));
    app.receive();
    let (output, closed) = render(&mut dialog, &mut app, vec![]);
    assert!(!closed, "A rejected deletion must keep the confirmation draft");
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|text| text.contains("HTTP technical diagnostic")));
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Projekt konnte nicht gelöscht werden. Bitte den aktuellen Projektstand prüfen."));
    let Dialog::Form(form) = &dialog else { unreachable!() };
    assert_eq!(form.body["confirm_name"], json!(project.name));
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm"))).unwrap();
    let _ = render(&mut dialog, &mut app, click_events(button.center()));
    let retry = app.settings.pending.last().unwrap().clone();
    assert_ne!(retry.body["request_id"], request.body["request_id"]);
    project.deleted = true;
    project.revision.0 += 1;
    app.backend.emit_for_test(crate::backend::Event::Request(retry.id, Ok(json!(project))));
    app.receive();
    assert!(render(&mut dialog, &mut app, vec![]).1);
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Projekt gelöscht."));
    assert!(app.settings.pending.is_empty());
    assert!(!app.snapshot.as_ref().unwrap().projects.iter().any(|current| current.id == project.id));
}

#[test]
fn settings_menu_and_copy_use_normal_body_size_and_sidebar_hover_style() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                app.draw_shell(ctx);
                if let Some(mut dialog) = app.dialog.take() {
                    if !dialog.show(ctx, app) { app.dialog = Some(dialog); }
                }
            },
        )
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let title = crate::tr!("Factory-Einstellungen");
    let count_title = |output: &egui::FullOutput| {
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        text.iter().filter(|label| label.as_str() == title).count()
    };
    let background_titles = count_title(&draw(&mut app, vec![]));
    assert_eq!(background_titles, 0, "The shell uses an icon-only Settings button");
    app.set_page(Page::Settings);
    for _ in 0..4 { let _ = draw(&mut app, vec![]); }
    let row = ctx
        .data_mut(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new((
                "test-project-section",
                ProjectSection::Devices.title(),
            )))
        })
        .unwrap();
    let _ = draw(&mut app, vec![egui::Event::PointerMoved(row.center())]);
    let output = draw(&mut app, vec![]);
    fn collect(
        shape: &egui::epaint::Shape,
        fonts: &mut Vec<f32>,
        hover: &mut bool,
        row: egui::Rect,
    ) {
        match shape {
            egui::epaint::Shape::Text(t)
                if (t.pos.x < row.right()
                    && ProjectSection::FACTORY
                        .iter()
                        .any(|s| s.title() == t.galley.job.text))
                    =>
            {
                fonts.extend(t.galley.job.sections.iter().map(|s| s.format.font_id.size));
            }
            egui::epaint::Shape::Rect(r)
                if r.rect == row && r.fill.r() >= 50 && r.fill.g() >= 60 && r.fill.b() >= 75 =>
            {
                *hover = true
            }
            egui::epaint::Shape::Vec(shapes) => {
                for s in shapes {
                    collect(s, fonts, hover, row);
                }
            }
            _ => {}
        }
    }
    let mut fonts = vec![];
    let mut hover = false;
    for shape in &output.shapes {
        collect(&shape.shape, &mut fonts, &mut hover, row);
    }
    assert!(fonts.len() >= ProjectSection::FACTORY.len());
    assert!(fonts.iter().all(|size| *size == 16.0), "{fonts:?}");
    let mut text = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert_eq!(
        text.iter().filter(|t| t.as_str() == ProjectSection::Devices.title()).count(),
        1,
        "Section name belongs in the sidebar only"
    );
    // The Settings title belongs only to the dialog's shared header.
    let modal = ctx.memory(|m| m.area_rect(egui::Id::new("factory-settings-dialog"))).unwrap();
    assert_eq!(
        output.shapes.iter().filter(|shape| matches!(&shape.shape,
            egui::Shape::Text(t) if modal.contains(t.pos) && t.galley.job.text == crate::tr!("Factory-Einstellungen")))
            .count(),
        1,
        "Settings dialog needs one shared header"
    );
    assert!(
        hover,
        "Settings must retain the sidebar hover color through the modal fade-in"
    );
}

#[test]
fn sidebar_settings_open_a_trimmed_dialog_and_keep_navigation_when_reopened() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                app.draw_shell(ctx);
                if let Some(mut dialog) = app.dialog.take() {
                    if !dialog.show(ctx, app) { app.dialog = Some(dialog); }
                }
            },
        )
    };
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let nav = |page| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-factory-navigation", page)))).unwrap();
    let row = ctx.data(|d| d.get_temp::<egui::Rect>(
        egui::Id::new(("test-icon-button", Page::Settings.title())))).unwrap();
    let infrastructure = nav(Page::Infrastructure);
    assert!(infrastructure.bottom() < nav(Page::Diagnostics).top());
    assert!(nav(Page::Diagnostics).bottom() < row.top());
    assert_eq!(row.left(), infrastructure.left());
    assert_eq!(row.size(), egui::Vec2::splat(design::ICON_BUTTON_SIZE));
    let pos = row.center();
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
    assert_eq!(app.page(), Page::Tasks);
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
    app.factory_settings.as_mut().unwrap().selected = ProjectSection::Devices;
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, vec![egui::Event::Key {
        key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::NONE,
    }]);
    assert!(app.dialog.is_none());
    assert_eq!(app.factory_settings.as_ref().unwrap().selected, ProjectSection::Devices);
    app.set_page(Page::Settings);
    let _ = draw(&mut app, vec![]);
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
    assert_eq!(app.factory_settings.as_ref().unwrap().selected, ProjectSection::Devices);
    let output = draw(&mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    for removed in ["Gerät einladen", "Gerät widerrufen", "Desktop-Meldungen", "Offene Zustellungen"] {
        assert!(!text.iter().any(|t| t == removed), "{removed}: {text:?}");
    }
    assert!(app.settings.pending.is_empty());
    app.dialog=None;
    app.settings.page=Page::Settings;
    let _=draw(&mut app,vec![]);
    assert_eq!(app.page(),Page::Tasks,"Legacy stored settings page must migrate to a dialog");
    assert!(matches!(app.dialog,Some(Dialog::FactorySettings)));
}

#[test]
fn retried_git_intent_is_only_archived_after_user_acceptance() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.tickets[0].status = TicketState::RecoveryQueued;
    s.commands[0].kind = CommandKind::TargetGit;
    s.commands[0].state = CommandState::Failed;
    s.commands[0].agent_spec = None;
    s.commands[0].agent_progress = None;
    assert!(retryable_task(s, &s.tickets[0]));
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.commands[0].state = CommandState::Pending;
    assert!(!retryable_task(s, &s.tickets[0]));
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.commands[0].state = CommandState::Succeeded;
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.commands[0].result = Some(CommandOutput::TargetGit { git_succeeded: true, git_summary: "Published".into() });
    s.tickets[0].status = TicketState::TargetMainConfirmed;
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.tickets[0].status = TicketState::Accepted;
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Archive);
}

