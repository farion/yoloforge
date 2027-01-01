#[test]
fn ticket_numbers_prefix_titles_are_searchable_and_never_change_the_prompt() {
    let mut app = fixture();
    let snapshot = app.fixture_snapshot_mut();
    snapshot.projects[0].key = "WOAI".into();
    snapshot.tickets[0].key = "WOAI-7".into();
    let original = snapshot.tickets[0].clone();
    assert!(task_summary(snapshot, &original).starts_with("WOAI-7 "));
    assert!(!task_text(snapshot, &original).contains("WOAI-7"));
    app.query = "woai-7".into();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| shell_frame(app, egui::vec2(1360.0, 900.0), vec![]);
    let mut output = None;
    for _ in 0..4 {
        output = Some(draw(&mut app));
    }
    let output = output.unwrap();
    let status = crate::design::flow_status_text(task_display_status(
        app.snapshot.as_ref().unwrap(),
        &original,
    ));
    let summary = task_text(app.snapshot.as_ref().unwrap(), &original);
    let label = format!("WOAI-7: {summary}");
    let number = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text == label => Some(text),
            _ => None,
        })
        .expect("Ticket reference must remain visible when searched");
    assert_eq!(
        number.galley.job.sections[0].format.font_id.family,
        egui::FontFamily::Name("factory-bold".into())
    );
    assert_eq!(
        number.galley.job.sections[1].format.font_id.family,
        egui::FontFamily::Proportional
    );
    let status_text = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == status => Some(text),
            _ => None,
        })
        .expect("Status remains visible without the reference");
    let pill_rect = |fill| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Rect(rect)
                    if rect.fill == fill && rect.rect.contains(status_text.pos) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("Expected a visible pill background")
    };
    let ticket_rect = pill_rect(crate::design::pill_fill(crate::views::intent_pill_color(
        original.status,
    )));
    assert!(!ticket_rect.contains(number.pos));
    let title = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-row-title", original.id))))
        .unwrap();
    let card = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-card", original.id))))
        .unwrap();
    assert!(card.contains_rect(title) && card.contains_rect(ticket_rect));
    assert!(
        title.bottom() <= ticket_rect.top(),
        "The title must be above the reference/status row: {title:?}, {ticket_rect:?}"
    );
    assert!(
        (title.left() - ticket_rect.left()).abs() <= 1.0,
        "Title and status pill must share the card's left content edge: {title:?}, {ticket_rect:?}"
    );
    let painted_title = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text == label => Some(text),
            _ => None,
        })
        .expect("Expected a visible task title");
    assert!(
        painted_title.pos.y + painted_title.galley.size().y <= ticket_rect.top(),
        "Painted title and ticket/status pill must not overlap"
    );
    assert!(
        title
            .expand(1.0)
            .contains_rect(painted_title.visual_bounding_rect()),
        "The complete title must remain inside its own row: {:?}, {title:?}",
        painted_title.visual_bounding_rect()
    );
    assert_eq!(painted_title.galley.rows.len(), 1);
    assert!((painted_title.pos.x - title.left()).abs() < 1.0);
    assert_eq!(
        app.snapshot.as_ref().unwrap().tickets[0].prompt,
        original.prompt
    );
    app.view_task(original.id);
    let mut dialog = app.dialog.take().unwrap();
    let mut output = None;
    for _ in 0..4 {
        output = Some(
            ctx.run(frame_input(egui::vec2(1360.0, 900.0), vec![]), |ctx| {
                dialog.show(ctx, &mut app);
            }),
        );
    }
    let text = frame_text(&output.unwrap());
    assert!(text.iter().any(|text| text == &format!("WOAI-7 {summary}")));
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
    q.external.payload["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"key":"restart","title":"Neustart per Maus?","type":"boolean"}));
    assert_eq!(question_field_count(&q), 2);
    assert_eq!(
        question_summary(&q),
        "Umfang der Mausbedienung · Neustart per Maus?"
    );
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
    assert_eq!(
        crate::model::question_description(&q.external.payload),
        Some(message)
    );
    for state in [QuestionState::Pending, QuestionState::Answered] {
        q.state = state;
        q.answer = (state == QuestionState::Answered).then(|| json!({"consent":true}));
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::conversation::question(ui, &q, None);
            });
        });
        let text = frame_text(&output);
        assert!(text.iter().any(|text| text == message), "{text:?}");
    }
    q.external.payload["description"] = json!("Original description");
    assert_eq!(
        crate::model::question_description(&q.external.payload),
        Some("Original description")
    );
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
        root_command_id: root,
        previous_command_id: root,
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
    assert_eq!(
        session_intents(&s, root, None),
        vec![&queued_task, &first_task, &next_task]
    );
    assert_eq!(
        session_intents(&s, root, Some(foreign_task.id)),
        vec![&foreign_task, &queued_task, &first_task, &next_task]
    );
}

