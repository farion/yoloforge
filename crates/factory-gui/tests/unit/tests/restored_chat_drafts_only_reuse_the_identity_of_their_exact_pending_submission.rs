#[test]
fn restored_chat_drafts_only_reuse_the_identity_of_their_exact_pending_submission() {
    let mut app = fixture();
    let project = app.snapshot.as_ref().unwrap().projects[0].id;
    let root = CommandId::new();
    let mut composer = crate::dialogs::TaskDialog::session(&app, project, root);
    composer.draft.prompt = "New requirements after the previous tool call".into();
    let old_id = composer.id;
    composer.persist(&mut app);
    let body =
        json!({"request_id": old_id, "prompt": composer.draft.prompt, "images": [], "files": []});
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_ne!(
        restored.id, old_id,
        "A stored draft must not reuse a completed request ID"
    );
    assert_eq!(restored.draft.prompt, composer.draft.prompt);
    assert!(restored.request.is_none());

    let request = app.write("prompt", "POST", format!("/v1/directs/{root}/prompt"), body);
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_eq!(
        restored.id, old_id,
        "An immutable outstanding send retains its retry identity"
    );
    assert_eq!(restored.request, Some(request));

    app.settings.session_prompts[0]
        .draft
        .prompt
        .push_str(" with further edits");
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_ne!(
        restored.id, old_id,
        "Changed input cannot use the outstanding request's identity"
    );
    assert!(restored.request.is_none());
    assert_eq!(app.settings.pending[0].body["request_id"], json!(old_id));
    assert_eq!(
        app.settings.pending[0].body["prompt"],
        composer.draft.prompt
    );
}

#[test]
fn direct_composer_accepts_interjections_before_receipts_and_preserves_the_next_draft() {
    use crate::backend::Event;
    use factory_protocol::directs::{
        Direct, DirectSelection, DirectState, CAPABILITY, PROMPT_QUEUE_CAPABILITY,
    };
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.server_capabilities
        .extend([CAPABILITY.into(), PROMPT_QUEUE_CAPABILITY.into()]);
    let command = &mut s.commands[0];
    command.state = CommandState::Accepted;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        reference: None,
        project_id: s.projects[0].id,
        state: DirectState::Open,
        created_unix_ms: 1,
        release_agent: false,
        stream_id: Some(command.stream_id),
        selection: Some(DirectSelection {
            reasoning: Default::default(),
            runner_id: command.runner_id,
            model: None,
            optional_mcps: None,
        }),
        root_command_id: Some(command.session_root()),
        current_command_id: Some(command.id),
        preparation_failed: false,
    };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1100.0, 750.0), events);
    draw(&mut app, vec![]);
    for prompt in ["First follow-up", "Second follow-up"] {
        let editor = ctx
            .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
            .unwrap();
        ctx.memory_mut(|mem| mem.request_focus(editor));
        draw(&mut app, vec![egui::Event::Text(prompt.into())]);
        assert_eq!(app.session_prompts[&direct.id].draft.prompt, prompt);
        assert_eq!(
            ctx.data(
                |d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", direct.id)))
            ),
            Some(true)
        );
        let button = ctx
            .data(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))
            })
            .unwrap();
        let output = draw(&mut app, click_events(button.center()));
        let lines = frame_text(&output);
        assert!(
            lines.iter().any(|line| line == "First follow-up"),
            "{lines:?}"
        );
        assert!(lines.iter().any(|line| line == prompt), "{lines:?}");
        let request = app
            .settings
            .pending
            .last()
            .expect("Expected a queued prompt");
        assert_eq!(request.body["prompt"], prompt);
        assert!(
            app.session_prompts[&direct.id].request.is_none(),
            "The durable request must not lock the next draft while waiting for its receipt"
        );
        draw(&mut app, vec![]);
        assert!(app.session_prompts[&direct.id].draft.prompt.is_empty());
        assert_eq!(
            ctx.data(
                |d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", direct.id)))
            ),
            Some(true)
        );
    }
    assert_eq!(app.settings.pending.len(), 2);
    assert_ne!(
        app.settings.pending[0].body["request_id"],
        app.settings.pending[1].body["request_id"]
    );
    let editor = ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
        .unwrap();
    ctx.memory_mut(|mem| mem.request_focus(editor));
    draw(&mut app, vec![egui::Event::Text("Second follow-up".into())]);
    let requests = app.settings.pending.clone();
    for request in requests.into_iter().rev() {
        app.backend
            .emit_for_test(Event::Request(request.id, Ok(json!(direct))));
        app.receive();
        draw(&mut app, vec![]);
        assert_eq!(app.session_prompts[&direct.id].draft.prompt, "Second follow-up",
            "A late receipt must not erase a new draft, even if its text equals the submitted prompt");
    }
    assert!(app.settings.pending.is_empty());
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
    app.session_prompts.get_mut(&direct.id).unwrap().request = Some(u64::MAX);
    draw(&mut app, vec![]);
    assert!(
        app.session_prompts[&direct.id].request.is_none(),
        "A stale composer request must not lock a ready chat after its journal entry has settled"
    );
    assert_eq!(
        app.session_prompts[&direct.id].draft.prompt,
        "Second follow-up"
    );
    assert_eq!(
        ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", direct.id)))),
        Some(true)
    );
}

