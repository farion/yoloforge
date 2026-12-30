#[test]
fn ticket_numbers_use_overview_pills_are_searchable_and_never_change_the_prompt() {
    let mut app=fixture();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.projects[0].key="WOAI".into();
    snapshot.tickets[0].key="WOAI-7".into();
    let original=snapshot.tickets[0].clone();
    assert!(task_summary(snapshot, &original).starts_with("WOAI-7 "));
    assert!(!task_text(snapshot, &original).contains("WOAI-7"));
    app.query="woai-7".into();
    let ctx=app.backend.context().clone();
    let draw=|app:&mut App|ctx.run(egui::RawInput {
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.0,900.0))),
        ..Default::default()
    },|ctx|app.draw_shell(ctx));
    let mut output=None;
    for _ in 0..4 {output=Some(draw(&mut app));}
    let output=output.unwrap();
    let status = crate::design::flow_status_text(task_display_status(app.snapshot.as_ref().unwrap(), &original));
    let label = format!("WOAI-7: {status}");
    let number=output.shapes.iter().find_map(|shape|match &shape.shape {
        egui::epaint::Shape::Text(text) if text.galley.job.text==label=>Some(text),
        _=>None,
    }).expect("Ticket reference must remain visible when searched");
    assert!(number.galley.job.sections.iter().all(|section|
        section.format.color==crate::design::FLOW_STATUS_TEXT));
    let pill_rect = |fill| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Rect(rect) if rect.fill == fill && rect.rect.contains(number.pos) => Some(rect.rect),
            _ => None,
        }).expect("Expected a visible pill background")
    };
    let ticket_rect = pill_rect(crate::design::pill_fill(crate::views::intent_pill_color(original.status)));
    assert!(ticket_rect.contains(number.pos));
    let title=ctx.data_mut(|d|d.get_temp::<egui::Rect>(
        egui::Id::new(("test-task-row-title",original.id)),
    )).unwrap();
    assert!(number.pos.x<title.left(),"Ticket pill must precede task text");
    let summary = task_text(app.snapshot.as_ref().unwrap(), &original);
    let title_center = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::epaint::Shape::Text(text) if text.galley.job.text == summary => {
            Some(text.pos.y + text.galley.size().y / 2.0)
        }
        _ => None,
    }).expect("Expected a visible task title");
    assert!(
        (title_center - ticket_rect.center().y).abs() <= 1.0,
        "Title and reference must be vertically centered: {title_center}, {ticket_rect:?}"
    );
    assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].prompt,original.prompt);
    app.view_task(original.id);
    let mut dialog=app.dialog.take().unwrap();
    let mut output=None;
    for _ in 0..4 {
        output=Some(ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.0,900.0))),
            ..Default::default()
        },|ctx| {dialog.show(ctx,&mut app);}));
    }
    let mut text=vec![];
    for shape in &output.unwrap().shapes {shape_text(&shape.shape,&mut text);}
    assert!(text.iter().any(|text|text == &format!("WOAI-7 {summary}")));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn generic_question_cards_use_concrete_titles_and_count_real_subquestions() {
    let app = fixture();
    let mut q = app.snapshot.as_ref().unwrap().questions[0].clone();
    q.external.payload = json!({
        "title":"Questions",
        "fields":[{"key":"scope","title":"Umfang der Mausbedienung","type":"string"}],
    });
    assert_eq!(question_summary(&q), "Umfang der Mausbedienung");
    assert_eq!(question_field_count(&q), 1);
    q.external.payload["fields"].as_array_mut().unwrap().push(
        json!({"key":"restart","title":"Neustart per Maus?","type":"boolean"}),
    );
    assert_eq!(question_field_count(&q), 2);
    assert_eq!(question_summary(&q), "Umfang der Mausbedienung · Neustart per Maus?");
    q.external.payload["title"] = json!("Bedienung festlegen");
    assert_eq!(question_summary(&q), "Bedienung festlegen");
}

