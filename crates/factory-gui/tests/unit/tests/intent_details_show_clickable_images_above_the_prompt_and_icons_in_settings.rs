#[test]
fn intent_details_show_clickable_images_above_the_prompt_and_icons_in_settings() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let ticket = &mut snapshot.tickets[0];
    let (id, revision) = (ticket.id, ticket.revision);
    ticket.status = TicketState::Backlog;
    ticket.execution_command = None;
    ticket.prompt = Some("Prompt mit Bild und Datei".into());
    ticket.images.push(PromptImage { name: "screenshot.png".into(), mime: "image/png".into(), data: "AA==".into() });
    ticket.files.push(factory_core::PromptFile::from_bytes("notes.txt".into(), b"notes").unwrap());
    app.task_payloads.insert(id, Arc::new(ticket.clone()));
    app.view_intent(id);
    app.tabs[0].phase_log = Some("intent");
    app.tabs[0].intent_settings.value = Some(Some(factory_protocol::IntentSettings {
        revision, include_project_knowledge: true, grill_me: false,
        local_mcps: vec![], models: None,
    }));

    let ctx = app.backend.context().clone();
    let key = format!("intent/{id}/{}/0", revision.0);
    let texture = ctx.load_texture("test-intent-thumbnail",
        egui::ColorImage::filled([80, 60], egui::Color32::BLUE), Default::default());
    app.previews.insert(key.clone(), Some(Ok(texture)));
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events, ..Default::default()
    }, |ctx| {
        app.draw_shell(ctx);
        app.draw_dialog(ctx);
    });
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let output = draw(&mut app, vec![]);
    let thumb: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-image-surface", &key)))).unwrap();
    fn text_rect(shape: &egui::epaint::Shape, prefix: &str) -> Option<egui::Rect> {
        match shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text == prefix ||
                (prefix == "Runner:" && text.galley.job.text.starts_with(prefix)) =>
                Some(text.galley.rect.translate(text.pos.to_vec2())),
            egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(|s| text_rect(s, prefix)),
            _ => None,
        }
    }
    let text = |prefix| output.shapes.iter().find_map(|s| text_rect(&s.shape, prefix)).unwrap();
    let line_height = ctx.fonts_mut(|f| f.row_height(&egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE)));
    assert!(thumb.top() - text("Prompt").bottom() >= line_height - 1.0);
    assert!(thumb.bottom() < text("Prompt mit Bild und Datei").top());
    assert!(text("Runner:").top() - text("Settings").bottom() >= line_height - 1.0);
    let mut lines = vec![];
    for shape in &output.shapes { shape_text(&shape.shape, &mut lines); }
    for icon in [egui_phosphor::regular::CHECK_CIRCLE, egui_phosphor::regular::X] {
        assert!(lines.iter().any(|line| line == icon));
    }
    assert!(lines.iter().any(|line| line.contains("notes.txt")));
    assert!(!lines.iter().any(|line| line.contains("screenshot.png")));
    let _ = draw(&mut app, click_events(thumb.center()));
    assert!(app.image_preview.is_some(), "The thumbnail opens the shared image dialog");
}

#[test]
fn waiting_intent_tab_reuses_the_assigned_session_without_closing_a_dialog() {
    for focus in ["session", "other", "overview"] {
        assert_waiting_intent_reuses_assigned_session(focus);
    }
}

