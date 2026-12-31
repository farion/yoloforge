use super::*;

#[test]
fn busy_runner_without_restart_capability_remains_selectable() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.runners[0].id;
    snapshot.commands[0].state = factory_core::CommandState::Accepted;
    snapshot.server_capabilities.clear();
    assert_eq!(snapshot.commands[0].runner_id, id);
    app.local_runners = vec![serde_json::from_value(serde_json::json!({
        "id":id,"server":app.server,"name":"Busy Runner","device":null
    }))
    .unwrap()];
    let login = tempfile::tempdir().unwrap();
    let items = rows(&app, None, Some(login.path()));
    let row = items
        .iter()
        .find(|row| row.target == Target::Runner(id))
        .unwrap();
    assert!(row.selectable());
    assert!(Selection::default()
        .selected(&items)
        .contains(&Target::Runner(id)));
    assert_eq!(
        row.status(),
        crate::tr!("Wird im Leerlauf automatisch aktiviert; laufende Sessions bleiben unverändert")
    );
    let mut saved = Row {
        target: row.target,
        name: row.name.clone(),
        granted: true,
        active: false,
        local: true,
        blocked: None,
    };
    assert_eq!(saved.status(), crate::tr!("Freigabe gespeichert; automatischer Runner-Neustart im Leerlauf, danach werden Claude-Modelle geladen"));
    saved.active = true;
    assert_eq!(saved.status(), crate::tr!("Claude-Integration aktiv"));
    app.local_runners[0].removing = true;
    assert!(!rows(&app, None, Some(login.path()))
        .iter()
        .find(|row| row.target == Target::Runner(id))
        .unwrap()
        .selectable());
}

#[test]
fn rows_include_factory_offline_remote_and_all_local_runners_without_writing_consent() {
    let mut app = crate::tests::fixture();
    app.server = crate::persistence::LOCAL_FACTORY_URL.into();
    let login = tempfile::tempdir().unwrap();
    let local = RunnerId::new();
    let remote = RunnerId::new();
    let offline = RunnerId::new();
    app.local_runners = vec![serde_json::from_value(serde_json::json!({
        "id":local,"server":app.server,"name":"Laptop","device":null
    }))
    .unwrap()];
    let options = ClaudeRunnerOptions {
        selected: None,
        factory_granted: false,
        runners: vec![
            factory_protocol::models::ClaudeRunner {
                id: remote,
                name: "Remote".into(),
                online: true,
                catalog_ready: true,
                models: vec!["opus".into()],
            },
            factory_protocol::models::ClaudeRunner {
                id: offline,
                name: "Offline".into(),
                online: false,
                catalog_ready: false,
                models: vec![],
            },
        ],
    };
    let mut selection = Selection::default();
    let items = rows(&app, Some(&options), Some(login.path()));
    assert_eq!(items.len(), 5); // Factory, local, two options, snapshot-only runner.
    assert!(items
        .iter()
        .find(|row| row.target == Target::Runner(offline))
        .is_some());
    assert_eq!(
        selection.selected(&items),
        [Target::Factory, Target::Runner(local)]
    );
    let remote = items
        .iter()
        .find(|row| row.target == Target::Runner(remote))
        .unwrap();
    assert!(remote.granted && !remote.selectable() && selection.checked(remote));
    assert!(app.settings.local_factory_claude_login.is_none());
    app.settings.local_factory_claude_login = Some(login.path().to_path_buf());
    let items = rows(&app, Some(&options), Some(login.path()));
    assert!(items[0].granted && !items[0].selectable());
    assert_eq!(
        items[0].status(),
        crate::tr!("Wirkt nach einem Neustart von YoloForge")
    );
    app.server = "https://remote.example".into();
    let items = rows(&app, Some(&options), Some(login.path()));
    assert!(!items[0].granted && !items[0].local && !selection.checked(&items[0]));
}

#[test]
fn defaults_select_only_possible_grants_and_refresh_keeps_deselection() {
    let mut selection = Selection::default();
    let mut row = Row {
        target: Target::Factory,
        name: "Factory".into(),
        granted: false,
        active: false,
        local: true,
        blocked: None,
    };
    assert!(selection.checked(&row));
    selection.choices.insert(row.target, false);
    assert!(!selection.checked(&row));
    assert!(selection.selected(std::slice::from_ref(&row)).is_empty());
    row.granted = true;
    assert!(selection.checked(&row));
    assert!(!row.selectable());
    row.local = false;
    assert!(selection.checked(&row)); // Remote can already have consent, too.
    row.granted = false;
    assert!(!selection.checked(&row));
    row.local = true;
    row.blocked = Some("busy");
    assert!(!selection.checked(&row));
}

#[test]
fn checkboxes_are_interactive_only_for_new_local_grants() {
    let ctx = egui::Context::default();
    let rows = vec![
        Row {
            target: Target::Factory,
            name: "Factory".into(),
            granted: false,
            active: false,
            local: true,
            blocked: None,
        },
        Row {
            target: Target::Runner(RunnerId::new()),
            name: "Already granted".into(),
            granted: true,
            active: false,
            local: true,
            blocked: None,
        },
        Row {
            target: Target::Runner(RunnerId::new()),
            name: "Remote".into(),
            granted: false,
            active: false,
            local: false,
            blocked: None,
        },
    ];
    let mut selection = Selection::default();
    let mut frame = |events| {
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| selection.show(ui, &rows));
            },
        );
    };
    frame(vec![]);
    for (row, enabled, checked) in [
        (&rows[0], true, true),
        (&rows[1], false, true),
        (&rows[2], false, false),
    ] {
        let (_, actual_enabled, actual_checked) = ctx.data(|data| {
            data.get_temp::<(egui::Rect, bool, bool)>(egui::Id::new((
                "test-claude-consent",
                row.target,
            )))
            .unwrap()
        });
        assert_eq!((actual_enabled, actual_checked), (enabled, checked));
    }
    let (rect, _, _) = ctx.data(|data| {
        data.get_temp::<(egui::Rect, bool, bool)>(egui::Id::new((
            "test-claude-consent",
            Target::Factory,
        )))
        .unwrap()
    });
    for pressed in [true, false] {
        frame(vec![
            egui::Event::PointerMoved(rect.center()),
            egui::Event::PointerButton {
                pos: rect.center(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]);
    }
    drop(frame);
    assert!(!selection.checked(&rows[0]));
}
