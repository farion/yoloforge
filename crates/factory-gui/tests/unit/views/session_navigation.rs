use super::*;
use serde_json::json;

fn roster() -> SubagentPage {
    serde_json::from_value(json!({"main_session_id":"ses_main","count":2,"working":0,"entries":[
        {"session_id":"ses_one","parent_session_id":"ses_main","title":"First task","complete":true,"status":"succeeded","started_unix_ms":1,"ended_unix_ms":2},
        {"session_id":"ses_two","parent_session_id":"ses_main","title":"Second task","complete":true,"status":"succeeded","started_unix_ms":1,"ended_unix_ms":2}
    ]})).unwrap()
}

fn window(task: &str) -> SubagentWindow {
    serde_json::from_value(json!({"entries":[
        {"sequence":1,"sample_revision":1,"captured_unix_ms":1,"message":{"id":format!("{task}-order"),"type":"user","text":format!("Original {task}")}},
        {"sequence":2,"sample_revision":1,"captured_unix_ms":2,"message":{"id":format!("{task}-answer"),"type":"assistant","text":format!("Final {task}\n\n```text\n{}\n```",(0..150).map(|n|format!("Line {n}\n")).collect::<String>())}}
    ],"next_after":2,"latest_sequence":2,"more_newer":false})).unwrap()
}

#[test]
fn chat_navigation_uses_the_stored_session_root_without_snapshot_command_headers() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let direct: factory_protocol::directs::Direct = serde_json::from_value(json!({
        "id":CommandId::new(),"project_id":project,"state":"open","created_unix_ms":1,
        "root_command_id":root,"current_command_id":root,"selection":null,
        "stream_id":null,"preparation_failed":false
    }))
    .unwrap();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    snapshot.commands.clear();
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    assert_eq!(app.navigation_command(0), Some(root));
    app.subagents = SubagentView {
        owner: Some((app.server.to_string(), root)),
        list: Some(roster()),
        ..Default::default()
    };
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            app.session_subagents(ui, 0, 700.);
        });
    });
    assert!(
        ctx.data(
            |d| d.get_temp::<conversation::NavigationControls>(conversation::navigation_key(root))
        )
        .is_some()
    );
}

#[test]
fn shell_counter_refreshes_for_session_root_events_without_continuation_headers() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let direct: factory_protocol::directs::Direct = serde_json::from_value(json!({
        "id":CommandId::new(),"project_id":project,"state":"open","created_unix_ms":1,
        "root_command_id":root,"current_command_id":CommandId::new(),"selection":null,
        "stream_id":null,"preparation_failed":false
    }))
    .unwrap();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    snapshot.commands.clear();
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    app.subagents = SubagentView {
        owner: Some((app.server.to_string(), root)),
        list: Some(roster()),
        ..Default::default()
    };
    let event = factory_protocol::FactoryEvent {
        sequence: 1,
        kind: "archive.subagents".into(),
        aggregate_id: root.to_string(),
        created_unix_ms: 1,
        payload: json!(1),
    };
    subagents_changed(&mut app, Some(&event));
    assert!(app.subagents.list_dirty);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.session_subagents(ui, 0, 700.);
            });
        });
    };
    draw(&mut app);
    let request = app.subagents.request.as_ref().unwrap().0;
    let mut page = roster();
    page.shells.push(NativeShell {
        id: "sh_background".into(),
        session_id: "ses_main".into(),
        status: "running".into(),
        command: "long test".into(),
        ..Default::default()
    });
    app.responses
        .insert(request, Ok(serde_json::to_value(&page).unwrap()));
    draw(&mut app);
    let controls = ctx
        .data(|d| {
            d.get_temp::<conversation::NavigationControls>(conversation::navigation_key(root))
        })
        .unwrap();
    assert_eq!(controls.page.shells, page.shells);
    assert!(
        app.subagents.request.is_none(),
        "No polling after the event's stored inventory was loaded"
    );
}

#[test]
fn yolo_739_rendered_counters_keep_completed_and_repeated_native_sessions() {
    let trace: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../shared/session-navigation-yolo-739.json"
    ))
    .unwrap();
    let root = CommandId::new();
    let ctx = egui::Context::default();
    let mut children = BTreeMap::new();
    for step in trace["steps"].as_array().unwrap() {
        children.insert(
            step["id"].as_str().unwrap(),
            json!({
                "session_id":step["id"],"parent_session_id":trace["main"],"title":step["title"],
                "status":step["status"],"complete":step["complete"]
            }),
        );
        let page:SubagentPage=serde_json::from_value(json!({"count":children.len(),
            "working":children.values().filter(|v|v["status"]=="working").count(),"entries":children.values().collect::<Vec<_>>()})).unwrap();
        assert_eq!(page.count, step["total"].as_u64().unwrap());
        assert_eq!(page.working, step["working"].as_u64().unwrap());
        let expected = format!("{}/{}", page.working, page.count);
        ctx.data_mut(|d| {
            d.insert_temp(
                conversation::navigation_key(root),
                conversation::NavigationControls {
                    page,
                    selected: None,
                },
            )
        });
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    conversation::navigation_controls(ui, root)
                });
            });
        });
        let text = crate::tests::frame_text(&output);
        assert!(text.iter().any(|text| text.contains(&expected)));
    }
}

