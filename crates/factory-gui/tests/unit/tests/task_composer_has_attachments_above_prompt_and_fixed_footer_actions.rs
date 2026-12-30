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
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(938.0, 560.0),
                )),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        );
    }
    let rect = |id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let tile = rect(egui::Id::new(("test-attachment-tile", "notizen.txt")));
    let prompt = rect(egui::Id::new("test-task-prompt"));
    let target = rect(egui::Id::new(("test-task-knowledge", id)));
    let add = rect(egui::Id::new((
        "test-icon-button",
        "Bilder und Dateien hinzufügen",
    )));
    assert!(ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((
        "test-icon-button", "Bild aus Zwischenablage einfügen",
    )))).is_none());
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
    assert!(
        target.right() < add.left() && add.right() < mcps.left()
    );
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
    let draw = |app: &mut App, dialog: &mut Dialog, events| ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(938.0, 560.0))),
            events,
            ..Default::default()
        },
        |ctx| { dialog.show(ctx, app); },
    );
    for pressed in [true, false] {
        let _ = draw(&mut app, &mut dialog, vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            },
        ]);
    }
    let _ = draw(&mut app, &mut dialog, vec![]);
    let Dialog::Task(task) = &dialog else { unreachable!() };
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
    let Some(Dialog::Task(task)) = app.dialog.take() else { unreachable!() };
    assert!(task.draft.include_project_knowledge);

    let mut saved = serde_json::to_value(task.draft).unwrap();
    saved["prompt"] = json!("Entwurf");
    for setting in [None, Some(false), Some(true)] {
        saved.as_object_mut().unwrap().remove("include_project_knowledge");
        if let Some(setting) = setting {
            saved["include_project_knowledge"] = json!(setting);
        }
        app.settings.task_drafts = vec![serde_json::from_value(saved.clone()).unwrap()];
        app.new_task();
        let Some(Dialog::Task(task)) = app.dialog.take() else { unreachable!() };
        assert_eq!(task.draft.prompt, "Entwurf");
        assert_eq!(task.draft.include_project_knowledge, setting.unwrap_or(false));
    }
}

