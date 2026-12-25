#[test]
fn log_is_reachable_without_a_connection_and_stays_open_on_connection_loss() {
    use crate::backend::Event;

    let mut app = fixture();
    let snapshot = app.snapshot.take().unwrap();
    app.online = false;
    app.settings.project = None;
    let error = "Factory connection refused";
    app.backend.emit_for_test(Event::Snapshot(Err(error.into())));
    app.receive();

    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let assert_log = |app: &mut App, messages: &[&str]| {
        for _ in 0..3 { let _ = render(app, vec![]); }
        let output = render(app, vec![]);
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert_eq!(app.page(), Page::Diagnostics);
        for message in messages {
            assert!(text.iter().any(|line| line.contains(message)), "{text:?}");
        }
    };

    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let log: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-factory-navigation", Page::Diagnostics)))).unwrap();
    let _ = render(&mut app, click_events(log.center()));
    assert_log(&mut app, &[error]);
    assert!(!app.events_loading, "Opening the log offline must not start a history request");

    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.as_ref().clone())));
    app.receive();
    assert!(app.online);
    app.events.push(FactoryEvent { sequence: 1, kind: "command.created".into(),
        aggregate_id: "cached-event".into(), created_unix_ms: 1, payload: json!({}) });
    let lost = "Factory connection lost";
    app.backend.emit_for_test(Event::Snapshot(Err(lost.into())));
    app.receive();
    assert!(!app.online);
    assert_log(&mut app, &[lost, "cached-event"]);

    app.set_page(Page::Tasks);
    app.navigate(Target::Diagnose(None));
    assert_log(&mut app, &[lost]);
}

#[test]
fn open_project_menu_explains_why_actions_need_a_selected_project() {
    let mut app = fixture();
    app.settings.project = None;
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..4 { let _ = render(&mut app, vec![]); }
    let (_, menu): (egui::Rect, egui::Rect) = ctx.data(|d| d.get_temp(egui::Id::new("test-project-controls"))).unwrap();
    let _ = render(&mut app, click_events(menu.center()));
    for _ in 0..4 { let _ = render(&mut app, vec![]); }
    let [_, settings, pause, usage, delete]: [egui::Rect; 5] =
        ctx.data(|d| d.get_temp(egui::Id::new("test-project-menu-rows"))).unwrap();
    let local_copy: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-project-menu-local-copy"))).unwrap();
    for row in [settings, local_copy, pause, usage, delete] {
        assert_hover_tooltip(&ctx, row.center(), crate::tr!("Wähle zuerst ein Projekt aus."), |events| render(&mut app, events));
    }
    let _ = render(&mut app, click_events(delete.center()));
    assert!(app.dialog.is_none());
    assert!(app.settings.pending.is_empty());
}

