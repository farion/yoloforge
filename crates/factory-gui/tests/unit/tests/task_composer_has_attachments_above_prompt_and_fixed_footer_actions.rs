#[test]
fn task_composer_has_attachments_above_prompt_and_fixed_footer_actions() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
    let id = if let Dialog::Task(task) = &mut dialog {
        task.advanced = true;
        task.draft
            .files
            .push(PromptFile::from_bytes("notizen.txt".into(), b"Vorschau").unwrap());
        task.id
    } else {
        unreachable!()
    };
    for _ in 0..5 {
        let _ = ctx.run(frame_input(egui::vec2(938.0, 560.0), vec![]), |ctx| {
            dialog.show(ctx, &mut app);
        });
    }
    let rect = |id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let tile = rect(egui::Id::new(("test-attachment-tile", "notizen.txt")));
    let prompt = rect(egui::Id::new("test-task-prompt"));
    let target = rect(egui::Id::new(("test-task-knowledge", id)));
    let add = rect(egui::Id::new((
        "test-icon-button",
        "Bilder und Dateien hinzufügen",
    )));
    assert!(ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((
            "test-icon-button",
            "Bild aus Zwischenablage einfügen",
        ))))
        .is_none());
    let mcps = rect(egui::Id::new(("test-task-mcps", id)));
    let submit = rect(egui::Id::new(("test-task-action", id, false)));
    let draft = rect(egui::Id::new(("test-task-as-draft", id)));
    let keep = rect(egui::Id::new(("test-task-keep-open", id)));
    assert!(tile.bottom() <= prompt.top());
    assert!(prompt.bottom() <= target.top());
    for action in [add, mcps] {
        assert!(
            (action.center().y - target.center().y).abs() < 1.0,
            "{target:?} {action:?}"
        );
    }
    assert!(target.right() < add.left() && add.right() < mcps.left());
    assert!(submit.top() > mcps.bottom());
    for action in [draft, keep] {
        assert!((action.center().y - submit.center().y).abs() < 1.0);
    }
    assert!(keep.right() < draft.left() && draft.right() < submit.left());
    assert!(draft.left() - keep.right() >= 23.0);
    assert!(submit.left() - draft.right() >= 23.0);
    assert!((submit.width() - 200.0).abs() < 1.0);
    assert!((submit.right() - prompt.right() - 12.0).abs() < 2.0);
    let divider = rect(egui::Id::new(("test-task-footer-divider", id)));
    assert!(divider.top() > mcps.bottom() && divider.bottom() < submit.top());
    let pos = target.center();
    let draw = |app: &mut App, dialog: &mut Dialog, events| {
        ctx.run(frame_input(egui::vec2(938.0, 560.0), events), |ctx| {
            dialog.show(ctx, app);
        })
    };
    for pressed in [true, false] {
        let _ = draw(
            &mut app,
            &mut dialog,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    let _ = draw(&mut app, &mut dialog, vec![]);
    let Dialog::Task(task) = &dialog else {
        unreachable!()
    };
    assert!(!task.draft.include_project_knowledge);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn new_intent_ignores_the_previous_global_opt_out_but_restores_its_own_draft() {
    let mut app = fixture();
    app.online = false;
    let project = app.settings.project.unwrap();
    app.settings = crate::persistence::Settings {
        project: Some(project),
        bridge_retired_delivery: Some(json!({
            "retired_preferences":{"task_include_project_knowledge":false}
        })),
        ..Default::default()
    };

    app.new_task();
    let Some(Dialog::Task(task)) = app.dialog.take() else {
        unreachable!()
    };
    assert!(task.draft.include_project_knowledge);

    let mut saved = serde_json::to_value(task.draft).unwrap();
    saved["prompt"] = json!("Entwurf");
    for setting in [None, Some(false), Some(true)] {
        saved
            .as_object_mut()
            .unwrap()
            .remove("include_project_knowledge");
        if let Some(setting) = setting {
            saved["include_project_knowledge"] = json!(setting);
        }
        app.settings.task_drafts = vec![serde_json::from_value(saved.clone()).unwrap()];
        app.new_task();
        let Some(Dialog::Task(task)) = app.dialog.take() else {
            unreachable!()
        };
        assert_eq!(task.draft.prompt, "Entwurf");
        assert_eq!(
            task.draft.include_project_knowledge,
            setting.unwrap_or(false)
        );
    }
}

#[test]
fn task_actions_wait_for_confirmation_then_toast_and_close_or_start_fresh() {
    for (action, draft, stays_open) in [
        ("queue", false, false),
        ("new", false, true),
        ("draft", true, false),
        ("draft-new", true, true),
        ("chat-queue", false, false),
        ("chat-new", false, true),
        ("chat-draft", true, false),
    ] {
        let direct = action.starts_with("chat-").then(CommandId::new);
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot
            .server_capabilities
            .push(INTENT_RUNNER_CAPABILITY.into());
        let selected = draft.then_some(snapshot.runners[0].id);
        app.online = true;
        app.settings.task_as_draft = draft;
        app.settings.task_keep_open = stays_open;
        let ctx = app.backend.context().clone();
        let project = app.settings.project.unwrap();
        let mut dialog = Dialog::task(app.server.clone(), project, None);
        let Dialog::Task(task) = &mut dialog else {
            unreachable!()
        };
        let task_id = task.id;
        task.direct_conversion = direct.map(|id| (id, None, false));
        task.draft.prompt = "Erste Aufgabe".into();
        task.draft.include_project_knowledge = false;
        task.draft.requested_runner = selected;
        task.draft
            .files
            .push(PromptFile::from_bytes("notiz.txt".into(), b"Anhang").unwrap());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0));
        let draw = |dialog: &mut Dialog, app: &mut App, events| {
            let mut closed = false;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    closed = dialog.show(ctx, app);
                },
            );
            (closed, output)
        };
        for _ in 0..4 {
            assert!(!draw(&mut dialog, &mut app, vec![]).0);
        }
        let button_id = egui::Id::new(("test-task-action", task_id, false));
        let button_rect = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(button_id))
            .unwrap();
        let modal_id = egui::Id::new(("factory-task", task_id));
        assert!(
            (button_rect.width() - 200.0).abs() < 1.0,
            "{action}: {button_rect:?}"
        );
        assert!(!draw(&mut dialog, &mut app, enter_events(egui::Modifiers::SHIFT)).0);
        assert!(app.settings.pending.is_empty());
        let Dialog::Task(task) = &dialog else {
            unreachable!()
        };
        assert_eq!(task.draft.prompt, "Erste Aufgabe\n");
        assert!(!draw(&mut dialog, &mut app, vec![]).0);
        if direct.is_some() {
            let labels = frame_text(&draw(&mut dialog, &mut app, vec![]).1);
            let expected = match (draft, stays_open) {
                (true, _) => crate::tr!("Entwurf"),
                (false, true) => crate::tr!("Einreihen & neu"),
                (false, false) => crate::tr!("Einreihen"),
            };
            assert!(labels.iter().any(|label| label == expected));
            assert!(!labels
                .iter()
                .any(|label| label == crate::tr!("Archivieren")));
            for control in ["test-task-as-draft", "test-task-keep-open"] {
                assert!(ctx
                    .data(|d| d.get_temp::<egui::Rect>(egui::Id::new((control, task_id))))
                    .is_some());
            }
        }
        let dialog_rect = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let close_rect = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect")))
            .unwrap();
        let advanced_rect = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-advanced", task_id))))
            .unwrap();
        assert!(!draw(&mut dialog, &mut app, enter_events(egui::Modifiers::NONE)).0);
        assert_eq!(app.settings.pending.len(), 1, "{action}");
        assert!(app.notices.is_empty());
        let request = &app.settings.pending[0];
        let submission = if let Some(id) = direct {
            assert_eq!(
                request.path,
                format!("/v1/directs/{id}/finish/intent/none/without-changes")
            );
            &request.body["submission"]
        } else {
            &request.body
        };
        assert_eq!(submission["draft"], draft);
        assert_eq!(submission["include_project_knowledge"], false);
        assert_eq!(submission["task"]["prompt"], "Erste Aufgabe\n");
        if let Some(runner) = selected {
            assert_eq!(submission["runner_selection"]["runner_id"], json!(runner));
        } else {
            assert!(submission.get("runner_selection").is_none());
        }
        let request_id = request.id;
        let original_body = request.body.clone();
        for _ in 0..2 {
            assert!(!draw(&mut dialog, &mut app, vec![]).0);
        }
        let (closed, output) = draw(&mut dialog, &mut app, vec![]);
        assert!(!closed);
        assert_eq!(ctx.memory(|m| m.area_rect(modal_id)), Some(dialog_rect));
        let cover = output.shapes.iter().position(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == dialog_rect && rect.fill == egui::Color32::from_black_alpha(200)
        )).expect("the entire dialog is dimmed");
        assert!(output.shapes[cover + 1..].iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Path(path) if !path.points.is_empty() && path.points.iter().all(|point|
                (point.distance(dialog_rect.center()) - 14.0).abs() < 0.1)
        )), "spinner must be centered over the dimmed dialog");
        let text = frame_text(&output);
        assert!(!text.iter().any(|t| t == crate::tr!("Wird übertragen …")));
        if action == "queue" {
            for rect in [button_rect, close_rect, advanced_rect] {
                assert_hover_tooltip(
                    &ctx,
                    rect.center(),
                    crate::tr!("Der Intent wird gerade übertragen."),
                    |events| {
                        let (closed, output) = draw(&mut dialog, &mut app, events);
                        assert!(!closed);
                        output
                    },
                );
            }
        }
        assert!(!draw(&mut dialog, &mut app, click_events(close_rect.center())).0);
        assert!(!draw(&mut dialog, &mut app, click_events(advanced_rect.center())).0);
        assert!(matches!(&dialog, Dialog::Task(task) if !task.advanced));
        assert!(
            !draw(
                &mut dialog,
                &mut app,
                vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]
            )
            .0
        );
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].id, request_id);
        assert_eq!(app.settings.pending[0].body, original_body);
        if stays_open {
            app.backend.emit_for_test(crate::backend::Event::Request(
                request_id,
                Err(crate::backend::Failure {
                    message: "Keine Bestätigung".into(),
                    uncertain: true,
                }),
            ));
            app.receive();
            let (closed, output) = draw(&mut dialog, &mut app, vec![]);
            assert!(!closed);
            let text = frame_text(&output);
            assert!(!text
                .iter()
                .any(|t| t == crate::tr!("Gespeicherte Anfrage wird automatisch abgeglichen.")));
            assert!(
                app.notices.is_empty(),
                "Automatic delivery recovery must not show an error toast"
            );
            assert!(app.gui_log.iter().any(|(_, severity, message)| *severity
                == crate::diagnostics::Severity::Warn
                && message == "Keine Bestätigung"));
            assert!(app.delivery_waiting(request_id));
            assert_eq!(app.settings.pending.len(), 1);
            assert_eq!(app.settings.pending[0].id, request_id);
            assert_eq!(app.settings.pending[0].body, original_body);
            assert!(
                matches!(&dialog, Dialog::Task(task) if task.draft.prompt == "Erste Aufgabe\n")
            );
        }
        let (response, queued_notice) = if action == "queue" {
            (json!({}), crate::tr!("Aufgabe eingereiht."))
        } else {
            let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
            ticket.id = TicketId::new();
            ticket.key = "YOLO-8".into();
            ticket.draft = draft;
            ticket.status = if draft {
                TicketState::Draft
            } else {
                TicketState::Backlog
            };
            (json!(ticket), "Intent YOLO-8 eingereiht.")
        };
        app.backend
            .emit_for_test(crate::backend::Event::Request(request_id, Ok(response)));
        app.receive();
        let (closed, output) = draw(&mut dialog, &mut app, vec![]);
        assert_eq!(closed, !stays_open);
        assert!(app.settings.pending.is_empty());
        assert!(!app.delivery_waiting(request_id));
        assert_eq!(app.notices.len(), 1);
        assert_eq!(
            app.notices[0].0,
            if draft {
                crate::tr!("Entwurf gespeichert.")
            } else {
                queued_notice
            }
        );
        let text = frame_text(&output);
        assert!(!text
            .iter()
            .any(|t| t == "Aufgabe auf dem Server gespeichert."));
        if stays_open {
            let Dialog::Task(task) = &dialog else {
                unreachable!()
            };
            assert_ne!(task.id, task_id);
            assert_eq!(task.draft.project, project);
            assert!(task.draft.prompt.is_empty() && task.draft.files.is_empty());
            assert!(task.draft.include_project_knowledge);
            assert!(task.draft.ticket.is_none() && task.request.is_none());
            assert!(task.draft.requested_session.is_none());
            assert!(task.direct_conversion.is_none());
        }
    }
}

