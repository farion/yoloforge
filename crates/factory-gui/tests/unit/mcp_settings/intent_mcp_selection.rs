#[test]
fn intent_mcp_names_load_catalog_and_preserve_saved_selection() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let ids = vec![
        "mcp-remote-id".into(),
        "local-id".into(),
        "deleted-id".into(),
    ];
    let ctx = app.backend.context().clone();
    let frame = |app: &mut App| {
        let mut names = Vec::new();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                names = intent_names(ui, app, &ids);
            });
        });
        names
    };
    assert_eq!(frame(&mut app), ids);
    let (request, writing) = app.mcp_settings.choices.pending.unwrap();
    assert!(!writing);
    app.responses.insert(
        request,
        Ok(json!([
            {"id":"local-id","name":"Local docs"},
            {"id":"mcp-remote-id","name":"OpenArt","remote":true}
        ])),
    );
    assert_eq!(frame(&mut app), vec!["OpenArt", "Local docs", "deleted-id"]);
    assert_eq!(ids, vec!["mcp-remote-id", "local-id", "deleted-id"]);
    assert_eq!(app.mcp_settings.choices.saved.as_ref().unwrap().len(), 2);
}

#[test]
fn task_mcp_menu_does_not_offer_required_mcp_as_revoked() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    app.mcp_settings.projects.entry(project).or_default().saved = Some(ProjectLocalMcps {
        revision: Revision(2),
        required: vec!["promoted".into()],
        optional: vec!["remote".into()],
    });
    app.mcp_settings.choices.saved = Some(
        ["promoted", "remote"]
            .into_iter()
            .map(|id| Choice {
                id: id.into(),
                name: id.into(),
                remote: id == "remote",
                revision: None,
            })
            .collect(),
    );
    let mut selected = Some(vec!["promoted".into(), "remote".into()]);
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(task_choices(ui, &mut app, project, &mut selected));
        });
    });
    assert_eq!(selected, Some(vec!["remote".into()]));
    let text = crate::tests::frame_text(&output);
    assert!(!text
        .iter()
        .any(|text| text.contains("nicht mehr freigegeben")));
}

#[test]
fn task_mcp_menu_is_in_the_footer_and_defaults_to_all_project_grants() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    app.mcp_settings.projects.entry(project).or_default().saved = Some(ProjectLocalMcps {
        revision: Revision(0),
        required: vec!["required".into()],
        optional: vec!["one".into(), "two".into()],
    });
    app.mcp_settings.choices.saved = Some(
        ["required", "one", "two", "not-granted"]
            .into_iter()
            .map(|id| Choice {
                id: id.into(),
                name: format!("Choice {id}"),
                remote: id == "two",
                revision: None,
            })
            .collect(),
    );
    let mut dialog = crate::dialogs::Dialog::task(app.server.clone(), project, None);
    if let crate::dialogs::Dialog::Task(task) = &mut dialog {
        task.advanced = true;
    }
    let crate::dialogs::Dialog::Task(task) = &dialog else {
        unreachable!()
    };
    let id = task.id;
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut crate::dialogs::Dialog, app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(960.0, 720.0), events),
            |ctx| {
                assert!(!dialog.show(ctx, app));
            },
        )
    };
    for _ in 0..3 {
        let _ = render(&mut dialog, &mut app, vec![]);
    }
    let button: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-task-mcps", id))))
        .unwrap();
    let (body, _): (egui::Rect, egui::Vec2) = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("factory-task", id)).with("test-body-scroll")))
        .unwrap();
    assert!(button.top() >= body.bottom());
    let choice = |name| {
        ctx.data_mut(|d| {
            d.get_temp::<(egui::Rect, bool, bool)>(egui::Id::new(("test-task-mcp-choice", name)))
        })
    };
    assert!(
        choice("one").is_none(),
        "Choices must remain hidden until the footer button is opened"
    );
    let click = |dialog: &mut crate::dialogs::Dialog, app: &mut App, pos| {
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
    let _ = click(&mut dialog, &mut app, button.center());
    assert_eq!(
        choice("one").map(|(_, on, editable)| (on, editable)),
        Some((true, true))
    );
    assert_eq!(
        choice("two").map(|(_, on, editable)| (on, editable)),
        Some((true, true))
    );
    assert_eq!(
        choice("required").map(|(_, on, editable)| (on, editable)),
        Some((true, false))
    );
    assert!(choice("not-granted").is_none());
    let _ = click(&mut dialog, &mut app, choice("one").unwrap().0.center());
    let crate::dialogs::Dialog::Task(task) = &dialog else {
        unreachable!()
    };
    assert_eq!(task.draft.local_mcps, Some(vec!["two".into()]));
    // Multiple checkbox changes are possible without reopening the menu.
    let _ = click(&mut dialog, &mut app, choice("two").unwrap().0.center());
    let crate::dialogs::Dialog::Task(task) = &dialog else {
        unreachable!()
    };
    assert_eq!(task.draft.local_mcps, Some(vec![]));
    assert_eq!(
        app.settings.task_drafts.last().unwrap().local_mcps,
        Some(vec![]),
        "Explicitly disabling every optional MCP must survive closing the empty draft"
    );
    assert!(
        app.settings.pending.is_empty(),
        "Only edit the draft, do not save or execute MCPs"
    );
}