fn assert_waiting_intent_reuses_assigned_session(focus: &str) {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project = snapshot.projects[0].id;
    let run = snapshot.commands[0].clone();
    let root = run.session_root();
    let intent = snapshot.tickets[0].id;
    snapshot.tickets[0].status = TicketState::Backlog;
    snapshot.tickets[0].execution_command = None;
    snapshot.tickets[0].prompt = Some("Originaler Testprompt".into());
    snapshot.streams[0].ticket_ids.clear();
    snapshot.questions.clear();
    let revision = snapshot.tickets[0].revision;
    app.view_intent(intent);
    assert!(app.tabs[app.active_tab - 1].awaiting_session);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect = |role| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", role))));
    // Let egui settle the shell panels before using the tab rect for hit testing.
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    assert_eq!(crate::project_agents::log_role(&app, 0), Some("orchestrator"));
    // Missing phases remain visible as disabled placeholders.
    for role in ["Discussion", "Implementer", "Reviewer", "Integrator"] {
        let button = rect(role).expect("Phase placeholder must remain visible");
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(
            egui::Id::new(("test-session-role-enabled", role)))), Some(false), "{role}");
        let before = (app.tabs[0].phase_log, app.tabs[0].selected_execution, app.tabs[0].root);
        let _ = draw(&mut app, click_events(button.center()));
        assert_eq!((app.tabs[0].phase_log, app.tabs[0].selected_execution, app.tabs[0].root), before,
            "Clicking disabled {role} must preserve the current view");
        assert!(app.tabs[0].awaiting_session);
        assert_eq!(app.tabs.len(), 1);
        assert!(app.dialog.is_none());
    }
    assert!(rect("Intent").unwrap().right() <= rect("Orchestrator").unwrap().left());

    app.tabs[0].intent_settings.value = Some(None);
    let _ = draw(&mut app, click_events(rect("Intent").unwrap().center()));
    let mut text = vec![];
    for shape in draw(&mut app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line == "Originaler Testprompt"), "{text:?}");
    assert!(text.iter().any(|line| line.contains("Runner: ")), "{text:?}");
    assert!(text.iter().any(|line| line.contains("Aktualisiere die Factory") || line.contains("Update the Factory")), "{text:?}");
    assert!(!text.iter().any(|line| line.contains("Factory HTTP") || line.starts_with("MCPs:")), "{text:?}");

    app.tabs[0].intent_settings.value = Some(Some(factory_protocol::IntentSettings {
        revision, include_project_knowledge: true, grill_me: false,
        local_mcps: vec!["docs".into()], models: None,
    }));
    text.clear();
    for shape in draw(&mut app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
    assert_eq!(app.tabs[0].phase_log, Some("intent"));
    assert!(text.iter().any(|line| line == "Originaler Testprompt"), "{text:?}");
    assert!(text.iter().any(|line| line == "MCPs: docs"), "{text:?}");

    // The session is opened separately while assignment to the Intent is still pending.
    app.open_session(project, root);
    assert_eq!(app.tabs.len(), 2);
    app.tabs[1].sidebar_visible = true;
    app.tabs[1].cursors.insert(root, 42);
    if focus == "other" {
        let mut other = run.clone();
        other.id = CommandId::new();
        other.agent_spec.as_mut().unwrap().continuation = None;
        let other_root = other.session_root();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.push(other);
        app.open_session(project, other_root);
        assert_eq!(app.tabs.len(), 3);
    } else if focus == "overview" {
        app.active_tab = 0;
    }
    let selected_root = app.active_tab.checked_sub(1).map(|index| app.tabs[index].root);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].execution_command = Some(run.id);
    app.poll_tabs();
    assert_eq!(app.active_tab.checked_sub(1).map(|index| app.tabs[index].root), selected_root,
        "Assignment must preserve the selected view when merging duplicate tabs");
    let remaining_tabs = if focus == "other" { 2 } else { 1 };
    assert_eq!(app.tabs.len(), remaining_tabs, "Assignment must merge the placeholder immediately");
    assert_eq!(app.tabs.iter().filter(|tab| tab.root == root).count(), 1);

    app.active_tab = 1;
    app.dialog = Some(Dialog::ConnectionInfo);
    app.poll_tabs();
    assert_eq!(app.tabs.len(), remaining_tabs);
    let tab = &app.tabs[app.active_tab - 1];
    assert_eq!(tab.root, root);
    assert_eq!(tab.intent, Some(intent));
    assert!(!tab.awaiting_session);
    assert_eq!(tab.phase_log, Some("intent"), "Assignment must not replace the chosen view");
    assert!(tab.sidebar_visible, "Preserve the existing session tab state");
    assert_eq!(tab.cursors.get(&root), Some(&42), "Preserve the destination archive state");
    assert!(matches!(app.dialog, Some(Dialog::ConnectionInfo)));
    app.dialog = None;
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let _ = draw(&mut app, click_events(rect("Orchestrator").unwrap().center()));
    assert_eq!(crate::project_agents::log_role(&app, 0), Some("orchestrator"));
    let _ = draw(&mut app, click_events(rect("Intent").unwrap().center()));
    assert_eq!(app.tabs[0].phase_log, Some("intent"));
}