#[test]
fn legacy_shared_session_has_no_sidebar_or_cross_intent_selector() {
    let mut app = fixture();
    app.fixture_snapshot_mut().tickets[0].status = TicketState::ImplementationNeedsReply;
    let project = app.settings.project.unwrap();
    let s = app.fixture_snapshot_mut();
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
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1360.0, 900.0), events);
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let sidebar_id = egui::Id::new("test-session-sidebar-width");
    assert!(ctx
        .data(|d| d.get_temp::<(egui::Rect, f32)>(sidebar_id))
        .is_none());
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-sidebar-toggle")))
        .is_none());
    for id in [queued_id, task_id] {
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-intent-row", id))))
            .is_none());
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
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        assert_stable_opencode_history(size, true, true);
    }
}

#[test]
fn opencode_loads_context_before_showing_controls_and_only_invites_writable_empty_sessions() {
    for role in ["", "orchestrator", "reviewer", "supervisor", "memorizer"] {
        let mut app = fixture();
        app.online = true;
        let snapshot = app.fixture_without_questions();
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
            let output = shell_frame(app, egui::vec2(1000.0, 700.0), vec![]);
            frame_text(&output)
        };
        let hint = crate::tr!("Starte mit prompten ...");
        let text = draw(&mut app);
        assert!(
            ctx.data(|d| d.get_temp::<egui::Rect>(spinner)).is_some(),
            "{role}"
        );
        assert!(!text.iter().any(|text| text == hint));
        assert!(!text.iter().any(|text| text.contains("Factory-Agent")));

        app.session_context_loading.remove(&root);
        app.session_context_errors
            .insert(root, "HTTP 503: Session-Kontext".into());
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
        assert_eq!(
            text.iter().any(|text| text == hint),
            role.is_empty(),
            "{role}: {text:?}"
        );
        if !role.is_empty() {
            assert!(
                text.iter()
                    .any(|text| text == crate::tr!("Noch keine Einträge.")),
                "{role}: {text:?}"
            );
        }
    }
}