#[test]
fn subsession_switch_preserves_main_draft_and_each_scroll_position_and_full_history() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    snapshot.questions.clear();
    let (root, project) = (snapshot.commands[0].id, snapshot.projects[0].id);
    app.open_session(project, root);
    let mut draft = crate::dialogs::TaskDialog::session(&app, project, root);
    draft.draft.prompt = "Unsent main draft".into();
    app.session_prompts.insert(root, draft);
    app.subagents = SubagentView {
        owner: Some((app.server.to_string(), root)),
        list: Some(roster()),
        pages: BTreeMap::from([
            ("ses_one".into(), window("one")),
            ("ses_two".into(), window("two")),
        ]),
        ..Default::default()
    };
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1000., 800.), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.session_subagents(ui, 0, 700.);
                });
            },
        )
    };
    let select = |id: Option<&str>| {
        ctx.data_mut(|d| {
            d.insert_temp(
                conversation::navigation_key(root).with("action"),
                conversation::NavigationAction::Select(id.map(str::to_owned)),
            )
        })
    };
    select(Some("ses_one"));
    draw(&mut app);
    let key = conversation::navigation_key(root).with(("scroll", "ses_one"));
    let (id, _, _) = ctx
        .data(|d| d.get_temp::<(egui::Id, f32, egui::Rect)>(key))
        .unwrap();
    let mut state = egui::scroll_area::State::load(&ctx, id).unwrap();
    state.offset.y = 180.;
    state.store(&ctx, id);
    draw(&mut app);
    assert!(
        ctx.data(|d| d.get_temp::<(egui::Id, f32, egui::Rect)>(key))
            .unwrap()
            .1
            > 100.
    );
    select(Some("ses_two"));
    draw(&mut app);
    select(Some("ses_one"));
    draw(&mut app);
    assert!(
        ctx.data(|d| d.get_temp::<(egui::Id, f32, egui::Rect)>(key))
            .unwrap()
            .1
            > 100.
    );
    assert_eq!(app.session_prompts[&root].draft.prompt, "Unsent main draft");
    let messages = &app.subagents.page.as_ref().unwrap().history.entries;
    assert!(messages.iter().any(|m| m.message["text"] == "Original one"));
    assert!(messages.iter().any(|m| m.message["text"]
        .as_str()
        .is_some_and(|s| s.starts_with("Final one"))));
    assert_eq!(
        ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))),
        Some(false)
    );
    select(None);
    draw(&mut app);
    assert!(app.subagents.selected.is_none());
    assert_eq!(app.session_prompts[&root].draft.prompt, "Unsent main draft");
}

#[test]
fn native_subsession_question_enables_existing_reply_composer_and_uses_purple_status() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    let (root, project) = (snapshot.commands[0].id, snapshot.projects[0].id);
    let mut question = snapshot.questions[0].clone();
    question.command_id = root;
    question.session_id = "ses_one".into();
    question.state = QuestionState::Pending;
    question.external.kind = QuestionKind::Form;
    question.external.payload = json!({"id":"form_one","sessionID":"ses_one","fields":[
        {"key":"answer","title":"Your answer","type":"string","required":true}]});
    snapshot.questions = vec![question];
    app.open_session(project, root);
    let mut page = roster();
    page.entries[0].status = Some("needs_input".into());
    page.entries[0].ended_unix_ms = None;
    app.subagents = SubagentView {
        owner: Some((app.server.to_string(), root)),
        list: Some(page),
        selected: Some("ses_one".into()),
        page: Some(window("one")),
        ..Default::default()
    };
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            app.session_subagents(ui, 0, 700.);
        });
    });
    assert_eq!(ctx.data(|d|d.get_temp::<bool>(egui::Id::new(("test-session-radio-editor-enabled",root)))),Some(true));
    assert_eq!(
        conversation::native_status(Some("needs_input")).1,
        crate::app::PURPLE
    );
    assert_eq!(
        conversation::native_status(Some("idle")).0,
        crate::tr!("Fertig")
    );
    assert_eq!(app.subagents.list.as_ref().unwrap().working, 0);
}