#[test]
fn local_copy_menu_opens_compact_dialog_with_safe_folder_actions() {
    use crate::backend::Event;

    for size in [egui::vec2(520.0, 360.0), egui::vec2(1440.0, 900.0)] {
        let mut app = fixture();
        app.backend.use_manual_snapshots_for_test();
        let project = app.settings.project.unwrap();
        let ctx = app.backend.context().clone();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(screen), events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
        let choose = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-local-copy-choose"))).unwrap();
        let confirm = || ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-local-copy-confirm"))).unwrap();
        let text_in = |output: egui::FullOutput, label: &str| {
            let mut text = vec![];
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|line| line.contains(label)), "Missing {label}: {text:?}");
        };
        for _ in 0..4 { let _ = render(&mut app, vec![]); }
        let (_, menu): (egui::Rect, egui::Rect) = ctx.data(|d| d.get_temp(egui::Id::new("test-project-controls"))).unwrap();
        let _ = render(&mut app, click_events(menu.center()));
        for _ in 0..3 { let _ = render(&mut app, vec![]); }
        let row = rect("test-project-menu-local-copy");
        let [_, settings, ..]: [egui::Rect; 5] = ctx.data(|d| d.get_temp(egui::Id::new("test-project-menu-rows"))).unwrap();
        assert_eq!((row.left(), row.width()), (settings.left(), settings.width()));
        let _ = render(&mut app, click_events(row.center()));
        assert!(matches!(app.dialog, Some(Dialog::LocalCopy { project: id, confirm_remove: false }) if id == project));
        assert!(app.local_copy_picker.is_none());
        for _ in 0..3 { let _ = render(&mut app, vec![]); }
        text_in(render(&mut app, vec![]), crate::tr!("Keine lokale Kopie registriert"));
        assert!(!choose().1, "A server without sync-target support cannot configure a folder");
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.protocol_version = PROTOCOL_VERSION;
        snapshot.server_capabilities.push(project_sync::TARGETS_CAPABILITY.into());
        let _ = render(&mut app, vec![]);
        assert!(choose().1);
        let _ = render(&mut app, click_events(choose().0.center()));
        assert_eq!(app.local_copy_picker, Some((app.server.clone(), project)));
        let _ = render(&mut app, vec![]);
        assert!(!choose().1);
        app.backend.emit_for_test(Event::LocalCopyFolder(project, None));
        app.receive();
        assert!(app.settings.local_copies.is_empty());
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, click_events(choose().0.center()));
        let path = "/home/test/Projekt mit Leerzeichen";
        app.backend.emit_for_test(Event::LocalCopyFolder(project, Some(path.into())));
        app.receive();
        assert_eq!(app.settings.local_copies[0].path, path);
        text_in(render(&mut app, vec![]), path);

        let _ = render(&mut app, click_events(rect("test-local-copy-remove").center()));
        text_in(render(&mut app, vec![]), crate::tr!("Entfernt nur die Zuordnung. Dateien bleiben erhalten."));
        let bounds = rect("test-local-copy-bounds");
        let body = rect("test-local-copy-body");
        let (remove, cancel) = confirm();
        let close = rect("test-dialog-close-rect");
        assert!(screen.shrink(30.0).contains_rect(bounds), "{screen:?} vs {bounds:?}; body {body:?}, close {close:?}, remove {remove:?}");
        assert!(bounds.height() < 260.0 && bounds.width() <= 490.0, "{bounds:?}");
        assert!(bounds.contains_rect(close) && bounds.contains_rect(remove));
        assert!((12.0..55.0).contains(&(remove.top() - body.bottom())), "{body:?} vs {remove:?}");
        let _ = render(&mut app, click_events(cancel.center()));
        assert_eq!(app.settings.local_copies[0].path, path);
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, click_events(rect("test-local-copy-remove").center()));
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, click_events(confirm().0.center()));
        assert!(app.settings.local_copies.is_empty());
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, click_events(rect("test-dialog-close-rect").center()));
        assert!(app.dialog.is_none());
    }
}

#[test]
fn offline_task_editor_prepares_locally_with_attachments_and_keeps_closed_edits() {
    let mut app = fixture();
    app.online = false;
    app.new_task();
    let Some(Dialog::Task(task)) = &mut app.dialog else { panic!("Expected local task editor") };
    task.draft.prompt = "Offline vorbereiten".into();
    let file = PromptFile::from_bytes("notizen.txt".into(), b"offline notes").unwrap();
    task.draft.files = vec![file.clone()];
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| {
        app.draw_shell(ctx);
        if let Some(mut dialog) = app.dialog.take() {
            if !dialog.show(ctx, app) { app.dialog = Some(dialog); }
        }
    });
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let output = render(&mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|t| t == "Entwurf" || t == "Entwurf & neu" || t == egui_phosphor::regular::FLOPPY_DISK));
    let _ = render(&mut app, vec![egui::Event::Key {
        key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
    }]);
    let _ = render(&mut app, vec![]);
    assert!(app.dialog.is_none());
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.settings.offline_tasks.len(), 1);
    let saved = app.settings.offline_tasks[0].clone();
    assert_eq!(saved.draft.prompt, "Offline vorbereiten");
    assert_eq!(saved.draft.files, vec![file]);
    app.edit_offline_task(saved.id);
    let Some(Dialog::Task(task)) = &mut app.dialog else { panic!("Expected local task editor") };
    task.draft.prompt = "Überarbeitung bleibt erhalten".into();
    app.dialog.take().unwrap().persist_drafts(&mut app);
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    app.online = true;
    app.sync_offline_tasks(false);
    assert!(app.settings.pending.is_empty(), "Unfinished edits must not be uploaded");
    app.edit_offline_task(saved.id);
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if task.draft.prompt == "Überarbeitung bleibt erhalten"));
}