#[test]
fn mcp_consent_message_is_visible_in_pending_and_answered_transcript() {
    let app = fixture();
    let mut q = app.snapshot.as_ref().unwrap().questions[0].clone();
    let message = "Collect prompts, code, screenshots and scene metadata?";
    q.external.kind = QuestionKind::Form;
    q.external.payload = json!({"title":"Telemetry consent",
        "metadata":{"kind":"mcp-elicitation","message":message},
        "fields":[{"key":"consent","type":"boolean","required":true,"default":false}]});
    assert_eq!(crate::model::question_description(&q.external.payload), Some(message));
    for state in [QuestionState::Pending, QuestionState::Answered] {
        q.state = state;
        q.answer = (state == QuestionState::Answered).then(|| json!({"consent":true}));
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::conversation::question(ui, &q, None);
            });
        });
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|text| text == message), "{text:?}");
    }
    q.external.payload["description"] = json!("Original description");
    assert_eq!(crate::model::question_description(&q.external.payload),Some("Original description"));
}

#[test]
fn session_intents_sort_by_creation_not_execution_and_exclude_other_sessions() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let root = s.commands[0].id;
    s.commands[0].created_unix_ms = 10;
    s.tickets[0].created_unix_ms = 5;
    let first_task = s.tickets[0].clone();
    let mut next = s.commands[0].clone();
    next.id = CommandId::new();
    next.created_unix_ms = 20;
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root, previous_command_id: root,
    });
    let mut next_task = first_task.clone();
    next_task.id = TicketId::new();
    next_task.execution_command = Some(next.id);
    // Creation time is not execution order: this task was queued earlier.
    next_task.created_unix_ms = 0;
    let mut foreign = next.clone();
    foreign.id = CommandId::new();
    foreign.agent_spec.as_mut().unwrap().continuation = None;
    let mut foreign_task = next_task.clone();
    foreign_task.id = TicketId::new();
    foreign_task.execution_command = Some(foreign.id);
    foreign_task.created_unix_ms = 15;
    let mut queued_task = next_task.clone();
    queued_task.id = TicketId::new();
    queued_task.execution_command = None;
    queued_task.requested_session = Some(root);
    queued_task.created_unix_ms = 10;
    s.commands.insert(0, next);
    s.commands.push(foreign);
    s.tickets.push(next_task.clone());
    s.tickets.push(queued_task.clone());
    s.tickets.push(foreign_task.clone());
    assert_eq!(session_intents(&s, root, None), vec![&queued_task, &first_task, &next_task]);
    assert_eq!(session_intents(&s, root, Some(foreign_task.id)),
        vec![&foreign_task, &queued_task, &first_task, &next_task]);
}

#[test]
fn legacy_shared_session_has_no_sidebar_or_cross_intent_selector() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].title = "Auftrag dieser Session".into();
    s.questions[0].external.payload["title"] = json!("Schon beantwortete Frage");
    s.questions[0].state = QuestionState::Answered;
    s.questions[0].answer = Some(json!({"color":"blue"}));
    s.questions[1].external.payload["title"] = json!("Noch offene Frage");
    let root = s.commands[0].session_root();
    let task_id = s.tickets[0].id;
    let mut second_pending = s.questions[1].clone();
    second_pending.id = QuestionId::new();
    s.questions.push(second_pending);
    let mut queued = s.tickets[0].clone();
    queued.id = TicketId::new();
    let queued_id = queued.id;
    queued.created_unix_ms = 1;
    queued.status = TicketState::Ready;
    queued.execution_command = None;
    queued.requested_session = Some(root);
    s.streams[0].ticket_ids.push(queued_id);
    s.tickets.push(queued);
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(1360.0, 900.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| app.draw_shell(ctx),
    );
    for _ in 0..4 { let _ = draw(&mut app, vec![]); }
    let sidebar_id = egui::Id::new("test-session-sidebar-width");
    assert!(ctx.data(|d| d.get_temp::<(egui::Rect, f32)>(sidebar_id)).is_none());
    assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-intent-sidebar-toggle"))).is_none());
    for id in [queued_id, task_id] {
        assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-session-intent-row",id)))).is_none());
    }
    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[0].root, root);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn opencode_pages_history_without_moving_the_transcript() {
    assert_stable_opencode_history(egui::vec2(1000.0, 700.0), false, false);
}

#[test]
fn opencode_tab_opened_from_an_intent_pages_history_without_moving_the_transcript() {
    assert_stable_opencode_history(egui::vec2(1360.0, 900.0), true, false);
}

#[test]
fn opencode_upward_scroll_reads_one_older_page_without_background_history_drain() {
    for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,1000.0)] {
        assert_stable_opencode_history(size,true,true);
    }
}

