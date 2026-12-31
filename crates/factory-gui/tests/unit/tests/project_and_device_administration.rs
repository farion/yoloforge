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
    app.backend
        .emit_for_test(crate::backend::Event::Request(id, Ok(json!(project))));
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
        id: DeviceId::new(),
        name: "Mein Desktop".into(),
        role: DeviceRole::Admin,
        runner_id: None,
        revoked: false,
        created_unix_ms: 1,
    };
    let mut runner = Device {
        id: DeviceId::new(),
        name: "Lokaler Test-Runner".into(),
        role: DeviceRole::Runner,
        runner_id: Some(RunnerId::new()),
        revoked: false,
        created_unix_ms: 2,
    };
    let old = Device {
        id: DeviceId::new(),
        name: "Bereits entfernter Zugang".into(),
        role: DeviceRole::Operator,
        runner_id: None,
        revoked: true,
        created_unix_ms: 0,
    };
    app.access = Some(AccessView {
        role: DeviceRole::Admin,
        device_id: Some(desktop.id),
        runner_id: None,
    });
    let read = 900;
    app.responses
        .insert(read, Ok(json!([desktop, runner, old])));
    let mut settings = ProjectSettings::factory();
    settings.selected = ProjectSection::Devices;
    settings.panes.insert(
        ProjectSection::Devices,
        vec![Dialog::Read {
            title: "Geräte und Zugänge".into(),
            request: read,
            path: "/v1/devices".into(),
        }],
    );
    app.factory_settings = Some(settings);
    let mut dialog = Dialog::FactorySettings;
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            assert!(!dialog.show(ctx, app));
        })
    };
    for _ in 0..3 {
        let _ = render(&mut dialog, &mut app, vec![]);
    }
    let output = render(&mut dialog, &mut app, vec![]);
    let text = frame_text(&output);
    assert!(text.iter().any(|t| t == "Mein Desktop"));
    assert!(text.iter().any(|t| t == "Dieser Desktop"));
    assert!(text.iter().any(|t| t == "Lokaler Test-Runner"));
    assert_eq!(
        text.iter()
            .filter(|t| t.as_str() == ProjectSection::Devices.title())
            .count(),
        2,
        "Devices needs both a sidebar entry and a heading above its list"
    );
    assert!(!text.iter().any(|t| t.contains("Bereits entfernter Zugang")
        || t.contains(&runner.id.to_string())
        || t == "Exportieren …"));
    app.access.as_mut().unwrap().device_id = None;
    let shared_access_text = frame_text(&render(&mut dialog, &mut app, vec![]));
    assert!(!shared_access_text.iter().any(|t| [
        crate::tr!("Vollständige Daten"),
        crate::tr!("Aktualisieren"),
        crate::tr!("Dieser Desktop: gemeinsamer Factory-Zugang, nicht einzeln widerrufbar."),
    ]
    .contains(&t.as_str())));
    app.access.as_mut().unwrap().device_id = Some(desktop.id);
    let revoke: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-device-revoke", runner.id))))
        .unwrap();
    let click = |dialog: &mut Dialog, app: &mut App, pos| {
        let _ = render(
            dialog,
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
        render(dialog, app, vec![])
    };
    let output = click(&mut dialog, &mut app, revoke.center());
    assert!(
        app.settings.pending.is_empty(),
        "Revocation requires explicit confirmation"
    );
    let text = frame_text(&output);
    assert!(!text
        .iter()
        .any(|t| t.contains("Vollständige Anfragedaten") || t == "null"));
    let confirm: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new("test-device-revoke-confirm")))
        .unwrap();
    let _ = click(&mut dialog, &mut app, confirm.center());
    assert_eq!(app.settings.pending.len(), 1);
    let request = app.settings.pending[0].clone();
    assert_eq!(request.path, format!("/v1/devices/{}/revoke", runner.id));
    runner.revoked = true;
    app.backend.emit_for_test(crate::backend::Event::Request(
        request.id,
        Ok(json!(runner)),
    ));
    app.receive();
    for _ in 0..3 {
        let _ = render(&mut dialog, &mut app, vec![]);
    }
    let output = render(&mut dialog, &mut app, vec![]);
    let text = frame_text(&output);
    assert!(!text.iter().any(|t| t == "Lokaler Test-Runner"));
    assert!(text.iter().any(|t| t == "Mein Desktop"));
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.notices.last().unwrap().0, "Gerätezugang widerrufen.");
}