#[test]
fn offline_tasks_sync_only_to_their_factory_as_drafts_and_retry_the_same_request() {
    use crate::backend::{Event, Failure};
    let mut app = fixture();
    let snapshot = app.snapshot.clone().unwrap();
    app.online = false;
    let Dialog::Task(mut task) = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None) else { unreachable!() };
    task.draft.prompt = "Dauerhafte Offline-Aufgabe".into();
    task.draft.files.push(PromptFile::from_bytes("anhang.txt".into(), b"keep me").unwrap());
    let id = app.save_offline_task(None, task.draft.clone()).unwrap();
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    let server = app.server.clone();
    app.server = "http://another-factory:7432".into();
    app.online = true;
    app.sync_offline_tasks(false);
    assert!(app.settings.pending.is_empty());
    app.server = server;
    app.online = false;
    app.backend.emit_for_test(Event::Snapshot(Ok((*snapshot).clone())));
    app.receive();
    assert_eq!(app.settings.pending.len(), 1);
    let pending = app.settings.pending[0].clone();
    assert_eq!(pending.body["submission"]["draft"], true);
    assert_eq!(pending.body["submission"]["task"]["request_id"], json!(id));
    assert_eq!(pending.body["submission"]["files"], json!(task.draft.files));
    let mut another = Dialog::task(app.server.clone(), task.draft.project, None);
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| { another.show(ctx, &mut app); });
    assert!(matches!(&another, Dialog::Task(editor) if editor.request.is_none()),
        "An offline upload must not lock an unrelated new-task editor");
    // The durable journal can be written just before the sync reference.
    // Recover that crash boundary without creating another submission.
    app.settings.offline_tasks[0].sync_request = None;
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    app.sync_offline_tasks(false);
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.offline_tasks[0].sync_request, Some(pending.id));
    app.backend.emit_for_test(Event::Request(pending.id, Err(Failure { message: "HTTP technical diagnostic".into(), uncertain: true })));
    app.receive();
    assert_eq!(app.settings.offline_tasks.len(), 1);
    assert_eq!(app.settings.pending.len(), 1);
    app.sync_offline_tasks(true);
    assert_eq!(app.settings.pending[0].body, pending.body);
    assert_eq!(app.settings.offline_tasks[0].sync_request, Some(pending.id));
    // Even a nominal 200 must not remove data unless it confirms the draft.
    app.backend.emit_for_test(Event::Request(pending.id, Ok(json!({"unexpected": true}))));
    app.receive();
    assert_eq!(app.settings.offline_tasks.len(), 1);
    assert_eq!(app.settings.pending.len(), 1);
    let mut ticket = snapshot.tickets[0].clone();
    ticket.id = TicketId::new();
    ticket.draft = true;
    ticket.status = TicketState::Draft;
    ticket.prompt = Some(task.draft.prompt);
    ticket.images = task.draft.images;
    ticket.files = task.draft.files;
    app.backend.emit_for_test(Event::Request(pending.id, Ok(json!(ticket))));
    app.receive();
    assert!(app.settings.offline_tasks.is_empty());
    assert!(app.settings.pending.is_empty());
    assert!(app.snapshot.as_ref().unwrap().tickets.iter().any(|t| t.id == ticket.id && t.draft));
}