#[test]
fn opencode_does_not_flash_the_initial_skeleton_during_archive_retries() {
    use crate::backend::{ArchiveRead, Event};

    let mut app = fixture();
    app.online = true;
    let snapshot = app.fixture_without_questions();
    snapshot.commands[0].state = CommandState::Succeeded;
    let root = snapshot.commands[0].session_root();
    app.open_session(app.settings.project.unwrap(), root);
    let ctx = app.backend.context().clone();
    let spinner = egui::Id::new("test-history-skeleton");
    let draw = |app: &mut App| {
        ctx.data_mut(|d| d.remove::<egui::Rect>(spinner));
        let output = shell_frame(app, egui::vec2(1000.0, 700.0), vec![]);
        frame_text(&output)
    };
    let loading = || ctx.data(|d| d.get_temp::<egui::Rect>(spinner)).is_some();
    app.poll_tabs();
    draw(&mut app);
    assert!(loading());
    for _ in 0..2 {
        let (request, mode) = app.tabs[0].loading[&root];
        assert_eq!(mode, ArchiveRead::Latest);
        app.backend.emit_for_test(Event::Archive(
            root,
            request,
            mode,
            Err("HTTP failure".into()),
        ));
        app.receive();
        draw(&mut app);
        assert!(!loading());

        app.archive_event(None);
        app.poll_tabs();
        assert!(
            app.tabs[0].loading.contains_key(&root),
            "Background retries must continue"
        );
        draw(&mut app);
        assert!(!loading());
    }
    let (request, mode) = app.tabs[0].loading[&root];
    app.backend.emit_for_test(Event::Archive(
        root,
        request,
        mode,
        Ok(Box::new(ArchiveWindow {
            status: None,
            latest_sequence: 0,
            next_after: 0,
            next_before: None,
            more_newer: false,
            positions: Default::default(),
            entries: vec![],
        })),
    ));
    app.receive();
    let text = draw(&mut app);
    assert!(text
        .iter()
        .any(|label| label == crate::tr!("Starte mit prompten ...")));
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
                let widget = ui
                    .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id)))
                    .unwrap();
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
    let snapshot = app.fixture_snapshot_mut();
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
        let output = shell_frame(app, size, events);
        let text = frame_text(&output);
        if let Some(skeleton) = ctx.data(|d| d.get_temp::<egui::Rect>(spinner_id)) {
            return (text, skeleton, 0.0);
        }
        let pane = ctx
            .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
            .unwrap();
        let offset = egui::scroll_area::State::load(&ctx, pane.0)
            .unwrap()
            .offset
            .y;
        (text, pane.1, offset)
    };
    let page = |after, before, entries| {
        Ok(Box::new(ArchiveWindow {
            status: None,
            latest_sequence: after,
            next_after: after,
            next_before: before,
            more_newer: false,
            positions: Default::default(),
            entries,
        }))
    };
    let message = |sequence, role, text: String| ArchivedMessage {
        sequence,
        sample_revision: 1,
        captured_unix_ms: sequence,
        message: json!({"id":format!("msg-{sequence}"),"type":role,"text":text}),
    };
    let load = "Ältere Einträge laden...".to_owned();
    let request = app.next_request;
    app.poll_tabs();
    assert_eq!(
        app.tabs[0].loading.get(&root),
        Some(&(request, ArchiveRead::Latest))
    );
    app.poll_tabs();
    assert_eq!(
        app.next_request,
        request + 1,
        "Do not start a second initial read while one is in flight"
    );
    let _ = draw(&mut app, size, vec![]);
    let (text, initial_pane, _) = draw(&mut app, size, vec![]);
    assert!(!text.contains(&load), "{text:?}");
    let skeleton = ctx.data(|d| d.get_temp::<egui::Rect>(spinner_id)).unwrap();
    assert_eq!(skeleton, initial_pane);
    // Sidebar agent-status reads share the request counter with archives.
    let after_initial_render = app.next_request;

    let recent = (39..=70)
        .map(|n| message(n, "assistant", format!("Antwort {n}")))
        .collect();
    app.backend.emit_for_test(Event::Archive(
        root,
        request,
        ArchiveRead::Latest,
        page(70, Some(39), recent),
    ));
    app.receive();
    let _ = draw(&mut app, size, vec![]);
    let (text, pane, bottom) = draw(&mut app, size, vec![]);
    assert!(
        bottom > 0.0 && text.contains(&"Antwort 70".into()),
        "{text:?}"
    );
    assert_eq!(pane.shrink2(egui::vec2(10., 8.)), initial_pane);
    assert_eq!(app.tabs[0].archives[&root].len(), 32);
    assert_eq!(
        app.next_request, after_initial_render,
        "Receiving the latest page must not start another history read"
    );

    let id = ctx
        .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")))
        .unwrap()
        .0;
    app.tabs[0].follow = false;
    let mut state = egui::scroll_area::State::load(&ctx, id).unwrap();
    state.offset.y = 0.0;
    state.store(&ctx, id);
    let (text, _, _) = draw(&mut app, size, vec![]);
    assert!(text.contains(&load), "{text:?}");
    let link = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-opencode-older-link")))
        .unwrap();
    let background = app.next_request;
    app.archive_event(None);
    app.poll_tabs();
    assert_eq!(
        app.tabs[0].loading.get(&root),
        Some(&(background, ArchiveRead::Newer(70)))
    );
    assert!(draw(&mut app, size, vec![]).0.contains(&load));
    assert!(
        !app.tabs[0].loading_older(),
        "A background refresh is not an older-page request"
    );
    let older = app.next_request;
    let events = if scroll_older {
        vec![
            egui::Event::PointerMoved(pane.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 20.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]
    } else {
        click_events(link.center())
    };
    let _ = draw(&mut app, size, events);
    assert_eq!(
        app.next_request, older,
        "Wait for the background read of the same archive"
    );
    assert!(
        app.tabs[0].loading_older(),
        "Accept the user's request while the refresh is running"
    );
    let (text, _, _) = draw(&mut app, size, vec![]);
    assert!(
        !text.contains(&load)
            && text
                .iter()
                .any(|s| ["|", "/", "-", "\\"].contains(&s.as_str())),
        "{text:?}"
    );
    app.backend.emit_for_test(Event::Archive(
        root,
        background,
        ArchiveRead::Newer(70),
        page(70, None, vec![]),
    ));
    app.receive();
    assert_eq!(
        app.tabs[0].loading.get(&root),
        Some(&(older, ArchiveRead::Older(Some(39))))
    );
    if scroll_older {
        for _ in 0..60 {
            let _ = draw(&mut app, size, vec![]);
        }
        assert_eq!(
            app.next_request,
            older + 1,
            "Idle frames must not drain the remaining history"
        );
    }
    let (text, _, offset) = draw(&mut app, size, vec![]);
    assert_eq!(offset, 0.0);
    assert!(
        !text.contains(&load)
            && text
                .iter()
                .any(|s| ["|", "/", "-", "\\"].contains(&s.as_str())),
        "{text:?}"
    );

    let row_y = |needle: &str| {
        ctx.data(|d| d.get_temp::<Vec<(String, f32)>>(egui::Id::new("test-opencode-row-positions")))
            .unwrap()
            .into_iter()
            .find(|(text, _)| text == needle)
            .unwrap()
            .1
    };
    let anchor = row_y("Antwort 39");
    app.backend.emit_for_test(Event::Archive(
        root,
        older,
        ArchiveRead::Older(Some(39)),
        Err("HTTP failure".into()),
    ));
    app.receive();
    assert!(
        !app.tabs[0].archive_errors.contains_key(&root),
        "A failed older-page action must not block native session refreshes"
    );
    assert!(
        app.notices.iter().any(|toast| toast
            .0
            .contains("Bitte „Ältere Einträge laden“ erneut wählen")
            && toast.2 == crate::app::ToastKind::Warning),
        "{:?}",
        app.notices
    );
    assert!(draw(&mut app, size, vec![]).0.contains(&load));
    assert_eq!(row_y("Antwort 39"), anchor);
    let older = app.next_request;
    let _ = draw(&mut app, size, click_events(link.center()));
    let old = (7..39)
        .map(|n| {
            message(
                n,
                "user",
                format!("Älterer Prompt {n}: {}", "lang ".repeat(n as usize)),
            )
        })
        .collect();
    app.backend.emit_for_test(Event::Archive(
        root,
        older,
        ArchiveRead::Older(Some(39)),
        page(72, None, old),
    ));
    app.receive();
    let (_, _, offset) = draw(&mut app, size, vec![]);
    assert!(offset > 0.0);
    assert!(
        (row_y("Antwort 39") - anchor).abs() <= 1.0,
        "The prepend must preserve the viewport within the same frame"
    );
    assert!(app.tabs[0]
        .older_archive(app.snapshot.as_ref().unwrap())
        .is_none());

    let refresh = app.next_request;
    app.archive_event(None);
    app.poll_tabs();
    assert_eq!(
        app.tabs[0].loading.get(&root),
        Some(&(refresh, ArchiveRead::Newer(70)))
    );
    let (text, pending_pane, pending_offset) = draw(&mut app, size, vec![]);
    assert_eq!((pending_pane, pending_offset), (pane, offset));
    assert!(!text.contains(&load));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(spinner_id)).is_none());

    app.backend.emit_for_test(Event::Archive(
        root,
        refresh,
        ArchiveRead::Newer(70),
        Err("HTTP failure".into()),
    ));
    let notices = app.notices.len();
    app.receive();
    assert_eq!(
        app.notices.len(),
        notices,
        "Background history retries stay quiet"
    );
    let (text, failed_pane, failed_offset) = draw(&mut app, size, vec![]);
    assert_eq!((failed_pane, failed_offset), (pane, offset));
    assert!(!text.iter().any(|s| s.contains("HTTP failure")));
    app.archive_event(None);
    app.poll_tabs();
    assert_eq!(
        app.tabs[0].loading.get(&root),
        Some(&(refresh + 1, ArchiveRead::Newer(70)))
    );
    app.backend.emit_for_test(Event::Archive(
        root,
        refresh + 1,
        ArchiveRead::Newer(70),
        page(72, None, vec![]),
    ));
    app.receive();
    let (_, refreshed_pane, refreshed_offset) = draw(&mut app, size, vec![]);
    assert_eq!((refreshed_pane, refreshed_offset), (pane, offset));
    assert_eq!(app.tabs[0].archives[&root].len(), 64);
}