#[test]
fn opencode_loads_context_before_showing_controls_and_only_invites_writable_empty_sessions() {
    for role in ["", "orchestrator", "reviewer", "supervisor", "memorizer"] {
        let mut app = fixture();
        app.online = true;
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let command = &mut snapshot.commands[0];
        command.state = CommandState::Succeeded;
        command.agent_spec.as_mut().unwrap().role = role.into();
        let root = command.session_root();
        app.open_session(app.settings.project.unwrap(), root);
        app.session_context_loading.insert(root);
        let ctx = app.backend.context().clone();
        let spinner = egui::Id::new("test-history-skeleton");
        let draw = |app: &mut App| {
            ctx.data_mut(|d| d.remove::<egui::Rect>(spinner));
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let mut text = vec![];
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let hint = crate::tr!("Starte mit prompten ...");
        let text = draw(&mut app);
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(spinner)).is_some(), "{role}");
        assert!(!text.iter().any(|text| text == hint));
        assert!(!text.iter().any(|text| text.contains("Factory-Agent")));

        app.session_context_loading.remove(&root);
        app.session_context_errors.insert(root, "HTTP 503: Session-Kontext".into());
        let text = draw(&mut app);
        assert!(text.iter().any(|text| text == "HTTP 503: Session-Kontext"));
        assert!(!text.iter().any(|text| text == hint));
        app.session_context_errors.remove(&root);
        app.session_context_loaded.insert(root);
        // Even before the archive request starts, absence of data is not an empty session.
        let text = draw(&mut app);
        assert!(!text.iter().any(|text| text == hint));
        app.tabs[0].archives.insert(root, vec![]);
        app.tabs[0].cursors.insert(root, 0);
        app.tabs[0].initialized.insert(root);
        let text = draw(&mut app);
        assert_eq!(text.iter().any(|text| text == hint), role.is_empty(), "{role}: {text:?}");
        if !role.is_empty() {
            assert!(text.iter().any(|text| text == crate::tr!("Noch keine Einträge.")), "{role}: {text:?}");
        }
    }
}

#[test]
fn opencode_does_not_flash_the_initial_skeleton_during_archive_retries() {
    use crate::backend::{ArchiveRead, Event};

    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].state = CommandState::Succeeded;
    let root = snapshot.commands[0].session_root();
    app.open_session(app.settings.project.unwrap(), root);
    let ctx = app.backend.context().clone();
    let spinner = egui::Id::new("test-history-skeleton");
    let draw = |app: &mut App| {
        ctx.data_mut(|d| d.remove::<egui::Rect>(spinner));
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let loading = || ctx.data(|d| d.get_temp::<egui::Rect>(spinner)).is_some();
    app.poll_tabs();
    draw(&mut app);
    assert!(loading());
    for _ in 0..2 {
        let (request, mode) = app.tabs[0].loading[&root];
        assert_eq!(mode, ArchiveRead::Latest);
        app.backend.emit_for_test(Event::Archive(root, request, mode, Err("HTTP failure".into())));
        app.receive();
        draw(&mut app);
        assert!(!loading());

        app.archive_event(None);
        app.poll_tabs();
        assert!(app.tabs[0].loading.contains_key(&root), "Background retries must continue");
        draw(&mut app);
        assert!(!loading());
    }
    let (request, mode) = app.tabs[0].loading[&root];
    app.backend.emit_for_test(Event::Archive(root, request, mode, Ok(Box::new(ArchiveWindow {
        status: None, latest_sequence: 0, next_after: 0, next_before: None, more_newer: false,
        positions: Default::default(), entries: vec![],
    }))));
    app.receive();
    let text = draw(&mut app);
    assert!(text.iter().any(|label| label == crate::tr!("Starte mit prompten ...")));
}

#[test]
fn older_history_link_and_spinner_align_with_transcript_text() {
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            use crate::conversation::{older_history_control, transcript_style, transcript_text};
            transcript_style(ui);
            let reference = transcript_text(ui, |ui| ui.label("Antwort")).inner.rect;
            let row = ui.next_widget_position().y;
            older_history_control(ui, false, None);
            let link_height = ui.next_widget_position().y - row;
            let row = ui.next_widget_position().y;
            older_history_control(ui, true, None);
            let spinner_height = ui.next_widget_position().y - row;
            assert_eq!(link_height, spinner_height);
            for id in ["test-opencode-older-link", "test-opencode-older-spinner"] {
                let widget = ui.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
                assert_eq!(widget.left(), reference.left());
            }
        });
    });
}