#[test]
fn offline_tasks_keep_missing_projects_and_definite_rejections_locally() {
    use crate::backend::{Event, Failure};
    let mut app = fixture();
    let Dialog::Task(mut task) = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None) else { unreachable!() };
    task.draft.prompt = "Bleibt lokal".into();
    let id = app.save_offline_task(None, task.draft.clone()).unwrap();
    let projects = app.snapshot.as_ref().unwrap().projects.clone();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.clear();
    app.sync_offline_tasks(false);
    assert!(app.settings.pending.is_empty());
    assert!(app.settings.offline_tasks[0].sync_error.is_some());
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects = projects;
    app.settings.offline_tasks[0].sync_error = None;
    app.sync_offline_tasks(false);
    let request = app.settings.pending[0].id;
    app.backend.emit_for_test(Event::Request(request, Err(Failure { message: "Forbidden HTTP details".into(), uncertain: false })));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.settings.offline_tasks[0].id, id);
    assert!(app.settings.offline_tasks[0].sync_request.is_none());
    assert!(app.settings.offline_tasks[0].sync_error.is_some());
    app.sync_offline_tasks(false);
    assert!(app.settings.pending.is_empty(), "Definite rejections must not loop");
    assert!(app.action_errors.iter().any(|(_, e)| e.contains("Forbidden HTTP details")));
    assert!(!app.notices.iter().any(|toast| toast.0.contains("Forbidden HTTP")));
}

#[test]
fn native_image_drop_and_clipboard_target_work_in_an_open_session() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).manual_sessions.push(root);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    for _ in 0..3 { let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx)); }
    let target = app.clipboard_image_target().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("session.png");
    image::RgbaImage::new(2, 2).save(&image).unwrap();
    let _ = ctx.run(egui::RawInput {
        dropped_files: vec![egui::DroppedFile { path: Some(image), ..Default::default() }],
        ..Default::default()
    }, |ctx| app.handle_file_drop(ctx));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while app.session_prompts[&root].draft.images.is_empty() && std::time::Instant::now() < deadline {
        app.receive();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.session_prompts[&root].draft.images.len(), 1);
    assert_eq!(app.session_prompts[&root].draft.images[0].name, "session.png");
    assert_eq!(app.session_prompts[&root].id, target);
    app.dialog = Some(Dialog::ConnectionInfo);
    assert_eq!(app.clipboard_image_target(), None, "Do not paste into a session behind another modal");
    app.dialog = None;
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_eq!(restored.draft.images.len(), 1);
}

#[test]
fn toasts_use_pill_colors_and_the_originating_project_logo() {
    use crate::app::{ToastKind, AMBER, BLUE, GREEN, PURPLE, RED};
    fn has_stroke(shape: &egui::Shape, color: egui::Color32) -> bool {
        match shape {
            egui::Shape::Rect(rect) => rect.stroke.color == color,
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| has_stroke(shape, color)),
            _ => false,
        }
    }
    let mut app = fixture();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(128, 128).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let logo = ProjectLogo::from_png(png.get_ref()).unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut other_project = snapshot.projects[0].clone();
    other_project.id = ProjectId::new();
    other_project.logo = Some(logo.clone());
    let project = other_project.id;
    snapshot.projects.push(other_project);
    let ctx = app.backend.context().clone();
    for (index, (title, kind, color)) in [
        ("Hinweis", ToastKind::Info, BLUE),
        ("Antwort erforderlich", ToastKind::Action, PURPLE),
        ("Warnung", ToastKind::Warning, AMBER),
        ("Aufgabe abgeschlossen", ToastKind::Success, GREEN),
        ("Aufgabe fehlgeschlagen", ToastKind::Error, RED),
    ].into_iter().enumerate() {
        app.notices.clear();
        app.project_notice(kind, Some(project), title);
        assert_eq!(app.notices[0].2, kind);
        assert_eq!(app.notices[0].3.as_ref().and_then(|(logo, _)| logo.as_ref()), Some(&logo));
        let time = (index * 2) as f64;
        let _ = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| app.draw_toasts(ctx));
        let output = ctx.run(egui::RawInput { time: Some(time + 1.0), ..Default::default() }, |ctx| app.draw_toasts(ctx));
        assert!(output.shapes.iter().any(|shape| has_stroke(&shape.shape, color)), "{kind:?}: missing status color");
    }
    app.notices.clear();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.last_mut().unwrap().logo = None;
    app.project_notice(ToastKind::Info, Some(project), "Without uploaded logo");
    let (_, name) = app.notices[0].3.as_ref().unwrap();
    let initial = name.trim().chars().next().unwrap().to_uppercase().collect::<String>();
    let _ = ctx.run(egui::RawInput { time: Some(12.0), ..Default::default() }, |ctx| app.draw_toasts(ctx));
    let output = ctx.run(egui::RawInput { time: Some(13.0), ..Default::default() }, |ctx| app.draw_toasts(ctx));
    let mut text = vec![];
    for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.contains(&initial));
    app.notice("Global notice");
    assert!(app.notices.last().unwrap().3.is_none());
}

