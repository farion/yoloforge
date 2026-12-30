use super::*;

#[test]
fn cached_mcp_reads_follow_scoped_events_and_reconnect_without_idle_requests() {
    let mut app=crate::tests::fixture();
    app.online=true;
    let project=ProjectId::new();
    let other=ProjectId::new();
    let grants=ProjectLocalMcps {revision:Revision(1),required:vec![],optional:vec![]};
    for id in [project,other] {
        app.mcp_settings.projects.entry(id).or_default().accept(grants.clone(),false);
    }
    app.mcp_settings.choices.accept(vec![],false);
    tick(&mut app);
    assert!(app.mcp_settings.projects.values().all(|e|e.pending.is_none()));
    let event=factory_protocol::FactoryEvent {sequence:1,kind:"project.mcp.local".into(),
        aggregate_id:project.to_string(),created_unix_ms:1,payload:Value::Null};
    app.mcp_settings.changed(Some(&event));
    tick(&mut app);
    let (first,false)=app.mcp_settings.projects[&project].pending.unwrap() else {panic!()};
    assert!(app.mcp_settings.projects[&other].pending.is_none());
    assert!(app.mcp_settings.choices.pending.is_none());
    for _ in 0..10 {app.mcp_settings.changed(Some(&event));}
    app.responses.insert(first,Ok(json!(grants)));
    tick(&mut app);
    let (second,false)=app.mcp_settings.projects[&project].pending.unwrap() else {panic!()};
    assert_ne!(first,second);
    app.responses.insert(second,Ok(json!(grants)));
    tick(&mut app);
    assert!(app.mcp_settings.projects[&project].pending.is_none());
    app.mcp_settings.changed(None);
    tick(&mut app);
    assert!(app.mcp_settings.projects.values().all(|e|e.pending.is_some()));
    assert!(app.mcp_settings.choices.pending.is_some());
    assert!(app.mcp_settings.catalog.pending.is_none());
}

#[test]
fn two_open_guis_refresh_grants_without_rebasing_a_local_draft() {
    let project = ProjectId::new();
    let initial = ProjectLocalMcps {
        revision: Revision(1), required: vec![], optional: vec!["old".into()],
    };
    let current = ProjectLocalMcps {
        revision: Revision(2), required: vec!["required".into()], optional: vec!["remote".into()],
    };
    let mut first = crate::tests::fixture();
    let mut second = crate::tests::fixture();
    for app in [&mut first, &mut second] {
        let editor = app.mcp_settings.projects.entry(project).or_default();
        editor.accept(initial.clone(), false);
        editor.pending = Some((98765, false));
        app.responses.insert(98765, Ok(json!(current)));
    }
    second.mcp_settings.projects.get_mut(&project).unwrap().draft.as_mut().unwrap()
        .optional.push("local-edit".into());
    tick(&mut first);
    tick(&mut second);
    assert_eq!(first.mcp_settings.projects[&project].draft.as_ref(), Some(&current));
    assert!(project_draft(&first, project).is_none());
    assert_eq!(second.mcp_settings.projects[&project].saved.as_ref(), Some(&current));
    let draft = project_draft(&second, project).unwrap();
    assert_eq!(draft["settings"]["revision"], 1, "A stale draft must conflict, not overwrite remote grants");
    assert_eq!(draft["settings"]["optional"], json!(["old", "local-edit"]));
    let mut selection = Some(vec!["old".into(), "required".into(), "remote".into()]);
    reconcile_selection(&second, project, &mut selection);
    assert_eq!(selection, Some(vec!["remote".into()]));
    let mut defaults = None;
    reconcile_selection(&second, project, &mut defaults);
    assert!(defaults.is_none(), "Resolve defaults on the server, not from a cached GUI");
}

#[test]
fn confirmed_save_supersedes_an_older_background_read() {
    let mut app = crate::tests::fixture();
    let project = ProjectId::new();
    let old = ProjectLocalMcps { revision: Revision(1), required: vec![], optional: vec![] };
    let saved = ProjectLocalMcps { revision: Revision(2), optional: vec!["remote".into()], ..old.clone() };
    let editor = app.mcp_settings.projects.entry(project).or_default();
    editor.accept(old.clone(), false);
    editor.pending = Some((98765, false));
    assert!(confirm_project_save(&mut app, project, json!(saved)));
    app.responses.insert(98765, Ok(json!(old)));
    tick(&mut app);
    assert_eq!(app.mcp_settings.projects[&project].saved.as_ref(), Some(&saved));
    assert!(project_draft(&app, project).is_none());
}