#[test]
fn task_actions_wait_for_confirmation_then_toast_and_close_or_start_fresh() {
    for (action, draft, stays_open) in [("queue", false, false), ("new", false, true), ("draft", true, false), ("draft-new", true, true),
        ("chat-queue", false, false), ("chat-new", false, true), ("chat-draft", true, false)] {
        let direct = action.starts_with("chat-").then(CommandId::new);
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(INTENT_RUNNER_CAPABILITY.into());
        let selected = draft.then_some(snapshot.runners[0].id);
        app.online = true;
        app.settings.task_as_draft = draft;
        app.settings.task_keep_open = stays_open;
        let ctx = app.backend.context().clone();
        let project = app.settings.project.unwrap();
        let mut dialog = Dialog::task(app.server.clone(), project, None);
        let Dialog::Task(task) = &mut dialog else { unreachable!() };
        let task_id = task.id;
        task.direct_conversion = direct.map(|id| (id, None, false));
        task.draft.prompt = "Erste Aufgabe".into();
        task.draft.include_project_knowledge = false;
        task.draft.requested_runner = selected;
        task.draft.files.push(PromptFile::from_bytes("notiz.txt".into(), b"Anhang").unwrap());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0));
        let draw = |dialog: &mut Dialog, app: &mut App, events| {
            let mut closed = false;
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(screen), events, ..Default::default()
            }, |ctx| { closed = dialog.show(ctx, app); });
            (closed, output)
        };
        for _ in 0..4 {
            assert!(!draw(&mut dialog, &mut app, vec![]).0);
        }
        let button_id = egui::Id::new(("test-task-action", task_id, false));
        let button_rect = ctx.data_mut(|d| d.get_temp::<egui::Rect>(button_id)).unwrap();
        let modal_id = egui::Id::new(("factory-task", task_id));
        assert!((button_rect.width() - 200.0).abs() < 1.0, "{action}: {button_rect:?}");
        assert!(!draw(&mut dialog, &mut app, enter_events(egui::Modifiers::SHIFT)).0);
        assert!(app.settings.pending.is_empty());
        let Dialog::Task(task) = &dialog else { unreachable!() };
        assert_eq!(task.draft.prompt, "Erste Aufgabe\n");
        assert!(!draw(&mut dialog, &mut app, vec![]).0);
        if direct.is_some() {
            let mut labels = vec![];
            for shape in &draw(&mut dialog, &mut app, vec![]).1.shapes { shape_text(&shape.shape, &mut labels); }
            let expected = match (draft, stays_open) {
                (true, _) => crate::tr!("Entwurf"),
                (false, true) => crate::tr!("Einreihen & neu"),
                (false, false) => crate::tr!("Einreihen"),
            };
            assert!(labels.iter().any(|label| label == expected));
            assert!(!labels.iter().any(|label| label == crate::tr!("Archivieren")));
            for control in ["test-task-as-draft", "test-task-keep-open"] {
                assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((control, task_id)))).is_some());
            }
        }
        let dialog_rect = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let close_rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect"))).unwrap();
        let advanced_rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-advanced", task_id)))).unwrap();
        assert!(!draw(&mut dialog, &mut app, enter_events(egui::Modifiers::NONE)).0);
        assert_eq!(app.settings.pending.len(), 1, "{action}");
        assert!(app.notices.is_empty());
        let request = &app.settings.pending[0];
        let submission = if let Some(id) = direct {
            assert_eq!(request.path, format!("/v1/directs/{id}/finish/intent/none/without-changes"));
            &request.body["submission"]
        } else { &request.body };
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
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(!text.iter().any(|t| t == crate::tr!("Wird übertragen …")));
        if action == "queue" {
            for rect in [button_rect, close_rect, advanced_rect] {
                assert_hover_tooltip(&ctx, rect.center(), crate::tr!("Der Intent wird gerade übertragen."), |events| {
                    let (closed, output) = draw(&mut dialog, &mut app, events);
                    assert!(!closed);
                    output
                });
            }
        }
        assert!(!draw(&mut dialog, &mut app, click_events(close_rect.center())).0);
        assert!(!draw(&mut dialog, &mut app, click_events(advanced_rect.center())).0);
        assert!(matches!(&dialog, Dialog::Task(task) if !task.advanced));
        assert!(!draw(&mut dialog, &mut app, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]).0);
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].id, request_id);
        assert_eq!(app.settings.pending[0].body, original_body);
        if stays_open {
            app.backend.emit_for_test(crate::backend::Event::Request(
                request_id,
                Err(crate::backend::Failure { message: "Keine Bestätigung".into(), uncertain: true }),
            ));
            app.receive();
            let (closed, output) = draw(&mut dialog, &mut app, vec![]);
            assert!(!closed);
            let mut text = vec![];
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(!text.iter().any(|t| t == crate::tr!("Gespeicherte Anfrage wird automatisch abgeglichen.")));
            assert!(app.notices.is_empty(), "Automatic delivery recovery must not show an error toast");
            assert!(app.gui_log.iter().any(|(_, severity, message)|
                *severity == crate::diagnostics::Severity::Warn && message == "Keine Bestätigung"));
            assert!(app.delivery_waiting(request_id));
            assert_eq!(app.settings.pending.len(), 1);
            assert_eq!(app.settings.pending[0].id, request_id);
            assert_eq!(app.settings.pending[0].body, original_body);
            assert!(matches!(&dialog, Dialog::Task(task) if task.draft.prompt == "Erste Aufgabe\n"));
        }
        let (response, queued_notice) = if action == "queue" {
            (json!({}), crate::tr!("Aufgabe eingereiht."))
        } else {
            let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
            ticket.id = TicketId::new();
            ticket.key = "YOLO-8".into();
            ticket.draft = draft;
            ticket.status = if draft { TicketState::Draft } else { TicketState::Backlog };
            (json!(ticket), "Intent YOLO-8 eingereiht.")
        };
        app.backend.emit_for_test(crate::backend::Event::Request(request_id, Ok(response)));
        app.receive();
        let (closed, output) = draw(&mut dialog, &mut app, vec![]);
        assert_eq!(closed, !stays_open);
        assert!(app.settings.pending.is_empty());
        assert!(!app.delivery_waiting(request_id));
        assert_eq!(app.notices.len(), 1);
        assert_eq!(app.notices[0].0, if draft { crate::tr!("Entwurf gespeichert.") } else { queued_notice });
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert!(!text.iter().any(|t| t == "Aufgabe auf dem Server gespeichert."));
        if stays_open {
            let Dialog::Task(task) = &dialog else { unreachable!() };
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

#[test]
fn task_list_shows_only_one_tooltip_for_elided_title_and_prompt() {
    let mut app = fixture();
    app.online = true;
    let title = "Ein langer Titel für die Intentliste. ".repeat(12);
    let prompt = "Ein langer Prompt mit normalem Text. ".repeat(20);
    let ticket = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
    ticket.intent_title = Some(title.clone());
    ticket.prompt = Some(prompt.clone());

    let ctx = app.backend.context().clone();
    ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
    let mut draw = |events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = draw(vec![]);
    let output = draw(vec![]);
    let elided_label_center = |text| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(shape) if shape.galley.text() == text && shape.galley.elided => {
            Some(shape.visual_bounding_rect().center())
        }
        _ => None,
    }).expect("Expected an elided label in the list");

    for (pos, hovering_title) in [(elided_label_center(title.as_str()), true), (elided_label_center(prompt.as_str()), false)] {
        let _ = draw(vec![egui::Event::PointerMoved(pos)]);
        let mut output = draw(vec![]);
        for _ in 0..7 {
            output = draw(vec![]);
        }
        let mut text = vec![];
        for shape in output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        // The labels themselves paint once; only the hovered text is repeated in its tooltip.
        assert_eq!(text.iter().filter(|s| *s == &title).count(), if hovering_title { 2 } else { 1 });
        assert_eq!(text.iter().filter(|s| *s == &prompt).count(), if hovering_title { 1 } else { 2 });
    }
}