#[test]
fn acceptance_checkmark_sits_between_status_and_menu_in_opencode() {
    for width in [820.0, 1440.0] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(INTENT_ACTION_CAPABILITY.into());
        snapshot.questions.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.tickets[0].status = TicketState::WaitingAcceptance;
        let id = snapshot.tickets[0].id;
        let revision = snapshot.tickets[0].revision;
        app.view_intent(id);

        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(id)).unwrap();
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let pill = rect(egui::Id::new("test-intent-title-pill"));
        let more = rect(egui::Id::new("test-session-more"));
        let accept_id = egui::Id::new(("test-intent-accept", id));
        let accept = rect(accept_id);
        assert!(pill.right() < accept.left() && accept.right() < more.left());
        assert!((more.center().y - accept.center().y).abs() <= 1.0);
        assert_eq!(accept.size(), egui::Vec2::splat(crate::design::ICON_BUTTON_SIZE));

        let _ = draw(&mut app, click_events(more.center()));
        let menu = draw(&mut app, vec![]);
        let mut text = vec![];
        for shape in &menu.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|label| label == crate::tr!("Verlauf")));
        assert!(!text.iter().any(|label| label == crate::tr!("Intent abnehmen")));
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![egui::Event::PointerMoved(accept.center())]);
        for _ in 0..2 { let _ = draw(&mut app, click_events(accept.center())); }
        let [request] = app.settings.pending.as_slice() else { panic!("expected one acceptance") };
        assert_eq!(request.path, format!("/v1/tasks/{id}/action"));
        let body: RunIntentAction = serde_json::from_value(request.body.clone()).unwrap();
        assert_eq!(body.action, IntentAction::Accept);
        assert_eq!(body.expected_revision, revision);

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::Accepted;
        ctx.data_mut(|data| data.remove::<egui::Rect>(accept_id));
        let _ = draw(&mut app, vec![]);
        assert!(ctx.data(|data| data.get_temp::<egui::Rect>(accept_id)).is_none());
    }
}

#[test]
fn chat_statistics_is_immediately_left_of_rightmost_more_and_opens_dialog() {
    use factory_protocol::directs::{Direct, DirectState};
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        for state in [DirectState::Open, DirectState::Archived] {
            let mut app = fixture();
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.questions.clear();
            let direct = Direct {
                deferred_release_command_id: None,
                follow_ups: Default::default(), checkout_sync: None,
                id: CommandId::new(), project_id: snapshot.projects[0].id,
                state, reference: Some("Ein sehr langer Chat-Titel ".repeat(12)),
                release_agent: false, created_unix_ms: 1, stream_id: None, selection: None,
                root_command_id: None, current_command_id: None, preparation_failed: false,
                queue_wait: None, decision_pending: false,
            };
            snapshot.directs.push(direct.clone());
            app.open_direct(&direct);
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
                crate::statistics::show(ctx, app);
            });
            for _ in 0..3 { let _ = draw(&mut app, vec![]); }
            let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
            let statistics = rect("test-statistics-button");
            let more = rect("test-session-more");
            let trash = rect("test-direct-trash");
            assert!(trash.right() < statistics.left());
            if state == DirectState::Open {
                let archive = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-direct-archive"))).unwrap().0;
                assert!(trash.right() < archive.left() && archive.right() < statistics.left());
            }
            assert!(statistics.right() <= more.left());
            assert!((statistics.center().y - more.center().y).abs() < 1.0);
            assert!(more.left() - statistics.right() <= crate::design::ICON_BUTTON_SIZE);
            assert!(more.right() <= size.x && more.right() > size.x - 64.0);
            let _ = draw(&mut app, click_events(more.center()));
            let output = draw(&mut app, vec![]);
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|text| text == crate::tr!("Modell ändern")));
            let _ = draw(&mut app, click_events(more.center()));
            let _ = draw(&mut app, click_events(statistics.center()));
            let output = draw(&mut app, vec![]);
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|text| text == crate::tr!("Statistik")));
        }
    }
}