#[test]
fn project_mcp_keeps_existing_required_grants_and_adds_new_ones_as_optional() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let project = app.project().unwrap().id;
    let id = "calendar";
    let saved = ProjectLocalMcps { revision: Revision(1), optional: vec![], required: vec![id.into()] };
    let editor = app.mcp_settings.projects.entry(project).or_default();
    editor.saved = Some(saved.clone());
    editor.draft = Some(saved);
    let new_id = "notes";
    app.mcp_settings.choices.saved = Some(vec![
        Choice { id: id.into(), name: "Kalender".into(), remote: true, revision: Some(Revision(2)) },
        Choice { id: new_id.into(), name: "Notizen".into(), remote: false, revision: None },
    ]);
    let remote = app.mcp_settings.choices.saved.as_ref().unwrap()[0].remote_reference().unwrap();
    app.mcp_settings.remote.connections.record(&remote, ConnectionStatus::Connected, Instant::now());
    let ctx = app.backend.context().clone();
    let mut settings = crate::project_settings::ProjectSettings::new(project);
    settings.selected = crate::project_settings::ProjectSection::Mcps;
    let mut draw = |app: &mut App, events| {
        ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| settings.show(ui, app, 580.0));
        })
    };
    let click = |id| {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(id)).unwrap();
        crate::tests::click_events(rect.center())
    };
    let grant = egui::Id::new(("test-mcp-grant", id));
    let output = draw(&mut app, vec![]);
    assert!(output.shapes.iter().any(|s| matches!(
        &s.shape, egui::epaint::Shape::Text(text) if text.galley.job.text == "Verbunden"
    )));
    assert_eq!(app.mcp_settings.projects[&project].draft.as_ref().unwrap().required, [id]);
    assert!(app.mcp_settings.projects[&project].pending.is_none());
    draw(&mut app, click(grant));
    assert!(app.mcp_settings.projects[&project].draft.as_ref().unwrap().required.is_empty());
    draw(&mut app, click(grant));
    assert_eq!(app.mcp_settings.projects[&project].draft.as_ref().unwrap().required, [id]);
    draw(&mut app, click(egui::Id::new(("test-mcp-grant", new_id))));
    assert_eq!(app.mcp_settings.projects[&project].draft.as_ref().unwrap().optional, [new_id]);
    draw(&mut app, click(egui::Id::new("test-settings-save")));
    assert_eq!(app.settings.pending[0].body["settings"]["optional"], json!([new_id]));
}

#[test]
fn remote_list_status_uses_probe_result_for_the_current_revision() {
    let mut app = crate::tests::fixture();
    app.online = false;
    let ctx = app.backend.context().clone();
    let mut entry = RemoteMcp {
        reference: factory_core::RemoteMcpRef {
            id: "example".into(),
            name: "Example".into(),
            revision: Revision(1),
        },
        url: "https://example.org/mcp".into(),
        auth: RemoteMcpAuth::None,
        has_key: false,
    };
    let mut connections = RemoteConnections::default();
    let mut probe = |connections: &mut RemoteConnections, entry: &RemoteMcp, sent, status| {
        connections.pending.insert(42, sent);
        app.responses.insert(42, Ok(json!({"status":status})));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                connections.update(ui, &mut app, std::slice::from_ref(&entry.reference));
            });
        });
    };
    let old = entry.reference.clone();
    probe(&mut connections, &entry, old.clone(), "connected");
    assert_eq!(
        connections.status(&entry.reference),
        ConnectionStatus::Connected
    );
    entry.reference.revision = Revision(2);
    probe(&mut connections, &entry, old, "connected");
    assert_eq!(
        connections.status(&entry.reference),
        ConnectionStatus::Unchecked
    );
    probe(
        &mut connections,
        &entry,
        entry.reference.clone(),
        "needs_auth",
    );
    assert_eq!(
        connections.status(&entry.reference),
        ConnectionStatus::Disconnected
    );
}