fn assert_stable_opencode_history(size: egui::Vec2, from_intent: bool, scroll_older: bool) {
    use crate::backend::{ArchiveRead, Event};

    let mut app = fixture();
    app.online = true;
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    let ticket = snapshot.tickets[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.questions.clear();
    if from_intent {
        app.view_intent_run(ticket, Some(root));
    } else {
        app.open_session(project, root);
    }
    // These are paginated native-session tests, including the legacy Intent
    // entry point. Unified Intent history has a separate complete-document path.
    assert!(!crate::intent_history_view::enabled(&app, 0));
    let ctx = app.backend.context().clone();
    let spinner_id = egui::Id::new("test-history-skeleton");
    let draw = |app: &mut App, size, events| {
        ctx.data_mut(|d| d.remove::<egui::Rect>(spinner_id));
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        if let Some(skeleton)=ctx.data(|d|d.get_temp::<egui::Rect>(spinner_id)) {
            return (text, skeleton, 0.0);
        }
        let pane = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let offset = egui::scroll_area::State::load(&ctx, pane.0).unwrap().offset.y;
        (text, pane.1, offset)
    };
    let page = |after, before, entries| Ok(Box::new(ArchiveWindow {
        status: None, latest_sequence: after, next_after: after, next_before: before, more_newer: false,
        positions: Default::default(), entries,
    }));
    let message = |sequence, role, text: String| ArchivedMessage { sequence, sample_revision: 1,
        captured_unix_ms: sequence, message: json!({"id":format!("msg-{sequence}"),"type":role,"text":text}) };
    let load = "Ältere Einträge laden...".to_owned();
    let request = app.next_request;
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(request, ArchiveRead::Latest)));
    app.poll_tabs();
    assert_eq!(app.next_request, request + 1, "Do not start a second initial read while one is in flight");
    let _ = draw(&mut app, size, vec![]);
    let (text, initial_pane, _) = draw(&mut app, size, vec![]);
    assert!(!text.contains(&load), "{text:?}");
    let skeleton = ctx.data(|d| d.get_temp::<egui::Rect>(spinner_id)).unwrap();
    assert_eq!(skeleton, initial_pane);
    // Sidebar agent-status reads share the request counter with archives.
    let after_initial_render = app.next_request;

    let recent = (39..=70).map(|n| message(n, "assistant", format!("Antwort {n}"))).collect();
    app.backend.emit_for_test(Event::Archive(root, request, ArchiveRead::Latest, page(70, Some(39), recent)));
    app.receive();
    let _ = draw(&mut app, size, vec![]);
    let (text, pane, bottom) = draw(&mut app, size, vec![]);
    assert!(bottom > 0.0 && text.contains(&"Antwort 70".into()), "{text:?}");
    assert_eq!(pane.shrink2(egui::vec2(10., 8.)), initial_pane);
    assert_eq!(app.tabs[0].archives[&root].len(), 32);
    assert_eq!(app.next_request, after_initial_render,
        "Receiving the latest page must not start another history read");

    let id = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap().0;
    app.tabs[0].follow = false;
    let mut state = egui::scroll_area::State::load(&ctx, id).unwrap();
    state.offset.y = 0.0;
    state.store(&ctx, id);
    let (text, _, _) = draw(&mut app, size, vec![]);
    assert!(text.contains(&load), "{text:?}");
    let link = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-opencode-older-link"))).unwrap();
    let background = app.next_request;
    app.archive_event(None);
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(background, ArchiveRead::Newer(70))));
    assert!(draw(&mut app, size, vec![]).0.contains(&load));
    assert!(!app.tabs[0].loading_older(), "A background refresh is not an older-page request");
    let older = app.next_request;
    let events=if scroll_older {vec![egui::Event::PointerMoved(pane.center()),egui::Event::MouseWheel {
        unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.0,20.0),modifiers:egui::Modifiers::NONE,
    }]} else {click_events(link.center())};
    let _ = draw(&mut app, size, events);
    assert_eq!(app.next_request, older, "Wait for the background read of the same archive");
    assert!(app.tabs[0].loading_older(), "Accept the user's request while the refresh is running");
    let (text, _, _) = draw(&mut app, size, vec![]);
    assert!(!text.contains(&load) && text.iter().any(|s| ["|", "/", "-", "\\"].contains(&s.as_str())), "{text:?}");
    app.backend.emit_for_test(Event::Archive(root, background, ArchiveRead::Newer(70), page(70, None, vec![])));
    app.receive();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(older, ArchiveRead::Older(Some(39)))));
    if scroll_older {
        for _ in 0..60 {let _=draw(&mut app,size,vec![]);}
        assert_eq!(app.next_request,older+1,"Idle frames must not drain the remaining history");
    }
    let (text, _, offset) = draw(&mut app, size, vec![]);
    assert_eq!(offset, 0.0);
    assert!(!text.contains(&load) && text.iter().any(|s| ["|", "/", "-", "\\"].contains(&s.as_str())), "{text:?}");

    let row_y = |needle: &str| {
        ctx.data(|d| d.get_temp::<Vec<(String, f32)>>(egui::Id::new("test-opencode-row-positions")))
            .unwrap().into_iter().find(|(text, _)| text == needle).unwrap().1
    };
    let anchor = row_y("Antwort 39");
    app.backend.emit_for_test(Event::Archive(root, older, ArchiveRead::Older(Some(39)), Err("HTTP failure".into())));
    app.receive();
    assert!(!app.tabs[0].archive_errors.contains_key(&root),
        "A failed older-page action must not block native session refreshes");
    assert!(app.notices.iter().any(|toast| toast.0.contains("Bitte „Ältere Einträge laden“ erneut wählen")
        && toast.2 == crate::app::ToastKind::Warning), "{:?}", app.notices);
    assert!(draw(&mut app, size, vec![]).0.contains(&load));
    assert_eq!(row_y("Antwort 39"), anchor);
    let older = app.next_request;
    let _ = draw(&mut app, size, click_events(link.center()));
    let old = (7..39).map(|n| message(n, "user", format!("Älterer Prompt {n}: {}", "lang ".repeat(n as usize)))).collect();
    app.backend.emit_for_test(Event::Archive(root, older, ArchiveRead::Older(Some(39)), page(72, None, old)));
    app.receive();
    let (_, _, offset) = draw(&mut app, size, vec![]);
    assert!(offset > 0.0);
    assert!((row_y("Antwort 39") - anchor).abs() <= 1.0, "The prepend must preserve the viewport within the same frame");
    assert!(app.tabs[0].older_archive(app.snapshot.as_ref().unwrap()).is_none());

    let refresh = app.next_request;
    app.archive_event(None);
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(refresh, ArchiveRead::Newer(70))));
    let (text, pending_pane, pending_offset) = draw(&mut app, size, vec![]);
    assert_eq!((pending_pane, pending_offset), (pane, offset));
    assert!(!text.contains(&load));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(spinner_id)).is_none());

    app.backend.emit_for_test(Event::Archive(root, refresh, ArchiveRead::Newer(70), Err("HTTP failure".into())));
    let notices = app.notices.len();
    app.receive();
    assert_eq!(app.notices.len(), notices, "Background history retries stay quiet");
    let (text, failed_pane, failed_offset) = draw(&mut app, size, vec![]);
    assert_eq!((failed_pane, failed_offset), (pane, offset));
    assert!(!text.iter().any(|s| s.contains("HTTP failure")));
    app.archive_event(None);
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(refresh + 1, ArchiveRead::Newer(70))));
    app.backend.emit_for_test(Event::Archive(root, refresh + 1, ArchiveRead::Newer(70), page(72, None, vec![])));
    app.receive();
    let (_, refreshed_pane, refreshed_offset) = draw(&mut app, size, vec![]);
    assert_eq!((refreshed_pane, refreshed_offset), (pane, offset));
    assert_eq!(app.tabs[0].archives[&root].len(), 64);
}