#[test]
fn session_prompt_receipts_and_rejections_preserve_newer_draft_edits() {
    let mut app = fixture();
    let project = app.snapshot.as_ref().unwrap().projects[0].id;
    let root = CommandId::new();
    let mut composer = crate::dialogs::TaskDialog::session(&app, project, root);
    composer.draft.prompt = "Submitted prompt".into();
    let id = app.write(
        "prompt",
        "POST",
        format!("/v1/directs/{root}/prompt"),
        json!({"request_id":composer.id,"prompt":composer.draft.prompt,"images":[],"files":[]}),
    );
    let request = app
        .settings
        .pending
        .iter()
        .find(|r| r.id == id)
        .unwrap()
        .clone();
    composer.request = Some(id);
    composer.draft.prompt = "New draft typed before the receipt".into();
    assert!(composer.complete_session_prompt(&request, &Ok(json!({}))));
    assert_eq!(composer.draft.prompt, "New draft typed before the receipt");
    composer.restore_rejected_session_prompt(&request);
    assert_eq!(composer.draft.prompt, "New draft typed before the receipt");
    composer.draft.prompt.clear();
    composer.restore_rejected_session_prompt(&request);
    assert_eq!(composer.draft.prompt, "Submitted prompt");
}

#[test]
fn direct_composer_can_send_while_workspace_is_preparing() {
    use factory_protocol::directs::{
        Direct, DirectSelection, DirectState, CAPABILITY, PROMPT_QUEUE_CAPABILITY,
    };
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.server_capabilities
        .extend([CAPABILITY.into(), PROMPT_QUEUE_CAPABILITY.into()]);
    let prepare = &mut s.commands[0];
    prepare.kind = CommandKind::PrepareWorkspace;
    prepare.state = CommandState::Accepted;
    prepare.agent_spec = None;
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        reference: None,
        project_id: s.projects[0].id,
        state: DirectState::Open,
        created_unix_ms: 1,
        release_agent: false,
        stream_id: Some(prepare.stream_id),
        selection: Some(DirectSelection {
            reasoning: Default::default(),
            runner_id: prepare.runner_id,
            model: None,
            optional_mcps: None,
        }),
        root_command_id: None,
        current_command_id: Some(prepare.id),
        preparation_failed: false,
    };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1100.0, 750.0), events);
    draw(&mut app, vec![]);
    let editor = ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
        .unwrap();
    ctx.memory_mut(|mem| mem.request_focus(editor));
    draw(
        &mut app,
        vec![egui::Event::Text("A prompt during preparation".into())],
    );
    let button = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))
        })
        .unwrap();
    draw(&mut app, click_events(button.center()));
    let [request] = app.settings.pending.as_slice() else {
        panic!("Expected one queued Direct prompt");
    };
    assert_eq!(request.path, format!("/v1/directs/{}/prompt", direct.id));
    assert_eq!(request.body["prompt"], "A prompt during preparation");
    assert!(request.body["selection"].is_null());
}