#[test]
fn intent_statistics_is_immediately_left_of_more_and_opens_dialog() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.tickets[0].title = "Ein sehr langer Intent-Titel ".repeat(12);
        let id = snapshot.tickets[0].id;
        app.view_intent(id);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            crate::statistics::show(ctx, app);
        });
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, vec![]);
        let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name)))
            .unwrap_or_else(|| panic!("missing {name}, size={size:?}"));
        let statistics = rect("test-statistics-button");
        let more = rect("test-session-more");
        let pill = rect("test-intent-title-pill");
        assert!(pill.right() < statistics.left());
        assert!(statistics.right() <= more.left());
        assert!((statistics.center().y - more.center().y).abs() < 1.0);
        assert!(more.left() - statistics.right() <= crate::design::ICON_BUTTON_SIZE);
        let _ = draw(&mut app, click_events(statistics.center()));
        let output = draw(&mut app, vec![]);
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|text| text == crate::tr!("Statistik")),
            "The statistics click opens the dialog at {size:?}");
    }
}

#[test]
fn intent_tab_has_a_separate_history_dialog_and_is_reused() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        snapshot.manual_sessions.push(root);
        snapshot.commands[0].state = CommandState::Succeeded;
        let id = snapshot.tickets[0].id;
        snapshot.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
        snapshot.tickets[0].title = "Ein sehr langer Intent-Titel ".repeat(12);
        let mut related = snapshot.tickets[0].clone();
        related.id = TicketId::new();
        related.title = "Zweiter Intent".into();
        snapshot.tickets.push(related);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
        let texts = |output: &egui::FullOutput| {
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };

        app.view_intent(id);
        complete_session_archive_reads(&mut app);
        let _ = draw(&mut app, vec![]);
        assert!(app.dialog.is_none());
        let outer_gap = crate::design::DIALOG_OUTER_GAP;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size).shrink(outer_gap - 1.0);
        let output = draw(&mut app, vec![]);
        assert!(!texts(&output).iter().any(|text| text == "Zweiter Intent"));
        assert!(texts(&output).iter().any(|text| text == Page::Tasks.title()));
        let title = rect("test-intent-title");
        let pill = rect("test-intent-title-pill");
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.pos == title.min
                && text.galley.job.sections[0].format.font_id == egui::FontId::proportional(crate::design::PAGE_TITLE_FONT_SIZE)
                && text.galley.rows.len() == 1
                && text.galley.elided
        )), "The OpenCode tab uses a compact title at {size:?}");
        assert!(title.right() < pill.left() && pill.right() < rect("test-session-more").left());
        assert!(title.y_range().intersects(pill.y_range()));
        let more = rect("test-session-more");
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-history-button"))).is_none());
        let submit = ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        let (_, transcript) = ctx.data(|data| data.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let surface = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0
                && rect.rect.expand(1.0).contains_rect(transcript) && rect.rect.expand(1.0).contains_rect(submit)
                && (rect.rect.left() - transcript.left()).abs() <= 1.0 => Some(rect.rect),
            _ => None,
        }).unwrap_or_else(|| panic!("The transcript {transcript:?} and composer {submit:?} should share one black surface; found {:?}",
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0 => Some(rect.rect),
                _ => None,
            }).collect::<Vec<_>>()));
        let editor_surface = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Vec(shapes) => match shapes.as_slice() {
                [egui::Shape::Rect(surface), egui::Shape::Rect(accent)]
                    if accent.rect.width() == 6.0 && surface.rect.top() >= transcript.bottom() - 1.0
                    && accent.rect.left_top() == surface.rect.left_top()
                    && accent.rect.bottom() == surface.rect.bottom() => Some(surface.rect),
                _ => None,
            },
            _ => None,
        }).expect("Prompt editor should be below the transcript");
        assert!(surface.contains_rect(editor_surface));
        let (dots, _) = opencode_indicator(&ctx);
        assert!(editor_surface.bottom() <= submit.top() && editor_surface.bottom() <= dots.top());
        assert!((editor_surface.right() - submit.right()).abs() <= 1.0, "{size:?}: {editor_surface:?} vs {submit:?}");
        assert!((editor_surface.left() - dots.left()).abs() <= 1.0);
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let history = rect("test-intent-history-button");
        assert!(history.top() < screen.center().y);
        let _ = draw(&mut app, click_events(history.center()));
        let Some(Dialog::IntentHistory { task }) = &app.dialog else {
            panic!("Expected a separate history dialog");
        };
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        let event = crate::backend::Event::TaskHistory(task.id, None, Ok(TaskHistoryPage {
            next_before: None,
            entries: vec![TaskHistoryEntry {
                sequence: 1, created_unix_ms: 0, message: "Intent wurde eingeplant".into(),
                level: TaskHistoryLevel::Info, command_id: None,
                factory_order: None, log: None, command_state: None,
            }],
        }));
        app.backend.emit_for_test(event);
        app.receive();
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let text = texts(&output);
        let history_bounds = rect("test-intent-history-bounds");
        assert!(screen.contains_rect(history_bounds), "{size:?}: {history_bounds:?}");
        assert!(text.iter().any(|text| text == &task_intent_text(&app.snapshot.as_ref().unwrap().tickets[0])));
        assert!(text.iter().any(|text| text == "Intent wurde eingeplant"));
        assert!(!text.iter().any(|text| text.contains("Vollständiger Prompt") || text == "Prompten"));
        let _ = draw(&mut app, click_events(rect("test-dialog-close-rect").center()));
        assert!(app.dialog.is_none());
        assert_eq!(app.active_tab, 1);
        app.active_tab = 0;
        app.view_intent(id);
        assert!(app.dialog.is_none());
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs.len(), 1);
    }
}