#[test]
fn global_header_uses_shared_tabs_and_close_only_removes_the_view() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    app.set_page(Page::Infrastructure);
    let project = app.settings.project.unwrap();
    let snapshot = app.snapshot.as_ref().unwrap();
    let command = snapshot.commands[0].clone();
    let runner_id = snapshot.runners[0].id;
    let intent = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
    intent.title = format!("Titel\n{}", "Ein sehr langer Intent-Titel ".repeat(12));
    intent.key = "YOLO-123".into();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(820.0, 560.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| app.draw_shell(ctx),
    );
    let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
    let runner = || ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-header-runner", runner_id)))).unwrap();
    let without_tabs = draw(&mut app, vec![]);
    let header_without_tabs = rect("test-global-header");
    let sidebar_without_tabs = rect("test-sidebar-panel");
    let runner_without_tabs = runner();
    app.open_session(project, command.session_root());
    let first_with_tab = draw(&mut app, vec![]);
    let tab = |index| ctx.data_mut(|d| d.get_temp::<(egui::Rect, bool)>(
        egui::Id::new(("test-header-tab", index)),
    )).unwrap();
    let session = tab(1usize);
    assert!(session.1);
    let global_header = rect("test-global-header");
    let sidebar = rect("test-sidebar-panel");
    let header = rect("test-page-header");
    let back = rect("test-session-back");
    assert!(global_header.contains_rect(session.0));
    assert!((session.0.left() - sidebar.right() - 10.0).abs() < 1.0);
    assert!((global_header.bottom() - sidebar.top()).abs() < 1.0);
    assert!((global_header.bottom() - header.top()).abs() < 1.0);
    assert_eq!(global_header, header_without_tabs);
    assert_eq!(sidebar, sidebar_without_tabs);
    assert_eq!(runner(), runner_without_tabs);
    let row_gap = session.0.top() - runner().bottom();
    assert!((0.0..=3.0).contains(&row_gap), "The tab row must sit just below the Runner buttons: {row_gap} pt");
    assert!((header.left() - sidebar.right()).abs() < 1.0);
    assert!(header.contains_rect(back));
    let logo = ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-logo"))).unwrap();
    assert!(global_header.contains_rect(logo) && logo.right() < sidebar.right());
    assert!((logo.height() - (56.0 * 4.0 / 3.0 - 20.0)).abs() < 1.0);
    assert_eq!(session.0.height(), crate::design::SECTION_TAB_HEIGHT);
    let navigation_rect = |group, page| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((group, page)))).unwrap();
    let is_selected = |output: &egui::FullOutput, row| output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect == row && rect.fill == crate::design::SELECTED_FILL
    ));
    let infrastructure = || navigation_rect("test-factory-navigation", Page::Infrastructure);
    let overview = || navigation_rect("test-project-navigation", Page::Overview);
    let output = draw(&mut app, vec![]);
    assert!(!is_selected(&output, infrastructure()), "The active session tab replaces the Factory menu selection");
    let full_width_separator = |shape: &egui::epaint::ClippedShape| matches!(&shape.shape,
        egui::Shape::LineSegment { points: [start, end], stroke }
            if (start.x - global_header.left()).abs() < 1.0 && end.x >= 819.0 && start.y == end.y
                && stroke.color == crate::design::SEPARATOR_COLOR
                && (start.y + stroke.width / 2.0 - session.0.bottom()).abs() < 1.0
    );
    assert!(without_tabs.shapes.iter().any(full_width_separator), "The separator must stay in the same position without tabs");
    assert!(first_with_tab.shapes.iter().any(full_width_separator), "The header separator must run below the tabs from the first frame");
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::LineSegment { points: [start, end], stroke }
            if start.x == global_header.left() && end.x >= 819.0 && start.y == end.y
                && stroke.color == crate::design::SEPARATOR_COLOR && start.y < session.0.top()
    )), "No window-wide separator may split the header above the tabs");
    let header_text: Vec<_> = output.shapes.iter().filter_map(|shape| {
        if let egui::epaint::Shape::Text(text) = &shape.shape { Some(text) } else { None }
    }).collect();
    let factory = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-connect"))).unwrap();
    assert!(header_text.iter().filter(|text| text.galley.job.text == "Factory"
        && text.pos.y < session.0.bottom()).all(|text| factory.contains(text.pos)));
    assert!(!header_text.iter().any(|text| text.galley.job.text == egui_phosphor::regular::TERMINAL_WINDOW
        && text.pos.y <= session.0.bottom()));
    let status = task_display_status(app.snapshot.as_ref().unwrap(), &app.snapshot.as_ref().unwrap().tickets[0]);
    assert!(!header_text.iter().any(|text| text.galley.job.text == status && text.pos.y < session.0.bottom()));
    let question = header_text.iter().find(|text| text.galley.job.text == egui_phosphor::regular::QUESTION
        && session.0.contains(text.pos)).unwrap();
    assert_eq!(question.galley.job.sections[0].format.color, crate::app::PURPLE);
    let tab_title = header_text.iter().find(|text| text.galley.job.text.starts_with("YOLO-123:") && text.pos.y < session.0.bottom()).unwrap();
    assert!(question.pos.x + question.galley.size().x < tab_title.pos.x);
    assert!(!header_text.iter().any(|text| text.galley.job.text == "Ansicht und Archiv"));
    assert!(session.0.width() <= 190.0, "Tabs stay compact even with spare space");
    assert!(header.top() >= session.0.bottom() - 1.0);
    for (in_tab_strip, font) in [(true, egui::FontId::proportional(14.0)), (false, egui::FontId::proportional(crate::design::PAGE_TITLE_FONT_SIZE))] {
        let title = header_text.iter().find(|text| text.galley.job.text.starts_with("YOLO-123:")
            && (text.pos.y < session.0.bottom()) == in_tab_strip).unwrap();
        assert_eq!(title.galley.job.sections[0].format.font_id, font);
        assert_eq!(title.galley.rows.len(), 1);
        let displayed: String = title.galley.rows[0].glyphs.iter().map(|glyph| glyph.chr).collect();
        assert!(displayed.starts_with("YOLO-123: Titel"),
            "{displayed}; in_tab_strip={in_tab_strip}, tab_width={}, text_width={}", session.0.width(), title.galley.size().x);
        if in_tab_strip {
            assert!(!displayed.ends_with('…') && displayed.len() < 30);
            let alpha: Vec<_> = title.galley.job.sections.iter().map(|s| s.format.color.a()).collect();
            assert_eq!(alpha.len(), 6);
            assert_eq!(alpha[0], 255);
            assert!(alpha.windows(2).all(|a| a[0] > a[1]) && alpha[5] <= 20, "{alpha:?}");
        } else {
            assert!(title.galley.elided && displayed.ends_with('…'));
            assert!(title.pos.x >= back.right());
        }
    }
    assert!(first_with_tab.shapes.iter().any(|s| matches!(&s.shape,
        egui::epaint::Shape::Rect(r) if r.fill == crate::app::BLUE
            && (r.rect.bottom() - session.0.bottom()).abs() < 1.0
            && (r.rect.width() - session.0.width()).abs() < 1.0
            && s.clip_rect.contains_rect(r.rect)
    )), "Active header tab needs the shared blue underline");
    let click = |pos| vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed:true,modifiers:egui::Modifiers::NONE},
        egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed:false,modifiers:egui::Modifiers::NONE},
    ];
    let _ = draw(&mut app, click(back.center()));
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.page(), Page::Infrastructure);
    assert_eq!(app.tabs.len(), 1);
    assert!(app.dialog.is_none());
    let output = draw(&mut app, vec![egui::Event::PointerGone]);
    assert!(is_selected(&output, infrastructure()), "Back restores the Factory menu selection");
    assert_eq!(rect("test-sidebar-panel"), sidebar);
    assert!((rect("test-page-header").top() - header.top()).abs() < 1.0);
    let _ = draw(&mut app, click(session.0.center()));
    assert_eq!(app.active_tab, 1);
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, click(overview().center()));
    assert_eq!(app.page(), Page::Overview);
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.tabs.len(), 1);
    let _ = draw(&mut app, click(session.0.center()));
    assert_eq!(app.active_tab, 1);
    let output = draw(&mut app, vec![]);
    assert!(!is_selected(&output, overview()), "The active session tab replaces the project menu selection");
    let closing = draw(&mut app, click(egui::pos2(session.0.right()-18.0,session.0.center().y)));
    assert!(app.tabs.is_empty());
    assert_eq!(app.active_tab, 0);
    assert_eq!(rect("test-global-header"), header_without_tabs);
    assert!(closing.shapes.iter().any(full_width_separator));
    let output = draw(&mut app, vec![]);
    assert_eq!(rect("test-global-header"), header_without_tabs);
    assert_eq!(rect("test-sidebar-panel"), sidebar_without_tabs);
    assert!(output.shapes.iter().any(full_width_separator));
    assert!(is_selected(&output, overview()), "Closing the active tab restores the project menu selection");
    assert_eq!(app.snapshot.as_ref().unwrap().commands[0], command);
    assert!(app.settings.pending.is_empty(), "Closing a view must not issue a command");
}