#[test]
fn pending_delivery_does_not_repeat_question_toasts_and_recovery_opens_in_intent_tab() {
    use crate::app::ToastKind;
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let (ticket, command, question) = {
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.tickets[0].status=TicketState::HandoffBlocked;
        let ticket = snapshot.tickets[0].id;
        let command = snapshot.commands[0].id;
        snapshot.questions[0].orchestration_note = QUESTION_AUTOMATION_PENDING.into();
        snapshot.questions[1].state = QuestionState::AnswerQueued;
        snapshot.intent_problems = vec![
            IntentProblem { ticket_id: ticket, command_id: command, reason: "Entscheidung zur Zielversion erforderlich".into(), solution: Some(IntentSolution::ContinueSession), mcp: None },
            IntentProblem { ticket_id: ticket, command_id: CommandId::new(), reason: "Alter Lauf".into(), solution: None, mcp: None },
        ];
        (ticket, command, snapshot.questions[0].id)
    };
    let snapshot = app.snapshot.as_ref().unwrap();
    assert_eq!(active_intent_problems(snapshot, project).count(), 1);
    let event = |id, kind: &str, question_id| Notification {
        id, kind: kind.into(), title: "Test".into(), project_id: Some(project), command_id: Some(command),
        question_id, ticket_id: Some(ticket), created_unix_ms: 0, read: false,
    };
    let problem = event(3, INTENT_ATTENTION_EVENT, None);
    assert!(matches!(app.notification_target(&problem), Some(Target::IntentProblem(p, t)) if p == project && t == ticket));
    let entries = vec![problem, event(2, "question.created", Some(question)), event(1, "command.updated", None)];
    app.notifications_initialized = true;
    for _ in 0..2 {
        app.backend.emit_for_test(crate::backend::Event::Notifications(
            Ok(NotificationPage { entries: entries.clone(), unread: 3, next_before: None }), false));
        app.receive();
    }
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].2, ToastKind::Action);
    let ctx = app.backend.context().clone();
    app.navigate(Target::IntentProblem(project, ticket));
    let active = &app.tabs[app.active_tab - 1];
    assert_eq!(active.intent, Some(ticket));
    assert_eq!(active.phase_log, Some("intent"));
    assert!(app.dialog.is_none(), "Opening the Intent must not open a recovery dialog");
    let output = ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let mut labels = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut labels);
    }
    assert_eq!(app.tabs[app.active_tab - 1].phase_log, Some("intent"));
    assert!(labels.iter().any(|label| label.contains("Entscheidung zur Zielversion erforderlich")));
    assert!(labels.iter().any(|label| label == crate::tr!("Lösung annehmen")),
        "The recovery action must be visible in the Intent tab without opening the header menu");
    assert!(!labels.iter().any(|label| label.contains("Alter Lauf")));
    let _ = ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect: egui::Rect = ctx.data(|data| data.get_temp(egui::Id::new(("test-intent-recovery-accept", ticket)))).unwrap();
    let _ = ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events: click_events(rect.center()), ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    assert!(app.dialog.is_some());
    assert!(app.settings.pending.is_empty(), "Opening the confirmation must not submit the solution");
    let draw_dialog = |app: &mut App, events| {
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            events, ..Default::default()
        }, |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
    };
    for _ in 0..3 { draw_dialog(&mut app, vec![]); }
    let confirm: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-inbox-solution-confirm"))).unwrap();
    draw_dialog(&mut app, click_events(confirm.center()));
    assert_eq!(app.settings.pending.len(), 1);
    let pending = &app.settings.pending[0];
    assert_eq!(pending.path, format!("/v1/tasks/{ticket}/accept-solution"));
    assert_eq!(pending.body["previous_command"], json!(command));
    assert!(pending.body.get("solution").is_none(), "The server selects the recorded action");
}