#[test]
fn shell_dialog_reserves_a_large_black_cli_viewport_even_without_output() {
    for viewport in [egui::vec2(900., 700.), egui::vec2(1600., 1000.)] {
        for output in [String::new(), "short output".into(), "output\n".repeat(300)] {
            let mut app = crate::tests::fixture();
            let ctx = app.backend.context().clone();
            let mut view = SubagentView {
                shell: Some(NativeShell {
                    id: "sh_running".into(),
                    command: "cargo test".into(),
                    status: "running".into(),
                    output,
                    ..Default::default()
                }),
                ..Default::default()
            };
            for frame in 0..3 {
                let painted = ctx.run(
                    egui::RawInput {
                        time: Some(frame as f64),
                        ..crate::tests::frame_input(viewport, vec![])
                    },
                    |ctx| app.shell_dialog(ctx, &mut view),
                );
                // egui's first pass is an invisible sizing pass.
                if frame == 0 {
                    continue;
                }
                let rect = |key| {
                    ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(key)))
                        .unwrap()
                };
                let dialog = rect("test-native-shell-dialog");
                let cli = rect("test-native-shell-output");
                let close = rect("test-native-shell-close");
                assert!(dialog.height() >= viewport.y - 2. * design::DIALOG_OUTER_GAP - 2.);
                assert!(dialog.width() >= viewport.x - 2. * design::DIALOG_OUTER_GAP - 2.);
                assert!(cli.height() > viewport.y * 0.6, "{cli:?}");
                assert!(dialog.contains_rect(cli));
                assert!(dialog.contains_rect(close));
                assert!(close.bottom() < cli.top());
                assert!(ctx.content_rect().contains_rect(dialog));
                assert!(
                    painted.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::epaint::Shape::Rect(rect) if rect.fill==egui::Color32::BLACK
                        && rect.rect.contains_rect(cli))),
                    "CLI background must be black"
                );
            }
        }
    }
}

#[test]
fn shell_dialog_dismissal_preserves_the_native_process() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let shell = NativeShell {
        id: "sh_running".into(),
        command: "long command".into(),
        status: "running".into(),
        output: "output\n".repeat(300),
        ..Default::default()
    };
    let mut view = SubagentView {
        shell: Some(shell.clone()),
        list: Some(SubagentPage {
            shells: vec![shell.clone()],
            ..roster()
        }),
        ..Default::default()
    };
    let draw = |app: &mut App, view: &mut SubagentView, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900., 700.), events),
            |ctx| app.shell_dialog(ctx, view),
        )
    };
    draw(&mut app, &mut view, Vec::new());
    draw(&mut app, &mut view, Vec::new());
    let close = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-native-shell-close")))
        .unwrap();
    assert!(ctx.content_rect().contains_rect(close));
    let pos = close.center();
    draw(
        &mut app,
        &mut view,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ],
    );
    draw(
        &mut app,
        &mut view,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
    );
    assert!(view.shell.is_none());
    assert_eq!(view.list.unwrap().shells, vec![shell]);
}

#[test]
fn older_shell_detail_cannot_undo_a_native_exit_or_replace_another_selected_process() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    let (root, project) = (snapshot.commands[0].id, snapshot.projects[0].id);
    app.open_session(project, root);
    let current = NativeShell {
        id: "sh_one".into(),
        status: "exited".into(),
        revision: 2,
        ..Default::default()
    };
    app.subagents = SubagentView {
        owner: Some((app.server.to_string(), root)),
        list: Some(roster()),
        shell: Some(current.clone()),
        shell_request: Some((900, "sh_one".into())),
        ..Default::default()
    };
    app.responses.insert(
        900,
        Ok(serde_json::to_value(NativeShell {
            status: "running".into(),
            revision: 1,
            ..current.clone()
        })
        .unwrap()),
    );
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.session_subagents(ui, 0, 600.);
            });
        });
    };
    draw(&mut app);
    assert_eq!(app.subagents.shell.as_ref(), Some(&current));
    app.subagents.shell = Some(NativeShell {
        id: "sh_two".into(),
        ..current.clone()
    });
    app.subagents.shell_request = Some((901, "sh_one".into()));
    app.responses
        .insert(901, Ok(serde_json::to_value(&current).unwrap()));
    draw(&mut app);
    assert_eq!(app.subagents.shell.as_ref().unwrap().id, "sh_two");
    assert_eq!(app.subagents.shell_request.as_ref().unwrap().1, "sh_two");
}