#[test]
fn opencode_tab_fills_main_pane_without_an_extra_intent_sidebar() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    let ticket = &mut snapshot.tickets[0];
    ticket.execution_command = Some(root);
    ticket.key = "TEST-42".into();
    let ticket = ticket.id;
    app.view_intent(ticket);
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let transcript = || ctx.data(|data| data.get_temp::<(egui::Id, egui::Rect)>(
        egui::Id::new("test-opencode-scroll"),
    )).unwrap();
    let sidebar_is_drawn = |output: &egui::FullOutput| {
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        text.iter().any(|text| text == "TEST-42")
    };
    let session_surface = |output: &egui::FullOutput, transcript: egui::Rect| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0
                && rect.rect.expand(1.0).contains_rect(transcript)
                && (rect.rect.left() - transcript.left()).abs() <= 1.0 =>
                    Some(rect.rect.intersect(shape.clip_rect)),
            _ => None,
        }).expect("OpenCode should paint a black session surface")
    };

    for size in [egui::vec2(820.0, 560.0), egui::vec2(1920.0, 1080.0), egui::vec2(820.0, 560.0)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(screen), events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        assert!(!sidebar_is_drawn(&output));
        let (_, expanded) = transcript();
        assert!(ctx.data(|data|data.get_temp::<egui::Rect>(egui::Id::new("test-intent-sidebar-toggle"))).is_none());
        let expanded_surface = session_surface(&output, expanded);
        let menu = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-sidebar-panel"))).unwrap();
        assert!(menu.width() >= 300.0);
        assert!((expanded_surface.left() - menu.right()).abs() <= 1.0);

        assert!((expanded_surface.right() - screen.right()).abs() <= 1.0);
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        assert_eq!(app.tabs[0].intent, Some(ticket));
    }
}

