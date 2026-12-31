use super::*;

#[test]
fn archive_change_during_initial_child_read_reloads_after_the_stale_response() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(factory_protocol::subagents::CAPABILITY.into());
    let (command, project) = (snapshot.commands[0].id, snapshot.projects[0].id);
    app.open_session(project, command);
    let path = format!("/v1/commands/{command}/subagents/child");
    app.subagents = SubagentView {
        owner: Some((app.server.to_string(), command)),
        list: Some(factory_protocol::subagents::SubagentPage {
            main_session_id: String::new(),
            count: 1,
            working: 0,
            shells: vec![],
            entries: vec![],
            next_after: None,
        }),
        selected: Some("child".into()),
        request: Some((900, true, path.clone())),
        ..Default::default()
    };
    subagents_changed(
        &mut app,
        Some(&factory_protocol::FactoryEvent {
            sequence: 1,
            kind: "archive.file".into(),
            aggregate_id: command.to_string(),
            created_unix_ms: 1,
            payload: serde_json::Value::Null,
        }),
    );
    assert!(
        app.subagents.page_dirty,
        "The initial child window is still in flight"
    );
    app.responses.insert(
        900,
        Ok(json!({
            "entries":[],"next_after":0,"latest_sequence":0,"more_newer":false
        })),
    );
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.session_subagents(ui, 0, 400.0);
            });
        });
    };
    draw(&mut app);
    let (next, child, actual) = app
        .subagents
        .request
        .clone()
        .expect("Reload after the stale response");
    assert_ne!(next, 900);
    assert!(child);
    assert_eq!(actual, path);
    app.responses.insert(
        next,
        Ok(json!({
            "entries":[],"next_after":0,"latest_sequence":0,"more_newer":false
        })),
    );
    draw(&mut app);
    assert!(
        app.subagents.request.is_none(),
        "A successful refresh does not restart polling"
    );
}

#[test]
fn an_empty_subagent_list_is_cached_until_an_archive_event_or_reconnect() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(factory_protocol::subagents::CAPABILITY.into());
    let (command, project) = (snapshot.commands[0].id, snapshot.projects[0].id);
    app.open_session(project, command);
    app.subagents = SubagentView {
        owner: Some((app.server.to_string(), command)),
        list: Some(factory_protocol::subagents::SubagentPage {
            main_session_id: String::new(),
            count: 0,
            working: 0,
            shells: vec![],
            entries: vec![],
            next_after: None,
        }),
        refresh_after: Some(std::time::Instant::now()),
        ..Default::default()
    };
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.session_subagents(ui, 0, 400.0);
            });
        });
    };
    for _ in 0..10 {
        draw(&mut app);
    }
    assert!(app.subagents.request.is_none());
    let mut event = factory_protocol::FactoryEvent {
        sequence: 1,
        kind: "archive.subagents".into(),
        aggregate_id: CommandId::new().to_string(),
        created_unix_ms: 1,
        payload: serde_json::json!(1),
    };
    subagents_changed(&mut app, Some(&event));
    draw(&mut app);
    assert!(
        app.subagents.request.is_none(),
        "Other sessions do not invalidate this cached list"
    );
    event.aggregate_id = command.to_string();
    subagents_changed(&mut app, Some(&event));
    draw(&mut app);
    let request = app.subagents.request.as_ref().unwrap().0;
    subagents_changed(&mut app, None);
    app.responses
        .insert(request, Ok(json!({"count":0,"entries":[]})));
    draw(&mut app);
    assert!(
        app.subagents
            .request
            .as_ref()
            .is_some_and(|(next, _, _)| *next != request),
        "A reconnect while the read was in flight requires another reconciliation"
    );
}

#[test]
fn subagent_initial_read_uses_history_skeleton_and_completion_removes_it() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(factory_protocol::subagents::CAPABILITY.into());
    let command = snapshot.commands[0].id;
    let project = snapshot.projects[0].id;
    app.open_session(project, command);
    app.subagents = SubagentView {
        owner: Some((app.server.to_string(), command)),
        list: Some(factory_protocol::subagents::SubagentPage {
            main_session_id: String::new(),
            count: 1,
            working: 0,
            shells: vec![],
            entries: vec![],
            next_after: None,
        }),
        selected: Some("child".into()),
        request: Some((900, true, format!("/v1/commands/{command}/subagents/child"))),
        ..Default::default()
    };
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000.0, 720.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(app.session_subagents(ui, 0, 600.0));
                });
            },
        )
    };
    let bars = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter(|shape| {
                matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 10.0)
            })
            .count()
    };
    assert!(bars(&draw(&mut app)) > 4);
    app.responses.insert(
        900,
        Ok(json!({
            "entries": [], "next_after": 0, "latest_sequence": 0, "more_newer": false
        })),
    );
    assert_eq!(bars(&draw(&mut app)), 0);
}

#[test]
fn subagent_reads_retry_the_exact_page_without_toasts() {
    for child in [false, true] {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot
            .server_capabilities
            .push(factory_protocol::subagents::CAPABILITY.into());
        let command = snapshot.commands[0].id;
        let project = snapshot.projects[0].id;
        app.open_session(project, command);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App| {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.session_subagents(ui, 0, 400.0);
                });
            });
        };
        let path = if child {
            format!("/v1/commands/{command}/subagents/child?before=42")
        } else {
            format!("/v1/commands/{command}/subagents?after=child")
        };
        app.subagents.owner = Some((app.server.to_string(), command));
        app.subagents.request = Some((900, child, path.clone()));
        app.responses.insert(
            900,
            Err(crate::backend::Failure {
                message: "timeout".into(),
                uncertain: true,
            }),
        );
        draw(&mut app);
        assert_eq!(app.subagents.retry, Some((child, path.clone())));
        assert!(
            app.subagents.request.is_none(),
            "Retries must wait, not run every frame"
        );
        assert!(
            app.notices.is_empty(),
            "Background retries need no user action"
        );
        app.subagents.refresh_after = Some(std::time::Instant::now());
        app.online = false;
        draw(&mut app);
        assert!(app.subagents.request.is_none(), "Wait for connectivity");
        app.online = true;
        draw(&mut app);
        let (id, actual_child, actual_path) = app.subagents.request.clone().unwrap();
        assert_eq!((actual_child, actual_path), (child, path.clone()));
        app.responses.insert(
            id,
            Err(crate::backend::Failure {
                message: "timeout again".into(),
                uncertain: true,
            }),
        );
        draw(&mut app);
        assert!(app.notices.is_empty(), "Do not notify on automatic retries");
        assert_eq!(app.subagents.retry, Some((child, path)));
        app.subagents.refresh_after = Some(std::time::Instant::now());
        draw(&mut app);
        let id = app.subagents.request.as_ref().unwrap().0;
        let page = if child {
            json!({"entries":[],"next_after":0,"latest_sequence":0,"more_newer":false})
        } else {
            json!({"count":0,"entries":[]})
        };
        app.responses.insert(id, Ok(page));
        draw(&mut app);
        assert!(!app.subagents.read_failed);
        assert!(
            app.subagents.retry.is_none(),
            "Successful reads end the retry cycle"
        );
        assert!(app.notices.is_empty());
    }
}