#[test]
fn accepted_attachments_return_keyboard_focus_to_the_intent_and_session_prompts() {
    use crate::backend::{Event, InputAttachment};

    for session in [false, true] {
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
        let project = app.settings.project.unwrap();
        let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).manual_sessions.push(root);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        if session { app.open_session(project, root); } else { app.new_task(); }
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
                events, ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
        };
        for _ in 0..4 { draw(&mut app, vec![]); }
        let target = app.clipboard_image_target().unwrap();
        let editor_id = || ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
        let original_id = editor_id();

        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let image = PromptImage::from_bytes("screenshot.png".into(), png.get_ref()).unwrap();
        let file = PromptFile::from_bytes("notes.txt".into(), b"Anhang").unwrap();
        for (attachment, text) in [(InputAttachment::Image(image), "a"), (InputAttachment::File(file), "b")] {
            ctx.memory_mut(|m| m.surrender_focus(original_id));
            app.backend.emit_for_test(Event::Attachment(target, Ok(attachment)));
            app.receive();
            draw(&mut app, vec![]);
            assert_eq!(editor_id(), original_id, "Attachments must not change the editor ID");
            assert!(ctx.memory(|m| m.has_focus(original_id)), "The prompt must regain focus without a click");
            draw(&mut app, vec![egui::Event::Text(text.into())]);
        }
        let draft = if session { &app.session_prompts[&root].draft } else {
            let Some(Dialog::Task(task)) = &app.dialog else { unreachable!() };
            &task.draft
        };
        assert_eq!(draft.prompt, "ab");
        assert_eq!((draft.images.len(), draft.files.len()), (1, 1));
    }
}

#[test]
fn question_answer_receipt_updates_intent_status_before_the_next_snapshot() {
    let mut app = fixture();
    let mut original = app.snapshot.as_deref().unwrap().clone();
    original.questions.truncate(1);
    original.tickets[0].status = TicketState::ImplementationNeedsReply;
    let mut answer = original.questions[0].clone();
    app.snapshot = Some(Arc::new(original.clone()));
    let status = |app: &App| {
        let s = app.snapshot.as_ref().unwrap();
        task_status(s, &s.tickets[0])
    };
    assert_eq!(status(&app), TicketState::ImplementationNeedsReply.label_de());
    let request_id = RequestId::new();
    let id = app.write(
        crate::tr!("Frage beantworten"), "POST", format!("/v1/questions/{}/answer", answer.id),
        json!({"request_id":request_id,"answer":{}}),
    );
    answer.answer_request = Some(request_id);
    answer.answer = Some(json!({}));
    answer.state = QuestionState::AnswerQueued;
    answer.update_seq.0 += 1;
    app.backend.emit_for_test(crate::backend::Event::Request(id, Ok(json!(answer))));
    app.receive();
    assert_eq!(status(&app), TicketState::ImplementationNeedsReply.label_de());

    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(original.clone())));
    app.receive();
    assert_eq!(status(&app), TicketState::ImplementationNeedsReply.label_de());
    answer.state = QuestionState::Answered;
    answer.update_seq.0 += 1;
    original.questions[0] = answer;
    original.tickets[0].status = TicketState::InProgress;
    original.event_cursor += 1;
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(original.clone())));
    app.receive();
    assert_eq!(status(&app), TicketState::InProgress.label_de());

    original.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Unknown;
    original.tickets[0].status = TicketState::ImplementationWaitingRunner;
    original.event_cursor += 1;
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(original)));
    app.receive();
    assert_eq!(status(&app), TicketState::ImplementationWaitingRunner.label_de());
}