#[test]
fn direct_dropdown_fits_single_runner() {
    use factory_protocol::directs::{Direct, DirectState, CAPABILITY};
    let mut app = fixture();
    app.online = true;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.runners[0].capabilities.push(CAPABILITY.into());
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        id: CommandId::new(),
        project_id: s.projects[0].id,
        release_agent: false,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1100.0, 750.0), events);
    draw(&mut app, vec![]);
    let (id, button) = ctx
        .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-direct-runner")))
        .unwrap();
    draw(&mut app, click_events(button.center()));
    for _ in 0..3 {
        draw(&mut app, vec![]);
        let (scrolling, content) = ctx
            .data(|d| d.get_temp::<(bool, egui::Rect)>(egui::Id::new(("test-row-dropdown", id))))
            .unwrap();
        assert!(!scrolling);
        assert!(
            (content.height() - design::LIST_ROW_HEIGHT).abs() <= 0.5,
            "{content:?}"
        );
    }
}

#[test]
fn row_dropdowns_scroll_only_when_the_current_viewport_needs_it() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let app = fixture();
        let ctx = app.backend.context().clone();
        ctx.set_pixels_per_point(scale);
        let mut selected = None;
        // Reuse the same popup: cached small geometry must not limit later frames.
        for (height, count) in [(420.0, 1), (900.0, 8), (420.0, 30), (900.0, 8), (420.0, 1)] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, height));
            let width = if count == 1 { 180.0 } else { 240.0 };
            let mut draw = |events, open| {
                let mut rows = vec![];
                let mut id = egui::Id::NULL;
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.add_space(height / 2.0);
                            let response = design::row_dropdown(
                                ui,
                                "adaptive-picker",
                                "Eine sehr lange Auswahl, die nur gekürzt in das Dropdown passt",
                                width,
                                count,
                                |ui| {
                                    for index in 0..count {
                                        let row = design::navigation_row(
                                            ui,
                                            &format!("Option {index}"),
                                            selected == Some(index),
                                            None,
                                        );
                                        rows.push((row.rect, ui.clip_rect()));
                                        if row.clicked() {
                                            selected = Some(index);
                                            ui.close();
                                        }
                                    }
                                },
                            );
                            assert!(response.rect.width() <= width + 0.5, "{:?}", response.rect);
                            id = response.id;
                            if open {
                                egui::Popup::open_id(ctx, id.with("popup"));
                            }
                        });
                    },
                );
                (id, rows)
            };
            draw(vec![], true);
            for _ in 0..3 {
                draw(vec![], false);
            }
            let (id, rows) = draw(vec![], false);
            let (scrolling, _) = ctx
                .data(|d| {
                    d.get_temp::<(bool, egui::Rect)>(egui::Id::new(("test-row-dropdown", id)))
                })
                .unwrap();
            let popup = ctx.memory(|m| m.area_rect(id.with("popup"))).unwrap();
            assert!(screen.contains_rect(popup), "{popup:?} {screen:?}");
            assert!(
                (popup.width() - width).abs() <= 1.0,
                "{popup:?}, width={width}"
            );
            assert_eq!(scrolling, count == 30, "height={height}, count={count}");
            if scrolling {
                assert!(!rows.last().unwrap().1.contains_rect(rows.last().unwrap().0));
                draw(
                    vec![
                        egui::Event::PointerMoved(popup.center()),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, -180.0),
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    false,
                );
                let (_, after) = draw(vec![], false);
                assert!(after[0].0.top() < rows[0].0.top());
            } else {
                for (row, clip) in &rows {
                    assert!(clip.contains_rect(*row), "{row:?} {clip:?}");
                }
                draw(
                    vec![
                        egui::Event::PointerMoved(popup.center()),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, -180.0),
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    false,
                );
                let (_, after) = draw(vec![], false);
                assert_eq!(after[0].0, rows[0].0, "Fitting options must not scroll");
                draw(click_events(after.last().unwrap().0.center()), false);
                assert!(!egui::Popup::is_id_open(&ctx, id.with("popup")));
            }
            drop(draw);
            if !scrolling {
                assert_eq!(selected, Some(count - 1));
            }
            egui::Popup::close_id(&ctx, id.with("popup"));
        }
    }
}