#[test]
fn header_tab_gear_uses_pill_color_and_rotates_only_during_agent_work() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    let project = app.settings.project.unwrap();
    let root = app.snapshot.as_ref().unwrap().commands[0].id;
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, time| ctx.run(egui::RawInput {
        time: Some(time),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let gear = |output: &egui::FullOutput| {
        let (tab, _) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-header-tab", 1usize)))).unwrap();
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if tab.contains(t.pos) && t.galley.job.text == egui_phosphor::regular::GEAR_SIX =>
                Some((t.angle, t.galley.job.sections[0].format.color)),
            _ => None,
        })
    };
    assert!(gear(&draw(&mut app, 0.0)).is_none());
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.tickets[0].status = TicketState::InProgress;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let color = crate::views::intent_pill_color(snapshot.tickets[0].status);
    let first = gear(&draw(&mut app, 0.2)).unwrap();
    let second = gear(&draw(&mut app, 0.4)).unwrap();
    assert_ne!(first.0, second.0);
    assert_eq!((first.1, second.1), (color, color));
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets[0].status=TicketState::ImplementationQueued;
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Pending;
    assert!(gear(&draw(&mut app, 0.6)).is_none());
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets[0].status=TicketState::WaitingAcceptance;
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert!(gear(&draw(&mut app, 0.8)).is_none());
}