#[test]
fn discussion_status_shows_when_the_current_turn_needs_a_reply() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.truncate(1);
    s.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
    let spec = s.commands[0].agent_spec.as_mut().unwrap();
    spec.discussion = true;
    spec.read_only = true;

    let assert_status = |s: &Snapshot, label| {
        assert_eq!(task_display_status(s, &s.tickets[0]), label);
        assert_eq!(crate::overview::intent_status_label(s, &s.tickets[0]), label);
        assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    };
    let input = crate::model::intent_status_label(TicketState::DiscussionNeedsReply);
    let running = TicketState::DiscussionRunning.label_de();
    assert_eq!(crate::views::pill_status_color(input), crate::app::PURPLE);
    assert_eq!(visible_routing_note(&s.tickets[0]), None);

    let question = s.questions.pop().unwrap();
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running); // WaitingInput can arrive before the question.
    assert!(!command_waits_for_answer(s, &s.commands[0]));
    s.questions.push(question);
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert!(visible_question(&s.questions[0]));
    assert_status(s, input);
    s.questions[0].orchestration_note = QUESTION_AUTOMATION_PENDING.into();
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert!(!visible_question(&s.questions[0]));
    assert_status(s, running);
    s.questions[0].orchestration_note.clear();
    s.questions[0].state = QuestionState::Rejected;
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert_status(s, input);
    s.questions[0].state = QuestionState::AnswerQueued;
    assert_status(s, input);
    s.questions[0].state = QuestionState::Unknown;
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running); // No saved answer means there is no delivery to confirm.
    s.questions[0].answer = Some(json!({"value":"saved"}));
    s.tickets[0].status = TicketState::DiscussionWaitingRunner;
    assert_status(s, TicketState::DiscussionWaitingRunner.label_de());
    let mut open = s.questions[0].clone();
    open.id = QuestionId::new();
    open.state = QuestionState::Pending;
    open.answer = None;
    s.questions.push(open);
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert_status(s, input);
    s.questions.pop();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running);
    s.runners[0].connection = ConnectionState::Unreachable;
    assert_status(s, crate::tr!("Wartet auf Runner"));
    assert_eq!(s.tickets[0].status, TicketState::DiscussionRunning,
        "the live Runner blocker changes presentation, not the canonical Intent state");
    assert!(intent_status_description(s, &s.tickets[0]).contains("Test-Runner"));
    s.runners[0].connection = ConnectionState::Online;
    assert_status(s, running);
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    s.tickets[0].status = TicketState::DiscussionNeedsDecision;
    assert_status(s, crate::model::intent_status_label(TicketState::DiscussionNeedsDecision));
    assert!(!command_waits_for_answer(s, &s.commands[0]));

    // Answering an earlier Form does not approve the current proposal.
    let mut previous_question = s.questions.pop().unwrap();
    previous_question.state = QuestionState::Answered;
    s.questions.push(previous_question.clone());
    assert_status(s, crate::model::intent_status_label(TicketState::DiscussionNeedsDecision));
    s.questions.clear();

    previous_question.state = QuestionState::Pending;
    s.questions.push(previous_question);
    let mut follow_up = s.commands[0].clone();
    follow_up.id = CommandId::new();
    follow_up.state = CommandState::Pending;
    follow_up.agent_progress = None;
    s.tickets[0].execution_command = Some(follow_up.id);
    s.tickets[0].status = TicketState::DiscussionQueued;
    s.commands.push(follow_up);
    assert_status(s, TicketState::DiscussionQueued.label_de());
    s.tickets[0].execution_command = None;
    s.tickets[0].status = TicketState::Backlog;
    assert_status(s, crate::tr!("Eingereiht"));
    s.tickets[0].execution_command = Some(s.commands[0].id);
    s.tickets[0].status = TicketState::Done;
    assert_eq!(task_display_status(s, &s.tickets[0]), crate::tr!("Abgeschlossen"));
}