#[test]
fn new_direct_uses_its_indexed_view_and_sends_the_first_prompt() {
    use factory_protocol::{
        desktop_reads::ViewQuery,
        directs::{Direct, DirectState, CAPABILITY},
    };

    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.server_capabilities.push(CAPABILITY.into());
    let runner = &mut snapshot.runners[0];
    runner.capabilities.push(CAPABILITY.into());
    let runner = runner.id;
    let project = &mut snapshot.projects[0];
    project.runner_bindings.insert(
        runner,
        ProjectLocation {
            repository_path: "/repo/test".into(),
            service_registration: Default::default(),
        },
    );
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        id: CommandId::new(),
        project_id: project.id,
        release_agent: false,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);

    let ctx = app.backend.context().clone();
    let draw_at = |app: &mut App, width, events| shell_frame(app, egui::vec2(width, 750.0), events);
    let draw = |app: &mut App, events| draw_at(app, 1100.0, events);
    let hint = crate::tr!("Starte mit prompten ...");
    fn text_rect(shape: &egui::Shape, text: &str) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Text(glyphs) if glyphs.galley.text() == text => {
                Some(glyphs.galley.rect.translate(glyphs.pos.to_vec2()))
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_rect(shape, text)),
            _ => None,
        }
    }
    for (width, stacked) in [(1100.0, false), (600.0, true)] {
        let output = draw_at(&mut app, width, vec![]);
        let viewport = ctx
            .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
            .unwrap()
            .1;
        let label = |text| {
            output
                .shapes
                .iter()
                .filter_map(|s| text_rect(&s.shape, text))
                .find(|rect| viewport.contains_rect(*rect))
                .unwrap_or_else(|| panic!("No {text} in {viewport:?}"))
        };
        let hint_rect = label(hint);
        let control = |text| {
            let center = label(text).center();
            fn background(
                shape: &egui::Shape,
                center: egui::Pos2,
                viewport: egui::Rect,
            ) -> Option<egui::Rect> {
                match shape {
                    egui::Shape::Rect(r)
                        if r.fill != egui::Color32::TRANSPARENT
                            && r.rect.height() < 60.0
                            && viewport.contains_rect(r.rect)
                            && r.rect.contains(center) =>
                    {
                        Some(r.rect)
                    }
                    egui::Shape::Vec(shapes) => shapes
                        .iter()
                        .find_map(|shape| background(shape, center, viewport)),
                    _ => None,
                }
            }
            output
                .shapes
                .iter()
                .find_map(|s| background(&s.shape, center, viewport))
                .unwrap_or_else(|| {
                    panic!("No visible control for {text} at {center:?} in {viewport:?}")
                })
        };
        let [runner, model, mcps] = ["Test-Runner", "Default", "MCPs"].map(control);
        let controls = runner.union(model).union(mcps);
        assert!((hint_rect.center().x - viewport.center().x).abs() <= 1.0);
        assert!(
            (controls.center().x - viewport.center().x).abs() <= 1.0,
            "{controls:?} vs {viewport:?}"
        );
        assert!((hint_rect.union(controls).center().y - viewport.center().y).abs() <= 1.0);
        assert!(hint_rect.bottom() < controls.top());
        for r in [model, mcps] {
            assert!((r.height() - runner.height()).abs() <= 1.0);
        }
        if stacked {
            assert!(runner.bottom() < model.top() && model.bottom() < mcps.top());
            for r in [runner, model, mcps] {
                assert!((r.center().x - viewport.center().x).abs() <= 1.0);
            }
        } else {
            assert!(runner.right() < model.left() && model.right() < mcps.left());
            for r in [model, mcps] {
                assert!((r.top() - runner.top()).abs() <= 1.0);
            }
        }
    }
    draw(&mut app, vec![]);
    assert!(app.backend.desktop_query_is_current(&ViewQuery {
        view: "intent".into(),
        direct: Some(direct.id),
        project: Some(direct.project_id),
        navigation_project: Some(direct.project_id),
        overview_project: Some(direct.project_id),
        ..Default::default()
    }));

    let enabled_id = egui::Id::new(("test-session-prompt-enabled", direct.id));
    let button = || {
        ctx.data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))
        })
        .unwrap()
    };
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(true));

    let notices = app.notices.len();
    let submit = button();
    let output = draw(&mut app, click_events(submit.center()));
    let error = crate::tr!("Bitte Text oder Anhänge angeben.");
    assert!(
        app.settings.pending.is_empty(),
        "An empty prompt must not be sent"
    );
    let [notice] = &app.notices[notices..] else {
        panic!("Expected one validation toast");
    };
    assert_eq!(notice.0, error);
    assert_eq!(notice.2, crate::app::ToastKind::Error);
    assert!(output
        .shapes
        .iter()
        .all(|shape| text_rect(&shape.shape, error).is_none()));
    draw(&mut app, vec![]);
    assert_eq!(
        app.notices.len(),
        notices + 1,
        "Redrawing must not repeat the toast"
    );
    assert_eq!(
        button(),
        submit,
        "Validation must not move the prompt footer"
    );

    let prompt = "Erster Prompt im Direct";
    let editor = ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
        .unwrap();
    ctx.memory_mut(|mem| mem.request_focus(editor));
    draw(&mut app, vec![egui::Event::Text(prompt.into())]);
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(true));
    assert_eq!(
        app.clipboard_image_target(),
        Some(app.session_prompts[&direct.id].id)
    );

    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].state = DirectState::Archiving;
    ctx.data_mut(|d| {
        d.remove::<bool>(enabled_id);
        d.remove::<egui::Id>(egui::Id::new("test-task-prompt-id"));
    });
    draw(&mut app, vec![]);
    assert!(ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
        .is_some());
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(true));
    let output = draw(&mut app, click_events(button().center()));
    let [request] = app.settings.pending.as_slice() else {
        panic!("Expected one Direct prompt");
    };
    assert_eq!(request.path, format!("/v1/directs/{}/prompt", direct.id));
    assert_eq!(request.body["prompt"], prompt);
    assert_eq!(request.body["selection"]["runner_id"], json!(runner));
    assert!(output
        .shapes
        .iter()
        .all(|shape| text_rect(&shape.shape, hint).is_none()));
    let chat = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0];
    chat.selection = Some(serde_json::from_value(request.body["selection"].clone()).unwrap());
    let root = CommandId::new();
    chat.root_command_id = Some(root);
    app.tabs[0].root = root;
    app.tabs[0]
        .loading
        .insert(root, (88, crate::backend::ArchiveRead::Latest));
    let marker = egui::Id::new("test-history-skeleton");
    ctx.data_mut(|d| d.remove::<egui::Rect>(marker));
    let pending = draw(&mut app, vec![]);
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(marker)).is_none());
    assert!(pending
        .shapes
        .iter()
        .any(|s| text_rect(&s.shape, prompt).is_some()));
    fn pending_marker(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Rect(r) => {
                r.fill == crate::conversation::PENDING_PROMPT_MARKER && r.rect.width() == 6.0
            }
            egui::Shape::Vec(shapes) => shapes.iter().any(pending_marker),
            _ => false,
        }
    }
    assert!(pending.shapes.iter().any(|s| pending_marker(&s.shape)));
}