#[test]
fn mcp_dialog_changes_height_with_auth_fields_and_generates_stable_draft_ids() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let ctx = app.backend.context().clone();
    let mut settings = Settings {
        modal: Some(CatalogDialog::Add),
        add_remote: true,
        ..Default::default()
    };
    settings.remote.draft = Some(RemoteDraft {
        auth_view: AuthView::Saved,
        ..RemoteDraft::new()
    });
    let height = |settings: &mut Settings, app: &mut App| {
        for _ in 0..2 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960.0, 850.0),
                    )),
                    ..Default::default()
                },
                |ctx| settings.show_modal(ctx, app),
            );
        }
        ctx.data_mut(|data| {
            data.get_temp::<egui::Rect>(egui::Id::new((
                "test-settings-modal",
                "mcp-catalog-dialog",
            )))
            .unwrap()
        })
        .height()
    };
    let compact = height(&mut settings, &mut app);
    let draft = settings.remote.draft.as_mut().unwrap();
    let id = draft.id.clone();
    assert!(factory_core::valid_repo_skill_id(&id));
    assert!(draft.name.is_empty());
    draft.auth = RemoteMcpAuth::Header {
        name: "X-API-Key".into(),
        bearer: false,
    };
    let expanded = height(&mut settings, &mut app);
    assert!(expanded > compact + 40.0, "{compact} → {expanded}");
    settings.remote.draft.as_mut().unwrap().auth = RemoteMcpAuth::None;
    let shrunk = height(&mut settings, &mut app);
    assert!(
        (shrunk - compact).abs() < 2.0,
        "{compact} → {expanded} → {shrunk}"
    );
    assert_eq!(settings.remote.draft.as_ref().unwrap().id, id);
    settings.add_remote = false;
    height(&mut settings, &mut app);
    let local = settings.new_local.unwrap();
    assert!(factory_core::valid_repo_skill_id(&local.id));
    assert_ne!(local.id, id);
    assert!(local.name.is_empty() && local.command == [""]);
}

#[test]
fn discovery_only_enables_manual_selection_when_auth_is_unknown() {
    let mut app = crate::tests::fixture();
    let mut editor = RemoteEditor::default();
    let draft = RemoteDraft {
        name: "Example".into(),
        url: "https://example.org/mcp".into(),
        ..RemoteDraft::new()
    };
    let ctx = app.backend.context().clone();
    let id = draft.id.clone();
    let url = draft.url.clone();
    editor.draft = Some(draft);
    let mut apply = |editor: &mut RemoteEditor, response, probe_url: &str| {
        editor.discovery = Some((7, id.clone(), probe_url.to_owned()));
        app.responses
            .insert(7, Ok(serde_json::to_value(response).unwrap()));
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.update(ui, &mut app));
        });
    };
    apply(&mut editor, RemoteMcpAuthDiscovery::Unavailable, &url);
    assert!(editor.draft.as_ref().unwrap().auth_view == AuthView::Unchecked);
    apply(&mut editor, RemoteMcpAuthDiscovery::Unknown, &url);
    let draft = editor.draft.as_ref().unwrap();
    assert!(draft.auth_view == AuthView::Manual);
    assert!(!draft.valid());
    apply(
        &mut editor,
        RemoteMcpAuthDiscovery::Open,
        "https://example.net/mcp",
    );
    assert!(editor.draft.as_ref().unwrap().auth_view == AuthView::Manual);
    apply(&mut editor, RemoteMcpAuthDiscovery::Open, &url);
    let draft = editor.draft.as_ref().unwrap();
    assert!(draft.auth_view == AuthView::Open && draft.valid());
    apply(
        &mut editor,
        RemoteMcpAuthDiscovery::OAuth {
            auth: RemoteMcpAuth::OAuth {
                client_id: "https://factory.example/mcp-oauth/client.json".into(),
                authorization_url: "https://login.example/authorize".into(),
                token_url: "https://login.example/token".into(),
                redirect_uri: "https://factory.example/mcp-oauth/callback".into(),
                scope: String::new(),
            },
        },
        &url,
    );
    let draft = editor.draft.as_ref().unwrap();
    assert!(draft.auth_view == AuthView::OAuth && draft.valid());
}