#[test]
fn task_list_shows_full_width_prompt_and_metadata_without_footer_actions() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        check_task_list_layout(size);
    }
}

fn check_task_list_layout(size: egui::Vec2) {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    app.online = true;
    let prompt = format!("{}\nLetzte Zeile", "Ein langer Prompt mit normalem Text. ".repeat(30));
    let ticket = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
    ticket.key = "TEST-1".into();
    ticket.intent_title = Some("Aufgabe Grüße".into());
    ticket.prompt = Some(prompt.clone());
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = snapshot.commands[0].id;
    snapshot.tickets[0].execution_command = Some(command);
    snapshot.token_totals.by_execution.insert(command, 1234);
    snapshot.token_totals.by_intent.insert(snapshot.tickets[0].id,1234);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    size,
                )),
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    for _ in 0..4 {
        let _ = draw(&mut app);
    }
    let output = draw(&mut app);
    let mut text = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(text.iter().any(|s| s == "Aufgabe Grüße"));
    let date = timestamp(app.snapshot.as_ref().unwrap().tickets[0].created_unix_ms);
    let footer = format!("0 Anhänge · {date}");
    assert!(text.contains(&footer), "{text:?}");
    assert!(text.iter().any(|s| s == "1.234 Tks"));
    assert!(!text.iter().any(|s| s == "Anzeigen"));
    assert!(!text.iter().any(|s| s == "OpenCode anzeigen"));
    for removed in [
        "Details",
        "Zur Frage",
        "aktualisiert",
        "Vollständiger Prompt",
        "Datei-Anhänge",
    ] {
        assert!(
            !text.iter().any(|s| s.contains(removed)),
            "{removed}: {text:?}"
        );
    }
    let s = app.snapshot.as_ref().unwrap();
    let id = s.tickets[0].id;
    let status_label = format!("TEST-1: {}", TicketState::ImplementationNeedsReply.label_de());
    assert!(text.contains(&status_label));
    let title = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-row-title", id))))
        .unwrap();
    let pills: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-row-pills", id)))).unwrap();
    let painted_text = |text: &str| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(shape) if shape.galley.text() == text => Some(shape),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing text: {text}"))
    };
    let reference = painted_text(&status_label).visual_bounding_rect();
    assert!(reference.right() < title.left() && reference.y_range().intersects(title.y_range()));
    assert!((painted_text("Aufgabe Grüße").pos.x - title.left()).abs() < 1.0);
    assert!(title.left() - reference.right() < 24.0, "title must follow the ticket number");
    let preview = painted_text(&prompt);
    let metadata = painted_text(&footer).visual_bounding_rect();
    assert_eq!(preview.galley.rows.len(), 3);
    assert_eq!(preview.galley.rows[2].glyphs.last().unwrap().chr, '…');
    assert_eq!(preview.galley.job.sections[0].format.font_id.size, 13.0);
    assert_eq!(painted_text("Aufgabe Grüße").galley.job.sections[0].format.font_id.size, 14.0);
    assert!(title.bottom() < preview.pos.y && preview.visual_bounding_rect().bottom() < metadata.top());
    assert!(preview.pos.x < reference.left());
    assert!((preview.pos.x + preview.galley.job.wrap.max_width - pills.right()).abs() < 1.0);
    assert!(title.right() <= pills.left() && title.y_range().intersects(pills.y_range()), "{title:?} {pills:?}");
    let card: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-card", id)))).unwrap();
    let milestone = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == egui_phosphor::regular::PLUGS_CONNECTED
            && card.contains_rect(text.visual_bounding_rect()) => Some(text.visual_bounding_rect()),
        _ => None,
    }).expect("Integration milestone inside the Intent card");
    assert!(metadata.right() < milestone.left());
    assert!(card.contains_rect(milestone) && card.bottom() - milestone.bottom() < 20.0);
    let (_, border, _, _) = crate::overview::intent_card_appearance(s, &s.tickets[0]);
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect == card && r.fill == crate::design::FLOW_TASK_FILL.gamma_multiply(0.8))),
        "Inactive Intent cards retain a slightly translucent fill");
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect == card && r.corner_radius == egui::CornerRadius::same(10) && r.stroke == egui::Stroke::new(1.0_f32, border))));
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect.left() == card.left() && r.rect.top() == card.top() + 12.0 && r.rect.width() == 3.0 && r.fill == border)));
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.commands.clear();
    s.streams.clear();
    s.questions.clear();
    let ticket = &mut s.tickets[0];
    ticket.execution_command = None;
    ticket.status = TicketState::Draft;
    ticket.draft = true;
    let draft_prompt = "\r\nErste Zeile\r\n \t\r\n  Zweite Zeile\r\n\r\nDritte Zeile\r\n";
    ticket.prompt = Some(draft_prompt.into());
    s.editable_tasks.clear();
    app.task_filter = TaskBucket::Draft.index();
    for _ in 0..3 {
        let _ = draw(&mut app);
    }
    let output = draw(&mut app);
    text.clear();
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(text.contains(&format!("TEST-1: {}", crate::tr!("Entwurf"))));
    assert!(!text.iter().any(|s| s == "Bearbeiten" || s == "Einreihen"));
    assert!(text.iter().any(|s| s == "1.234 Tks"),
        "Returning an Intent to draft must retain its lifetime token total");
    assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].prompt.as_deref(), Some(draft_prompt));
    let mut compact_preview_visible = false;
    for shape in &output.shapes {
        if let egui::epaint::Shape::Text(shape) = &shape.shape {
            if shape.galley.text() == "Erste Zeile\n  Zweite Zeile\nDritte Zeile" {
                assert_eq!(shape.galley.rows.len(), 3);
                assert!(!shape.galley.elided);
                compact_preview_visible = true;
            }
        }
    }
    assert!(compact_preview_visible && text.contains(&footer));
    assert!(!text.iter().any(|s| s == "OpenCode anzeigen"));
    assert!(
        app.settings.pending.is_empty(),
        "Rendering must not reserve or release tasks"
    );
}