#[test]
fn automatic_runner_membership_includes_future_runners_and_remembers_opt_outs() {
    let first = RunnerId::new();
    let future = RunnerId::new();
    let mut entry = LocalMcp {
        id: "test".into(),
        name: "Test".into(),
        command: vec!["/opt/mcp".into()],
        runners: vec![],
        all_runners: true,
        excluded_runners: vec![],
    };
    assert!(entry.enabled_on(first));
    assert!(entry.enabled_on(future));
    set_runner_enabled(&mut entry, first, false);
    let mut restored: LocalMcp =
        serde_json::from_value(serde_json::to_value(&entry).unwrap()).unwrap();
    assert!(!restored.enabled_on(first));
    assert!(restored.enabled_on(future));
    assert!(restored.enabled_on(RunnerId::new()));
    set_runner_enabled(&mut restored, first, true);
    assert!(restored.enabled_on(first));
    assert!(restored.excluded_runners.is_empty());
    assert!(restored.runners.is_empty());
}

#[test]
fn runner_assignment_explains_the_inherited_save_lock() {
    let ctx = egui::Context::default();
    let runner = RunnerId::new();
    let mut entry = LocalMcp {
        id: "test".into(),
        name: "Test".into(),
        command: vec!["/opt/mcp".into()],
        runners: vec![runner],
        all_runners: false,
        excluded_runners: vec![],
    };
    let reason = design::saving(true).unwrap();
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    design::action_scope(ui, Some(reason), |ui| {
                        runner_membership(ui, &mut entry, runner, "Test Runner");
                    });
                });
            },
        )
    };
    let output = draw(vec![]);
    let point = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Test Runner" => {
                Some(text.pos + text.galley.size() / 2.0)
            }
            _ => None,
        })
        .expect("the runner selection is visible");
    crate::tests::assert_hover_tooltip(&ctx, point, reason, &mut draw);
    let _ = draw(crate::tests::click_events(point));
    assert!(entry.enabled_on(runner));
}

#[test]
fn runner_assignment_hides_confirmed_removals_but_keeps_offline_runners() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0].name = "Vorhandener Runner".into();
    snapshot.runners[0]
        .capabilities
        .push(LOCAL_MCP_CAPABILITY.into());
    let active = snapshot.runners[0].id;
    let mut offline = snapshot.runners[0].clone();
    offline.id = RunnerId::new();
    offline.name = "Offline-Runner".into();
    offline.connection = factory_core::ConnectionState::Unreachable;
    let offline_id = offline.id;
    let mut removed = snapshot.runners[0].clone();
    removed.id = RunnerId::new();
    removed.name = "Entfernter Runner".into();
    let removed_id = removed.id;
    snapshot.runners.extend([offline, removed]);
    let mut record = crate::local_runners::fixture(removed_id, &app.server);
    record.removed = true;
    app.local_runners.push(record);
    let mut other_factory = crate::local_runners::fixture(offline_id, "https://other.example");
    other_factory.removed = true;
    app.local_runners.push(other_factory);
    let mut entry = LocalMcp {
        all_runners: false,
        excluded_runners: vec![],
        id: "test".into(),
        name: "Test".into(),
        command: vec!["/opt/mcp".into()],
        runners: vec![active, offline_id, removed_id],
    };
    let ctx = app.backend.context().clone();
    let mut output = None;
    for _ in 0..3 {
        output = Some(ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| entry_fields(ui, &app, &mut entry, None));
        }));
    }
    assert_eq!(entry.runners, vec![active, offline_id]);
    fn contains(shape: &egui::epaint::Shape, label: &str) -> bool {
        match shape {
            egui::epaint::Shape::Text(text) => text.galley.job.text.contains(label),
            egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| contains(s, label)),
            _ => false,
        }
    }
    let output = output.unwrap();
    for label in ["Vorhandener Runner", "Offline-Runner"] {
        assert!(output.shapes.iter().any(|s| contains(&s.shape, label)));
    }
    assert!(!output
        .shapes
        .iter()
        .any(|s| contains(&s.shape, "Entfernter Runner")));
    assert!(app.settings.pending.is_empty());
    assert!(!app.settings_dirty);
}

#[test]
fn add_and_delete_open_dialogs_and_close_preserves_the_add_draft() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let blender = LocalMcp {
        all_runners: true,
        excluded_runners: vec![],
        id: "blender".into(),
        name: "Blender".into(),
        command: vec!["/opt/blender-mcp".into()],
        runners: vec![],
    };
    app.mcp_settings.catalog.saved = Some(LocalMcpCatalog {
        revision: Revision(1),
        entries: vec![blender],
    });
    app.mcp_settings.remote.entries.saved = Some(vec![]);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(960.0, 720.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show_catalog(ui, app, 690.0));
            },
        )
    };
    let click = |rect: egui::Rect| {
        let pos = rect.center();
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
        ]
    };
    let escape = || {
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    let _ = render(&mut app, vec![]);
    let _ = render(&mut app, vec![]);
    let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-mcp-add")).unwrap());
    let _ = render(&mut app, click(rect));
    assert!(matches!(app.mcp_settings.modal, Some(CatalogDialog::Add)));
    app.mcp_settings.new_local.as_mut().unwrap().name = "Entwurf".into();
    let _ = render(&mut app, vec![]);
    let _ = render(&mut app, escape());
    assert!(app.mcp_settings.modal.is_none());
    assert_eq!(app.mcp_settings.new_local.as_ref().unwrap().name, "Entwurf");
    let _ = render(&mut app, vec![]);
    let rect: egui::Rect = ctx.data_mut(|d| {
        d.get_temp(egui::Id::new(("test-icon-button", "MCP löschen")))
            .unwrap()
    });
    let _ = render(&mut app, click(rect));
    assert!(
        matches!(&app.mcp_settings.modal,Some(CatalogDialog::Delete {id,..}) if id == "blender")
    );
    assert_eq!(
        app.mcp_settings
            .catalog
            .saved
            .as_ref()
            .unwrap()
            .entries
            .len(),
        1
    );
    assert!(app.settings.pending.is_empty());
}