#[test]
fn discussion_is_selectable_and_implementation_is_unnumbered() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let intent = snapshot.tickets[0].id;
    let mut run = snapshot.commands[0].clone();
    let first = run.id;
    run.created_unix_ms = 2;
    snapshot.commands[0] = run.clone();

    let mut discussion = run.clone();
    discussion.id = CommandId::new();
    discussion.created_unix_ms = 0;
    discussion.agent_spec.as_mut().unwrap().discussion = true;
    discussion.agent_spec.as_mut().unwrap().read_only = true;
    let mut reply = discussion.clone();
    reply.id = CommandId::new();
    reply.created_unix_ms = 1;
    reply.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: discussion.id, previous_command_id: discussion.id,
    });
    let reply_id = reply.id;
    snapshot.commands.extend([discussion, reply]);

    let mut continued = run.clone();
    continued.id = CommandId::new();
    continued.created_unix_ms = 3;
    continued.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: first, previous_command_id: first,
    });
    snapshot.tickets[0].execution_command = Some(continued.id);
    let continued_id = continued.id;
    snapshot.commands.push(continued);
    assert!(!crate::overview::intent_status_label(snapshot, &snapshot.tickets[0]).contains("Versuch 2"));

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let texts = |output: egui::FullOutput| {
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(id)).unwrap();
    let discussion = egui::Id::new(("test-session-role", "Discussion"));
    let implementation = egui::Id::new(("test-session-role", "Implementer"));
    app.view_intent(intent);
    let _ = draw(&mut app, vec![]);
    let text = texts(draw(&mut app, vec![]));
    assert!(text.iter().any(|text| text == "Diskussion"));
    assert!(text.iter().any(|text| text == "Implementierung"));
    let (discussion_rect, implementation_rect) = (rect(discussion), rect(implementation));
    assert!(discussion_rect.bottom() <= implementation_rect.top()
        || (discussion_rect.y_range().intersects(implementation_rect.y_range())
            && discussion_rect.right() <= implementation_rect.left()),
        "Discussion must precede Implementation without overlap, even when the row wraps: {discussion_rect:?}, {implementation_rect:?}");
    assert!(!text.iter().any(|text| text.starts_with("Implementierung –")));

    let _ = draw(&mut app, click_events(rect(discussion).center()));
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(reply_id));
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, click_events(rect(implementation).center()));
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(continued_id));

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    run.id = CommandId::new();
    run.created_unix_ms = 4;
    snapshot.tickets[0].execution_command = Some(run.id);
    snapshot.commands.push(run);
    assert_eq!(crate::overview::intent_status_label(snapshot, &snapshot.tickets[0]),
        task_display_status(snapshot, &snapshot.tickets[0]));
    app.view_intent(intent);
    let _ = draw(&mut app, vec![]);
    let text = texts(draw(&mut app, vec![]));
    assert!(text.iter().any(|text| text == "Implementierung"));
    let menu = rect(egui::Id::new("test-session-attempt-menu"));
    let _ = draw(&mut app, click_events(menu.center()));
    let _ = draw(&mut app, vec![]);
    let first_choice = rect(egui::Id::new(("test-session-attempt", continued_id)));
    let _ = draw(&mut app, click_events(first_choice.center()));
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(continued_id));
}