#[test]
fn discovered_oauth_can_only_be_saved_after_verification() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let draft = RemoteDraft {
        name: "Example".into(),
        url: "https://example.org/mcp".into(),
        ..RemoteDraft::new()
    };
    let entry = RemoteMcp {
        reference: factory_core::RemoteMcpRef {
            id: draft.id.clone(),
            name: "Example".into(),
            revision: Revision(1),
        },
        url: "https://example.org/mcp".into(),
        auth: RemoteMcpAuth::OAuth {
            client_id: "registered-id".into(),
            authorization_url: "https://login.example/authorize".into(),
            token_url: "https://login.example/token".into(),
            redirect_uri: "https://factory.example/mcp-oauth/callback".into(),
            scope: String::new(),
        },
        has_key: false,
    };
    let mut editor = RemoteEditor {
        discovery: Some((42, draft.id.clone(), draft.url.clone())),
        draft: Some(draft),
        ..Default::default()
    };
    let ctx = app.backend.context().clone();
    app.responses.insert(
        42,
        Ok(json!(RemoteMcpAuthDiscovery::OAuth {
            auth: entry.auth.clone()
        })),
    );
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(!editor.update(ui, &mut app));
        });
    });
    let start = editor.oauth_start.unwrap();
    editor.submit(&mut app);
    assert!(editor.save.is_none());
    app.responses.insert(
        start,
        Ok(json!({
            "url": "https://login.example/authorize",
            "attempt": "a".repeat(43),
        })),
    );
    let frame = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| editor.update(ui, &mut app));
    });
    assert!(frame
        .platform_output
        .commands
        .iter()
        .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_))));
    let request = editor.oauth_wait.as_ref().unwrap().request.unwrap();
    app.responses
        .insert(request, Ok(json!({"status":"verified"})));
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(!editor.update(ui, &mut app));
        });
    });
    assert_eq!(editor.status, Some(true));
    assert!(editor.save.is_none());
    assert_eq!(editor.draft.as_ref().unwrap().revision, Revision(0));
    editor.submit(&mut app);
    assert!(editor.save.is_some());
}

#[test]
fn oauth_opens_browser_once_without_putting_state_into_desktop_outbox() {
    let mut app = crate::tests::fixture();
    app.online = false;
    app.responses.insert(
        42,
        Ok(json!({"url":"https://login.example.invalid/authorize?state=fixture","attempt":"a".repeat(43)})),
    );
    let mut editor = RemoteEditor {
        oauth_start: Some(42),
        ..Default::default()
    };
    editor.entries.saved = Some(vec![]);
    let ctx = app.backend.context().clone();
    let mut frame = || {
        ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| editor.update(ui, &mut app));
        })
    };
    assert!(frame().platform_output.commands.iter().any(|command|
        matches!(command, egui::OutputCommand::OpenUrl(url) if url.url.starts_with("https://login.example.invalid/"))));
    assert!(!frame()
        .platform_output
        .commands
        .iter()
        .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_))));
    assert!(editor.oauth_wait.is_some());
    assert!(app.settings.pending.is_empty());
}

#[test]
fn intent_mcp_names_load_catalog_and_preserve_saved_selection() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let ids = vec!["mcp-remote-id".into(), "local-id".into(), "deleted-id".into()];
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
    app.responses.insert(request, Ok(json!([
        {"id":"local-id","name":"Local docs"},
        {"id":"mcp-remote-id","name":"OpenArt","remote":true}
    ])));
    assert_eq!(frame(&mut app), vec!["OpenArt", "Local docs", "deleted-id"]);
    assert_eq!(ids, vec!["mcp-remote-id", "local-id", "deleted-id"]);
    assert_eq!(app.mcp_settings.choices.saved.as_ref().unwrap().len(), 2);
}