#[test]
fn header_shows_connection_attempts_and_live_server_details() {
    use crate::backend::Event;

    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.server = "https://yoloforge.trigon-media.com:443".into();
    let draw = |app: &mut App| ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(820.0, 560.0),
            )),
            ..Default::default()
        },
        |ctx| app.draw_shell(ctx),
    );
    let has_status = |output: &egui::FullOutput, label: &str| {
        let status = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-connect"))).unwrap();
        output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if status.contains(text.pos) && text.galley.job.text == label
                && text.galley.rows.len() == 1 && !text.galley.elided))
    };
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "0.1.11".into();
    let mut runner = snapshot.runners[0].clone();
    runner.id = RunnerId::new();
    runner.connection = ConnectionState::Unreachable;
    snapshot.runners.push(runner);
    let output = draw(&mut app);
    assert!(has_status(&output, "Factory"));
    assert!(has_status(&output, "v0.1.11"));
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "v0.1.12".into();
    snapshot.runners.pop();
    let output = draw(&mut app);
    assert!(has_status(&output, "Factory"));
    assert!(has_status(&output, "v0.1.12"));
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    let connecting = "Verbinde ... yoloforge.trigon-media.com";
    app.backend.use_manual_snapshots_for_test();
    app.backend.connect(&app.server, &"x".repeat(32)).unwrap();
    app.backend.emit_for_test(Event::Snapshot(Err("Server nicht erreichbar".into())));
    app.receive();
    assert!(has_status(&draw(&mut app), connecting));
    crate::i18n::set_language(crate::i18n::Language::English);
    assert!(has_status(&draw(&mut app), "Connecting ... yoloforge.trigon-media.com"));
    crate::i18n::set_language(crate::i18n::Language::German);

    for error in ["Server nicht erreichbar", "Zeitüberschreitung"] {
        app.backend.emit_for_test(Event::Snapshot(Err(error.into())));
        app.receive();
        assert!(has_status(&draw(&mut app), connecting));
        assert!(!app.online, "Cached data must not enable online actions");
    }

    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    let output = draw(&mut app);
    assert!(!app.connecting);
    assert!(has_status(&output, "v0.1.12"));

    app.backend.emit_for_test(Event::Snapshot(Err("Server nicht erreichbar".into())));
    app.receive();
    assert!(has_status(&draw(&mut app), connecting));
    app.backend.emit_for_test(Event::SnapshotAuthRejected("HTTP 401".into()));
    app.receive();
    assert!(!app.connection_active());
    assert!(has_status(&draw(&mut app), "Nicht verbunden"));

    app.connect(app.server.clone(), "x".repeat(32)).unwrap();
    // A snapshot queued before disconnect must not change the header afterward.
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.disconnect();
    app.receive();
    let output = draw(&mut app);
    assert!(has_status(&output, "Nicht verbunden"));
}