#[test]
fn failed_intent_can_be_deleted_from_its_detail_menu_with_confirmation() {
    check_intent_trash(CommandState::Failed);
}

#[test]
fn blocked_publication_offers_delete_without_retry() {
    check_intent_trash(CommandState::Succeeded);
}

#[test]
fn waiting_input_offers_delete_without_an_answer() {
    check_intent_trash(CommandState::Accepted);
}

fn check_intent_trash(state: CommandState) {
    let publication_blocked = state == CommandState::Succeeded;
    let mut app = fixture();
    app.online = true;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    if publication_blocked {
        s.server_capabilities.push(factory_protocol::DELETE_INACTIVE_TASK_CAPABILITY.into());
        let command = &mut s.commands[0];
        command.state = CommandState::Succeeded;
        let mut agent = command.agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\nProject checkout dirty");
        command.result = Some(CommandOutput::Agent { agent: agent.clone() });
        command.agent_progress = Some(agent);
    } else {
        s.commands[0].state = state;
        if state == CommandState::Accepted {
            s.server_capabilities.push(factory_protocol::DELETE_TASK_CAPABILITY.into());
            s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
        }
    }
    s.tickets[0].status = TicketState::RecoveryQueued;
    s.tickets[0].execution_command = Some(s.commands[0].id);
    if publication_blocked {
        assert!(!retryable_task(s, &s.tickets[0]));
    }
    let id = s.tickets[0].id;
    let ctx = app.backend.context().clone();
    ctx.style_mut(|style| style.animation_time = 0.0);
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let rect = |which| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((which, id)))).unwrap();
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-detail-delete", id)))).is_none());
    let _ = draw(&mut app, click_events(rect("test-task-card").left_center() + egui::vec2(6.0, 0.0)));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
    let _ = draw(&mut app, click_events(more.center()));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let trash = rect("test-task-detail-delete");
    if state == CommandState::Failed {
        assert_server_compatibility_tooltip(&ctx, trash.center(), |events| draw(&mut app, events));
        let _ = draw(&mut app, click_events(trash.center()));
        assert!(app.dialog.is_none());
        assert!(app.settings.pending.is_empty());
        assert_eq!(app.tabs.len(), 1);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(DELETE_FAILED_TASK_CAPABILITY.into());
        let delete_id = egui::Id::new(("test-task-detail-delete", id));
        ctx.data_mut(|d| d.remove::<egui::Rect>(delete_id));
        let _ = draw(&mut app, vec![]);
        if ctx.data(|d| d.get_temp::<egui::Rect>(delete_id)).is_none() {
            let _ = draw(&mut app, click_events(more.center()));
        }
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    }
    let _ = draw(&mut app, click_events(rect("test-task-detail-delete").center()));
    assert!(matches!(app.dialog, Some(Dialog::Form(_))));
    assert!(app.settings.pending.is_empty());
    let draw_dialog = |app: &mut App| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        ..Default::default()
    }, |ctx| app.draw_dialog(ctx));
    let _ = draw_dialog(&mut app);
    let output = draw_dialog(&mut app);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line.contains("Dateien bleiben erhalten")), "{text:?}");
    assert!(text.iter().any(|line| line == crate::tr!("Löschen")), "{text:?}");
    assert!(text.iter().any(|line| line == crate::tr!("Abbrechen")), "{text:?}");
}