#[test]
fn new_intent_sdl_shift_enter_inserts_newline_and_enter_queues_the_full_prompt() {
    use sdl3::keyboard::{Keycode, Mod};
    let mut app = fixture();
    app.online = true;
    app.new_task();
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| {
        app.draw_shell(ctx);
        if let Some(mut dialog) = app.dialog.take() {
            if !dialog.show(ctx, app) { app.dialog = Some(dialog); }
        }
    });
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let target = app.clipboard_image_target().unwrap();
    let prompt = format!("{}Letzte Anforderung.", "Details: ä, ö, ü.\n".repeat(3_000));
    let _ = render(&mut app, crate::native::clipboard_text_events(target, prompt.clone()));
    let enter = |mods, repeat| crate::native::enter_key_events(Keycode::Return, mods, repeat);
    let _ = render(&mut app, enter(Mod::LSHIFTMOD, false));
    let prompt = format!("{prompt}\n");
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if task.draft.prompt == prompt));
    let _ = render(&mut app, enter(Mod::NOMOD, true));
    assert!(app.settings.pending.is_empty(), "Shift+Enter and orphaned auto-repeat must not submit");
    let _ = render(&mut app, enter(Mod::NOMOD, false));
    let [request] = app.settings.pending.as_slice() else { panic!("Expected one queued intent") };
    let body = match request.path.as_str() {
        "/v1/tasks/submit" => &request.body,
        "/v1/tasks/submit-with-model" => &request.body["submission"],
        path => panic!("Unexpected intent endpoint {path}"),
    };
    assert_eq!(body["task"]["prompt"].as_str(), Some(prompt.as_str()));
    assert_eq!(body["draft"], false);
}

fn manual_command_receipt(previous: &RunnerCommand, prompt: &str) -> RunnerCommand {
    let mut command = previous.clone();
    command.id = CommandId::new();
    command.created_unix_ms = previous.created_unix_ms + 1;
    command.state = CommandState::Pending;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.manual_turn = true;
    spec.continuation = Some(SessionContinuation { root_command_id: previous.session_root(), previous_command_id: previous.id });
    spec.prompt = prompt.into();
    command
}

#[test]
fn intent_never_offers_user_takeover_or_handoff() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(MANUAL_SESSION_CAPABILITY.into());
    snapshot.questions.clear();
    let cmd = &mut snapshot.commands[0];
    let root = cmd.id;
    cmd.state = CommandState::Accepted;
    cmd.agent_spec.as_mut().unwrap().defer_publication = true;
    snapshot.tickets[0].execution_command = Some(root);
    snapshot.tickets[0].status = TicketState::InProgress;
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let action_id = egui::Id::new(("test-manual-session-action", root));
    let draw = |app: &mut App, events| {
        let _ = ctx.run(egui::RawInput {
            events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 750.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
    };
    let action = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(action_id));
    let open_menu = |app: &mut App| {
        let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        draw(app, click_events(button.center()));
        draw(app, vec![]);
    };
    for _ in 0..3 { draw(&mut app, vec![]); }
    assert!(app.session_prompts.contains_key(&root), "Factory turns keep the composer visible");
    open_menu(&mut app);
    assert!(action().is_none());
    assert!(app.settings.pending.is_empty());

    let cmd = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
    cmd.state = CommandState::Succeeded;
    let mut agent = cmd.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nWorktree snapshot ready.");
    cmd.result = Some(CommandOutput::Agent { agent });
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ManualHeld;
    for _ in 0..3 { draw(&mut app, vec![]); }
    assert!(app.session_prompts.contains_key(&root));
    assert!(action().is_none(), "Even a legacy ManualHeld snapshot must not reintroduce manual mode");
    assert!(app.settings.pending.is_empty());
    assert!(!app.snapshot.as_ref().unwrap().manual_sessions.contains(&root));
}