#[test]
fn task_mcp_menu_does_not_offer_required_mcp_as_revoked() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    app.mcp_settings.projects.entry(project).or_default().saved = Some(ProjectLocalMcps {
        revision: Revision(2), required: vec!["promoted".into()], optional: vec!["remote".into()],
    });
    app.mcp_settings.choices.saved = Some(["promoted", "remote"].into_iter()
        .map(|id| Choice { id: id.into(), name: id.into(), remote: id == "remote", revision: None }).collect());
    let mut selected = Some(vec!["promoted".into(), "remote".into()]);
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(task_choices(ui, &mut app, project, &mut selected));
        });
    });
    assert_eq!(selected, Some(vec!["remote".into()]));
    let mut text = Vec::new();
    for shape in &output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|text| text.contains("nicht mehr freigegeben")));
}

#[test]
fn task_mcp_menu_is_in_the_footer_and_defaults_to_all_project_grants() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    app.mcp_settings.projects.entry(project).or_default().saved = Some(ProjectLocalMcps {
        revision: Revision(0), required: vec!["required".into()], optional: vec!["one".into(), "two".into()],
    });
    app.mcp_settings.choices.saved = Some(["required", "one", "two", "not-granted"].into_iter()
        .map(|id| Choice { id: id.into(), name: format!("Choice {id}"), remote: id == "two", revision: None }).collect());
    let mut dialog = crate::dialogs::Dialog::task(app.server.clone(), project, None);
    if let crate::dialogs::Dialog::Task(task) = &mut dialog { task.advanced = true; }
    let crate::dialogs::Dialog::Task(task) = &dialog else { unreachable!() };
    let id = task.id;
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut crate::dialogs::Dialog, app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 720.0))),
        events, ..Default::default()
    }, |ctx| { assert!(!dialog.show(ctx, app)); });
    for _ in 0..3 { let _ = render(&mut dialog, &mut app, vec![]); }
    let button: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-mcps", id)))).unwrap();
    let (body, _): (egui::Rect, egui::Vec2) = ctx.data_mut(|d|
        d.get_temp(egui::Id::new(("factory-task", id)).with("test-body-scroll"))).unwrap();
    assert!(button.top() >= body.bottom());
    let choice = |name| ctx.data_mut(|d| d.get_temp::<(egui::Rect, bool, bool)>(
        egui::Id::new(("test-task-mcp-choice", name))));
    assert!(choice("one").is_none(), "Choices must remain hidden until the footer button is opened");
    let click = |dialog: &mut crate::dialogs::Dialog, app: &mut App, pos| {
        let _ = render(dialog, app, vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]);
        render(dialog, app, vec![])
    };
    let _ = click(&mut dialog, &mut app, button.center());
    assert_eq!(choice("one").map(|(_, on, editable)| (on, editable)), Some((true, true)));
    assert_eq!(choice("two").map(|(_, on, editable)| (on, editable)), Some((true, true)));
    assert_eq!(choice("required").map(|(_, on, editable)| (on, editable)), Some((true, false)));
    assert!(choice("not-granted").is_none());
    let _ = click(&mut dialog, &mut app, choice("one").unwrap().0.center());
    let crate::dialogs::Dialog::Task(task) = &dialog else { unreachable!() };
    assert_eq!(task.draft.local_mcps, Some(vec!["two".into()]));
    // Multiple checkbox changes are possible without reopening the menu.
    let _ = click(&mut dialog, &mut app, choice("two").unwrap().0.center());
    let crate::dialogs::Dialog::Task(task) = &dialog else { unreachable!() };
    assert_eq!(task.draft.local_mcps, Some(vec![]));
    assert_eq!(app.settings.task_drafts.last().unwrap().local_mcps, Some(vec![]),
        "Explicitly disabling every optional MCP must survive closing the empty draft");
    assert!(app.settings.pending.is_empty(), "Only edit the draft, do not save or execute MCPs");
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
    let mut draw = |events| ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            design::action_scope(ui, Some(reason), |ui| {
                runner_membership(ui, &mut entry, runner, "Test Runner");
            });
        });
    });
    let output = draw(vec![]);
    let point = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "Test Runner" =>
            Some(text.pos + text.galley.size() / 2.0),
        _ => None,
    }).expect("the runner selection is visible");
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
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960.0, 720.0),
                )),
                events,
                ..Default::default()
            },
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