#[test]
fn intent_phase_tabs_show_live_work_and_actual_outcomes() {
    for size in [egui::vec2(620.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let intent = snapshot.tickets[0].id;
        let implementation = snapshot.commands[0].id;
        let mut question = snapshot.questions.remove(0);
        snapshot.questions.clear();
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;

        let mut orchestrator = snapshot.commands[0].clone();
        orchestrator.id = CommandId::new();
        orchestrator.created_unix_ms = 0;
        orchestrator.state = CommandState::Succeeded;
        orchestrator.agent_progress = None;
        orchestrator.agent_spec.as_mut().unwrap().role = "orchestrator".into();
        orchestrator.agent_spec.as_mut().unwrap().read_only = true;
        // The Intent owns the routing attempt as well as its implementation.
        snapshot.intent_routing_commands.insert(intent, orchestrator.id);

        let mut discussion = snapshot.commands[0].clone();
        discussion.id = CommandId::new();
        discussion.created_unix_ms = 1;
        discussion.state = CommandState::Succeeded;
        discussion.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let spec = discussion.agent_spec.as_mut().unwrap();
        spec.discussion = true;
        spec.read_only = true;
        let discussion_id = discussion.id;
        snapshot.manual_sessions.push(discussion_id);
        question.command_id = discussion_id;
        question.session_id = agent_session_id(discussion_id);

        let mut review = snapshot.commands[0].clone();
        review.id = CommandId::new();
        review.created_unix_ms = 2;
        review.state = CommandState::Succeeded;
        review.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let spec = review.agent_spec.as_mut().unwrap();
        spec.role = "reviewer".into();
        spec.read_only = true;
        spec.review_of = Some(intent);
        let review_id = review.id;

        let mut git = snapshot.commands[0].clone();
        git.id = CommandId::new();
        git.created_unix_ms = 3;
        git.agent_progress = None;
        let spec = git.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{implementation}");
        snapshot.commands.extend([orchestrator, discussion, review, git]);
        use factory_protocol::desktop_reads::ReviewOutcome;
        app.intent_review_outcomes.entry(intent).or_default().insert(review_id, ReviewOutcome::Approved);

        app.view_intent_run(intent, Some(review_id));
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, time, events| ctx.run(egui::RawInput {
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let rect = |role| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", role)))).unwrap();
        let gear = |output: &egui::FullOutput, bounds: egui::Rect| output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::GEAR_SIX
                && bounds.contains(t.pos) => Some((t.angle, t.galley.job.sections[0].format.color)),
            _ => None,
        });
        let moon = |output: &egui::FullOutput, role| output.shapes.iter().any(|s| matches!(&s.shape,
             egui::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::MOON_STARS && rect(role).contains(t.pos)));
        let icon = |output: &egui::FullOutput, role, glyph, color| output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == glyph && rect(role).contains(t.pos)
                && t.galley.job.sections[0].format.color == color));
        use egui_phosphor::regular::{CHECK, CLOCK, LIGHTBULB, QUESTION, X};
        let logo = |output: &egui::FullOutput, role| output.shapes.iter().filter(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.fill == egui::Color32::from_gray(238) && rect(role).contains_rect(r.rect))).count() == 4;
        let selected = |output: &egui::FullOutput, role| output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.fill == crate::app::BLUE && r.rect.height() == 3.0 && rect(role).contains_rect(r.rect)));

        let _ = draw(&mut app, 0.0, vec![]);
        let first = draw(&mut app, 0.1, vec![]);
        let second = draw(&mut app, 0.3, vec![]);
        assert!(icon(&second, "Intent", LIGHTBULB, crate::app::MUTED));
        assert!(second.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == "Intent" && rect("Intent").contains(t.pos))));
        assert!(selected(&second, "Reviewer"));
        assert!(icon(&second, "Reviewer", CHECK, crate::app::GREEN));
        assert!(icon(&second, "Orchestrator", CHECK, crate::app::GREEN));
        assert!(logo(&second, "Discussion"));
        for role in ["Implementer", "Integrator"] {
            assert!(gear(&second, rect(role)).unwrap().0 > gear(&first, rect(role)).unwrap().0);
            assert!(!selected(&second, role));
        }
        let roles = ["Intent", "Orchestrator", "Discussion", "Implementer", "Reviewer", "Integrator"];
        for (i, role) in roles.iter().enumerate() {
            assert_eq!(rect(*role).height(), crate::design::SECTION_TAB_HEIGHT);
            assert!(rect(*role).right() < size.x);
            for other in &roles[..i] { assert!(!rect(*role).intersects(rect(*other))); }
        }

        let _ = draw(&mut app, 0.35, click_events(rect("Implementer").center()));
        let running = draw(&mut app, 0.4, vec![]);
        let (header, _) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-header-tab", app.active_tab)))).unwrap();
        let (header_angle, header_color) = gear(&running, header).expect("running session gear");
        assert_eq!(header_color, crate::app::BLUE);
        assert_eq!(gear(&running, rect("Implementer")).unwrap(), (header_angle, header_color));
        let later = draw(&mut app, 0.42, vec![]);
        assert_ne!(gear(&later, header).unwrap().0, header_angle);
        app.factory_flow.motion = false;
        let still = draw(&mut app, 0.425, vec![]);
        assert_eq!(gear(&still, header).unwrap().0, 0.0);
        assert_eq!(gear(&still, rect("Implementer")).unwrap().0, 0.0);
        app.factory_flow.motion = true;

        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Unreachable;
        let waiting = draw(&mut app, 0.43, vec![]);
        assert!(gear(&waiting, header).is_none());
        assert!(icon(&waiting, "Implementer", CLOCK, crate::app::MUTED));
        let status = app.top_tab_status(app.active_tab - 1);
        assert_eq!((status.glyph, status.color, status.working), (CLOCK, crate::app::MUTED, false));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Online;
        assert_eq!(app.top_tab_status(app.active_tab - 1).color, crate::app::BLUE);

        let _ = draw(&mut app, 0.45, click_events(rect("Discussion").center()));
        assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(discussion_id));
        let _ = draw(&mut app, 0.5, vec![]);
        let output = draw(&mut app, 0.6, vec![]);
        assert!(selected(&output, "Discussion"));
        assert!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", discussion_id)))).unwrap());

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        question.command_id = implementation;
        question.session_id = agent_session_id(implementation);
        snapshot.commands.last_mut().unwrap().state = CommandState::Pending;
        snapshot.questions.push(question);
        app.intent_review_outcomes.get_mut(&intent).unwrap().insert(review_id, ReviewOutcome::NotApproved);
        let blocked = draw(&mut app, 0.8, vec![]);
        assert!(moon(&blocked, "Integrator"));
        assert!(icon(&blocked, "Implementer", QUESTION, crate::app::PURPLE));
        assert!(icon(&blocked, "Reviewer", X, crate::app::RED));
        assert!(gear(&blocked, rect("Implementer")).is_none());

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.commands.last_mut().unwrap().state = CommandState::Succeeded;
        app.intent_review_outcomes.clear();
        let finished = draw(&mut app, 1.0, vec![]);
        for role in ["Implementer", "Integrator"] {
            assert!(icon(&finished, role, CHECK, crate::app::GREEN));
        }
        assert!(icon(&finished, "Reviewer", CLOCK, crate::app::AMBER));

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::IntegrationAgentMerge;
        let merging = draw(&mut app, 1.05, vec![]);
        assert_eq!(gear(&merging, header).expect("active Intent workflow").1, crate::app::BLUE);
        assert_eq!(app.top_tab_status(app.active_tab - 1).label.as_deref(), Some("Agent Merge"));

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::IntegrationQueued;
        let integration = serde_json::from_value(json!({
            "progress":{"integration":1,"status":"queued","target_confirmed":false,"working":false},
            "steps":[]
        })).unwrap();
        app.intent_integrations.insert(intent, Arc::new(integration));
        let _ = draw(&mut app, 1.1, click_events(rect("Integrator").center()));
        let queued = draw(&mut app, 1.2, vec![]);
        assert!(selected(&queued, "Integrator"));
        assert!(icon(&queued, "Integrator", CLOCK, crate::app::AMBER));
        assert!(queued.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == CLOCK && header.contains(t.pos)
                && t.galley.job.sections[0].format.color == crate::app::AMBER)));

        // A delayed progress poll must not leave the Integrator blue while
        // Overview and the Intent header already await acceptance.
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::TargetMainConfirmed;
        let progress = &mut Arc::make_mut(app.intent_integrations.get_mut(&intent).unwrap()).progress;
        progress.status = factory_protocol::project_sync::IntegrationStatus::Proposed;
        progress.working = true;
        let acceptance = draw(&mut app, 1.3, vec![]);
        assert!(icon(&acceptance, "Integrator", crate::design::ACCEPTANCE_ICON, crate::app::PURPLE));
        assert!(gear(&acceptance, rect("Integrator")).is_none());
        let status = app.top_tab_status(app.active_tab - 1);
        assert_eq!((status.glyph, status.color, status.working),
            (crate::design::ACCEPTANCE_ICON, crate::app::PURPLE, false));
    }
}

#[test]
fn reviewed_git_submission_does_not_render_its_waiting_receipt_as_an_agent_answer() {
    let app = fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    let source = command.id;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
    command.state = CommandState::Succeeded;
    command.result = Some(CommandOutput::Agent { agent: AgentProgress {
        session_id: command.session_id(), message_id: agent_message_id(command.id),
        phase: AgentPhase::Succeeded, summary: INTEGRATION_WAITING_NOTE.into(),
    }});
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_none());
    command.agent_spec.as_mut().unwrap().role = APPROVED_PUBLICATION_ROLE.into();
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_none());
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_some());
}