#[test]
fn native_file_drop_shows_target_and_attaches_images_and_files_to_the_open_draft() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Notizen Grüße.txt");
    std::fs::write(&file, "Anhang aus dem Dateimanager").unwrap();
    let image = dir.path().join("Bild.png");
    image::RgbaImage::new(2, 2).save(&image).unwrap();
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.dialog = Some(Dialog::task(
        app.server.clone(),
        app.settings.project.unwrap(),
        None,
    ));
    let output = ctx.run(
        egui::RawInput {
            hovered_files: vec![egui::HoveredFile {
                path: Some(file.clone()),
                ..Default::default()
            }],
            ..Default::default()
        },
        |ctx| {
            crate::design::file_drop_overlay(ctx, true);
        },
    );
    assert!(output.shapes.iter().any(|s| matches!(&s.shape,egui::epaint::Shape::Text(t) if t.galley.job.text.contains("hier loslassen"))));
    let _ = ctx.run(
        egui::RawInput {
            dropped_files: vec![file, image]
                .into_iter()
                .map(|path| egui::DroppedFile {
                    path: Some(path),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        },
        |ctx| app.handle_file_drop(ctx),
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        app.receive();
        if let Some(Dialog::Task(task)) = &app.dialog {
            if task.draft.files.len() == 1 && task.draft.images.len() == 1 {
                assert_eq!(task.draft.files[0].name, "Notizen Grüße.txt");
                assert_eq!(task.draft.images[0].name, "Bild.png");
                assert!(task.dirty);
                break;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "Drop must reach the draft: {:?}",
            app.notices
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn question_groups_and_read_only_session_tabs_keep_stable_identity() {
    let mut app = fixture();
    let s = app.snapshot.clone().unwrap();
    let p = app.settings.project.unwrap();
    let groups = question_groups(&s, p, true);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups.values().next().unwrap().len(), 2);
    let c = &s.commands[0];
    app.open_session(p, c.session_root());
    app.open_session(p, c.session_root());
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.active_tab, 1);
    assert!(app.settings.pending.is_empty());
    app.tabs.clear();
    assert_eq!(s.commands[0].state, CommandState::Accepted);
}

#[test]
fn deferred_attachments_cannot_be_edited_or_resubmitted_as_empty_files() {
    let mut app = fixture();
    app.online = false;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.payloads_deferred = true;
    let ticket = &mut snapshot.tickets[0];
    ticket.files.push(PromptFile {
        name: "original.txt".into(),
        mime: "text/plain".into(),
        data: String::new(),
    });
    let id = ticket.id;
    ticket.draft = true;
    app.edit_task(id);
    assert!(
        app.dialog.is_none(),
        "Offline editing must never bypass server-side admission"
    );
    assert!(app.settings.pending.is_empty());
    assert!(app.settings.task_drafts.is_empty());
    assert!(
        app.task_loading.is_empty(),
        "Offline loading must not create a network request"
    );
}
