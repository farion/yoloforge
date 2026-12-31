use super::*;

#[test]
fn cached_mcp_reads_follow_scoped_events_and_reconnect_without_idle_requests() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let project = ProjectId::new();
    let other = ProjectId::new();
    let grants = ProjectLocalMcps {
        revision: Revision(1),
        required: vec![],
        optional: vec![],
    };
    for id in [project, other] {
        app.mcp_settings
            .projects
            .entry(id)
            .or_default()
            .accept(grants.clone(), false);
    }
    app.mcp_settings.choices.accept(vec![], false);
    tick(&mut app);
    assert!(app
        .mcp_settings
        .projects
        .values()
        .all(|e| e.pending.is_none()));
    let event = factory_protocol::FactoryEvent {
        sequence: 1,
        kind: "project.mcp.local".into(),
        aggregate_id: project.to_string(),
        created_unix_ms: 1,
        payload: Value::Null,
    };
    app.mcp_settings.changed(Some(&event));
    tick(&mut app);
    let (first, false) = app.mcp_settings.projects[&project].pending.unwrap() else {
        panic!()
    };
    assert!(app.mcp_settings.projects[&other].pending.is_none());
    assert!(app.mcp_settings.choices.pending.is_none());
    for _ in 0..10 {
        app.mcp_settings.changed(Some(&event));
    }
    app.responses.insert(first, Ok(json!(grants)));
    tick(&mut app);
    let (second, false) = app.mcp_settings.projects[&project].pending.unwrap() else {
        panic!()
    };
    assert_ne!(first, second);
    app.responses.insert(second, Ok(json!(grants)));
    tick(&mut app);
    assert!(app.mcp_settings.projects[&project].pending.is_none());
    app.mcp_settings.changed(None);
    tick(&mut app);
    assert!(app
        .mcp_settings
        .projects
        .values()
        .all(|e| e.pending.is_some()));
    assert!(app.mcp_settings.choices.pending.is_some());
    assert!(app.mcp_settings.catalog.pending.is_none());
}

#[test]
fn two_open_guis_refresh_grants_without_rebasing_a_local_draft() {
    let project = ProjectId::new();
    let initial = ProjectLocalMcps {
        revision: Revision(1),
        required: vec![],
        optional: vec!["old".into()],
    };
    let current = ProjectLocalMcps {
        revision: Revision(2),
        required: vec!["required".into()],
        optional: vec!["remote".into()],
    };
    let mut first = crate::tests::fixture();
    let mut second = crate::tests::fixture();
    for app in [&mut first, &mut second] {
        let editor = app.mcp_settings.projects.entry(project).or_default();
        editor.accept(initial.clone(), false);
        editor.pending = Some((98765, false));
        app.responses.insert(98765, Ok(json!(current)));
    }
    second
        .mcp_settings
        .projects
        .get_mut(&project)
        .unwrap()
        .draft
        .as_mut()
        .unwrap()
        .optional
        .push("local-edit".into());
    tick(&mut first);
    tick(&mut second);
    assert_eq!(
        first.mcp_settings.projects[&project].draft.as_ref(),
        Some(&current)
    );
    assert!(project_draft(&first, project).is_none());
    assert_eq!(
        second.mcp_settings.projects[&project].saved.as_ref(),
        Some(&current)
    );
    let draft = project_draft(&second, project).unwrap();
    assert_eq!(
        draft["settings"]["revision"], 1,
        "A stale draft must conflict, not overwrite remote grants"
    );
    assert_eq!(draft["settings"]["optional"], json!(["old", "local-edit"]));
    let mut selection = Some(vec!["old".into(), "required".into(), "remote".into()]);
    reconcile_selection(&second, project, &mut selection);
    assert_eq!(selection, Some(vec!["remote".into()]));
    let mut defaults = None;
    reconcile_selection(&second, project, &mut defaults);
    assert!(
        defaults.is_none(),
        "Resolve defaults on the server, not from a cached GUI"
    );
}

#[test]
fn confirmed_save_supersedes_an_older_background_read() {
    let mut app = crate::tests::fixture();
    let project = ProjectId::new();
    let old = ProjectLocalMcps {
        revision: Revision(1),
        required: vec![],
        optional: vec![],
    };
    let saved = ProjectLocalMcps {
        revision: Revision(2),
        optional: vec!["remote".into()],
        ..old.clone()
    };
    let editor = app.mcp_settings.projects.entry(project).or_default();
    editor.accept(old.clone(), false);
    editor.pending = Some((98765, false));
    assert!(confirm_project_save(&mut app, project, json!(saved)));
    app.responses.insert(98765, Ok(json!(old)));
    tick(&mut app);
    assert_eq!(
        app.mcp_settings.projects[&project].saved.as_ref(),
        Some(&saved)
    );
    assert!(project_draft(&app, project).is_none());
}

#[test]
fn project_mcp_keeps_existing_required_grants_and_adds_new_ones_as_optional() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let project = app.project().unwrap().id;
    let id = "calendar";
    let saved = ProjectLocalMcps {
        revision: Revision(1),
        optional: vec![],
        required: vec![id.into()],
    };
    let editor = app.mcp_settings.projects.entry(project).or_default();
    editor.saved = Some(saved.clone());
    editor.draft = Some(saved);
    let new_id = "notes";
    app.mcp_settings.choices.saved = Some(vec![
        Choice {
            id: id.into(),
            name: "Kalender".into(),
            remote: true,
            revision: Some(Revision(2)),
        },
        Choice {
            id: new_id.into(),
            name: "Notizen".into(),
            remote: false,
            revision: None,
        },
    ]);
    let remote = app.mcp_settings.choices.saved.as_ref().unwrap()[0]
        .remote_reference()
        .unwrap();
    app.mcp_settings.remote.connections.record(
        &remote,
        ConnectionStatus::Connected,
        Instant::now(),
    );
    let ctx = app.backend.context().clone();
    let mut settings = crate::project_settings::ProjectSettings::new(project);
    settings.selected = crate::project_settings::ProjectSection::Mcps;
    let mut draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| settings.show(ui, app, 580.0));
            },
        )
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
    assert_eq!(
        app.mcp_settings.projects[&project]
            .draft
            .as_ref()
            .unwrap()
            .required,
        [id]
    );
    assert!(app.mcp_settings.projects[&project].pending.is_none());
    draw(&mut app, click(grant));
    assert!(app.mcp_settings.projects[&project]
        .draft
        .as_ref()
        .unwrap()
        .required
        .is_empty());
    draw(&mut app, click(grant));
    assert_eq!(
        app.mcp_settings.projects[&project]
            .draft
            .as_ref()
            .unwrap()
            .required,
        [id]
    );
    draw(&mut app, click(egui::Id::new(("test-mcp-grant", new_id))));
    assert_eq!(
        app.mcp_settings.projects[&project]
            .draft
            .as_ref()
            .unwrap()
            .optional,
        [new_id]
    );
    draw(&mut app, click(egui::Id::new("test-settings-save")));
    assert_eq!(
        app.settings.pending[0].body["settings"]["optional"],
        json!([new_id])
    );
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
                crate::tests::frame_input(egui::vec2(960.0, 850.0), vec![]),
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

include!("intent_mcp_selection.rs");