#[test]
fn task_buckets_open_the_intent_view_or_draft_editor() {
    for (bucket, state) in [
        (TaskBucket::Current, TicketState::ImplementationNeedsReply),
        (TaskBucket::Current, TicketState::DiscussionQueued),
        (TaskBucket::Draft, TicketState::Draft),
        (TaskBucket::Archive, TicketState::Done),
        (TaskBucket::Archive, TicketState::Cancelled),
    ] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let id = s.tickets[0].id;
        let draft = state == TicketState::Draft;
        let no_run = matches!(state, TicketState::Draft | TicketState::DiscussionQueued | TicketState::Cancelled);
        s.tickets[0].draft = draft;
        s.tickets[0].status = state;
        if no_run {
            s.tickets[0].execution_command = None;
            s.commands.clear();
            s.streams.clear();
            s.questions.clear();
        }
        if state == TicketState::Done {
            s.questions.clear();
            s.commands[0].state = CommandState::Succeeded;
            s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        }
        app.task_filter = bucket.index();
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(820.0, 560.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            )
        };
        for _ in 0..4 {
            let _ = draw(&mut app, vec![]);
        }
        let rect: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-card", id)))).unwrap();
        let pos = rect.left_center() + egui::vec2(6.0, 0.0);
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
        if draft {
            assert!(matches!(app.dialog, Some(Dialog::TaskEditing { id: edited, enqueue: false, .. }) if edited == id));
            assert!(app.detail.is_none());
            continue;
        }
        assert!(app.dialog.is_none());
        assert!(app.settings.pending.is_empty());
        let tab = &app.tabs[app.active_tab - 1];
        assert_eq!(tab.intent, Some(id));
        assert_eq!(tab.awaiting_session, no_run);
        let more = egui::Id::new("test-session-more");
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
            ctx.data_mut(|d| d.remove::<egui::Rect>(more));
            for _ in 0..4 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| app.draw_shell(ctx));
            }
            assert!(ctx.data(|d| d.get_temp::<egui::Rect>(more)).is_some());
        }
        assert!(app.settings.pending.is_empty());
        assert!(app.settings.task_drafts.is_empty());
    }
}