#[test]
fn project_delete_only_asks_for_name_and_closes_with_a_toast_after_confirmation() {
    let mut app = fixture();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .commands
        .clear();
    let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
    let mut dialog = Dialog::form(
        crate::tr!("Projekt löschen"),
        "Projekt entfernen.",
        "DELETE",
        format!("/v1/projects/{}", project.id),
        json!(DeleteProject {
            request_id: RequestId::new(),
            expected_revision: project.revision,
            confirm_name: String::new()
        }),
    );
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| {
        let mut closed = false;
        let output = ctx.run(frame_input(egui::vec2(1000.0, 700.0), events), |ctx| {
            closed = dialog.show(ctx, app);
        });
        (output, closed)
    };
    for _ in 0..3 {
        let _ = render(&mut dialog, &mut app, vec![]);
    }
    let (output, closed) = render(&mut dialog, &mut app, vec![]);
    assert!(!closed);
    let text = frame_text(&output);
    assert!(text
        .iter()
        .any(|text| text == crate::tr!("Projektname zur Bestätigung")));
    assert!(!text.iter().any(|text| text.contains("Serverrevision")
        || text.contains("Anfragedaten")
        || text == crate::tr!("Schließen")));
    let button: egui::Rect = ctx
        .data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm")))
        .unwrap();
    let right: f32 = ctx
        .data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-right")))
        .unwrap();
    assert!(
        (button.right() - right).abs() < 1.0,
        "Delete action must align with the content's right edge"
    );
    let _ = render(&mut dialog, &mut app, click_events(button.center()));
    assert!(
        app.settings.pending.is_empty(),
        "The full project name is required"
    );
    let Dialog::Form(form) = &mut dialog else {
        unreachable!()
    };
    form.body["confirm_name"] = json!(project.name);
    let _ = render(&mut dialog, &mut app, vec![]);
    let button: egui::Rect = ctx
        .data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm")))
        .unwrap();
    let (_, closed) = render(&mut dialog, &mut app, click_events(button.center()));
    assert!(!closed, "Do not close before the server confirms deletion");
    let request = app.settings.pending.last().unwrap().clone();
    assert_eq!(request.body["expected_revision"], json!(project.revision));
    assert_eq!(request.body["confirm_name"], json!(project.name));
    app.backend.emit_for_test(crate::backend::Event::Request(
        request.id,
        Err(crate::backend::Failure {
            message: "HTTP technical diagnostic".into(),
            uncertain: false,
        }),
    ));
    app.receive();
    let (output, closed) = render(&mut dialog, &mut app, vec![]);
    assert!(
        !closed,
        "A rejected deletion must keep the confirmation draft"
    );
    let text = frame_text(&output);
    assert!(!text
        .iter()
        .any(|text| text.contains("HTTP technical diagnostic")));
    assert_eq!(
        app.notices.last().unwrap().0,
        crate::tr!(
            "Projekt konnte nicht gelöscht werden. Bitte den aktuellen Projektstand prüfen."
        )
    );
    let Dialog::Form(form) = &dialog else {
        unreachable!()
    };
    assert_eq!(form.body["confirm_name"], json!(project.name));
    let button: egui::Rect = ctx
        .data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm")))
        .unwrap();
    let _ = render(&mut dialog, &mut app, click_events(button.center()));
    let retry = app.settings.pending.last().unwrap().clone();
    assert_ne!(retry.body["request_id"], request.body["request_id"]);
    project.deleted = true;
    project.revision.0 += 1;
    app.backend
        .emit_for_test(crate::backend::Event::Request(retry.id, Ok(json!(project))));
    app.receive();
    assert!(render(&mut dialog, &mut app, vec![]).1);
    assert_eq!(
        app.notices.last().unwrap().0,
        crate::tr!("Projekt gelöscht.")
    );
    assert!(app.settings.pending.is_empty());
    assert!(!app
        .snapshot
        .as_ref()
        .unwrap()
        .projects
        .iter()
        .any(|current| current.id == project.id));
}

#[test]
fn settings_menu_and_copy_use_normal_body_size_and_sidebar_hover_style() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            app.draw_shell(ctx);
            if let Some(mut dialog) = app.dialog.take() {
                if !dialog.show(ctx, app) {
                    app.dialog = Some(dialog);
                }
            }
        })
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let title = crate::tr!("Factory-Einstellungen");
    let count_title = |output: &egui::FullOutput| {
        let text = frame_text(&output);
        text.iter().filter(|label| label.as_str() == title).count()
    };
    let background_titles = count_title(&draw(&mut app, vec![]));
    assert_eq!(
        background_titles, 0,
        "The shell uses an icon-only Settings button"
    );
    app.set_page(Page::Settings);
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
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
                        .any(|s| s.title() == t.galley.job.text)) =>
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
    let text = frame_text(&output);
    assert_eq!(
        text.iter()
            .filter(|t| t.as_str() == ProjectSection::Devices.title())
            .count(),
        1,
        "Section name belongs in the sidebar only"
    );
    // The Settings title belongs only to the dialog's shared header.
    let modal = ctx
        .memory(|m| m.area_rect(egui::Id::new("factory-settings-dialog")))
        .unwrap();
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
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            app.draw_shell(ctx);
            if let Some(mut dialog) = app.dialog.take() {
                if !dialog.show(ctx, app) {
                    app.dialog = Some(dialog);
                }
            }
        })
    };
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let nav = |page| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-factory-navigation", page))))
            .unwrap()
    };
    let row = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-icon-button", Page::Settings.title())))
        })
        .unwrap();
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
    let _ = draw(
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(app.dialog.is_none());
    assert_eq!(
        app.factory_settings.as_ref().unwrap().selected,
        ProjectSection::Devices
    );
    app.set_page(Page::Settings);
    let _ = draw(&mut app, vec![]);
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
    assert_eq!(
        app.factory_settings.as_ref().unwrap().selected,
        ProjectSection::Devices
    );
    let output = draw(&mut app, vec![]);
    let text = frame_text(&output);
    for removed in [
        "Gerät einladen",
        "Gerät widerrufen",
        "Desktop-Meldungen",
        "Offene Zustellungen",
    ] {
        assert!(!text.iter().any(|t| t == removed), "{removed}: {text:?}");
    }
    assert!(app.settings.pending.is_empty());
    app.dialog = None;
    app.settings.page = Page::Settings;
    let _ = draw(&mut app, vec![]);
    assert_eq!(
        app.page(),
        Page::Tasks,
        "Legacy stored settings page must migrate to a dialog"
    );
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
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
    s.commands[0].result = Some(CommandOutput::TargetGit {
        git_succeeded: true,
        git_summary: "Published".into(),
    });
    s.tickets[0].status = TicketState::TargetMainConfirmed;
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.tickets[0].status = TicketState::Accepted;
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Archive);
}
