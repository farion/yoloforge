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
    let mut draw = |events| shell_frame(&mut app, egui::vec2(820.0, 560.0), events);
    let _ = draw(vec![]);
    let output = draw(vec![]);
    let elided_label_center = |text| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(shape) if shape.galley.text() == text && shape.galley.elided => {
                    Some(shape.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("Expected an elided label in the list")
    };

    for (pos, hovering_title) in [
        (elided_label_center(title.as_str()), true),
        (elided_label_center(prompt.as_str()), false),
    ] {
        let _ = draw(vec![egui::Event::PointerMoved(pos)]);
        let mut output = draw(vec![]);
        for _ in 0..7 {
            output = draw(vec![]);
        }
        let text = frame_text(&output);
        // The labels themselves paint once; only the hovered text is repeated in its tooltip.
        assert_eq!(
            text.iter().filter(|s| *s == &title).count(),
            if hovering_title { 2 } else { 1 }
        );
        assert_eq!(
            text.iter().filter(|s| *s == &prompt).count(),
            if hovering_title { 1 } else { 2 }
        );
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
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
        TicketState::ImplementationNeedsReply;
    app.online = true;
    let prompt = format!(
        "{}\nLetzte Zeile",
        "Ein langer Prompt mit normalem Text. ".repeat(30)
    );
    let ticket = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
    ticket.key = "TEST-1".into();
    ticket.intent_title = Some("Aufgabe Grüße".into());
    ticket.prompt = Some(prompt.clone());
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = snapshot.commands[0].id;
    snapshot.tickets[0].execution_command = Some(command);
    snapshot.token_totals.by_execution.insert(command, 1234);
    snapshot
        .token_totals
        .by_intent
        .insert(snapshot.tickets[0].id, 1234);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| shell_frame(app, size, vec![]);
    for _ in 0..4 {
        let _ = draw(&mut app);
    }
    let output = draw(&mut app);
    let text = frame_text(&output);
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
    let status_label = format!(
        "TEST-1: {}",
        TicketState::ImplementationNeedsReply.label_de()
    );
    assert!(text.contains(&status_label));
    let title = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-row-title", id))))
        .unwrap();
    let pills: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-task-row-pills", id))))
        .unwrap();
    let painted_text = |text: &str| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(shape) if shape.galley.text() == text => Some(shape),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing text: {text}"))
    };
    let reference = painted_text(&status_label).visual_bounding_rect();
    assert!(reference.right() < title.left() && reference.y_range().intersects(title.y_range()));
    assert!((painted_text("Aufgabe Grüße").pos.x - title.left()).abs() < 1.0);
    assert!(
        title.left() - reference.right() < 24.0,
        "title must follow the ticket number"
    );
    let preview = painted_text(&prompt);
    let metadata = painted_text(&footer).visual_bounding_rect();
    assert_eq!(preview.galley.rows.len(), 3);
    assert_eq!(preview.galley.rows[2].glyphs.last().unwrap().chr, '…');
    assert_eq!(preview.galley.job.sections[0].format.font_id.size, 13.0);
    assert_eq!(
        painted_text("Aufgabe Grüße").galley.job.sections[0]
            .format
            .font_id
            .size,
        14.0
    );
    assert!(
        title.bottom() < preview.pos.y && preview.visual_bounding_rect().bottom() < metadata.top()
    );
    assert!(preview.pos.x < reference.left());
    assert!((preview.pos.x + preview.galley.job.wrap.max_width - pills.right()).abs() < 1.0);
    assert!(
        title.right() <= pills.left() && title.y_range().intersects(pills.y_range()),
        "{title:?} {pills:?}"
    );
    let card: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-task-card", id))))
        .unwrap();
    let milestone = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.text() == egui_phosphor::regular::PLUGS_CONNECTED
                    && card.contains_rect(text.visual_bounding_rect()) =>
            {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
        .expect("Integration milestone inside the Intent card");
    assert!(metadata.right() < milestone.left());
    assert!(card.contains_rect(milestone) && card.bottom() - milestone.bottom() < 20.0);
    let (_, border, _, _) = crate::overview::intent_card_appearance(s, &s.tickets[0]);
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect == card && r.fill == crate::design::FLOW_TASK_FILL.gamma_multiply(0.8))),
        "Inactive Intent cards retain a slightly translucent fill"
    );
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
    let text = frame_text(&output);
    assert!(text.contains(&format!("TEST-1: {}", crate::tr!("Entwurf"))));
    assert!(!text.iter().any(|s| s == "Bearbeiten" || s == "Einreihen"));
    assert!(
        text.iter().any(|s| s == "1.234 Tks"),
        "Returning an Intent to draft must retain its lifetime token total"
    );
    assert_eq!(
        app.snapshot.as_ref().unwrap().tickets[0].prompt.as_deref(),
        Some(draft_prompt)
    );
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
        s.server_capabilities
            .push(factory_protocol::DELETE_INACTIVE_TASK_CAPABILITY.into());
        let command = &mut s.commands[0];
        command.state = CommandState::Succeeded;
        let mut agent = command.agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\nProject checkout dirty");
        command.result = Some(CommandOutput::Agent {
            agent: agent.clone(),
        });
        command.agent_progress = Some(agent);
    } else {
        s.commands[0].state = state;
        if state == CommandState::Accepted {
            s.server_capabilities
                .push(factory_protocol::DELETE_TASK_CAPABILITY.into());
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
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(820.0, 560.0), events);
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let rect = |which| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((which, id))))
            .unwrap()
    };
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-detail-delete", id))))
        .is_none());
    let _ = draw(
        &mut app,
        click_events(rect("test-task-card").left_center() + egui::vec2(6.0, 0.0)),
    );
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let more = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more")))
        .unwrap();
    let _ = draw(&mut app, click_events(more.center()));
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let trash = rect("test-task-detail-delete");
    if state == CommandState::Failed {
        assert_server_compatibility_tooltip(&ctx, trash.center(), |events| draw(&mut app, events));
        let _ = draw(&mut app, click_events(trash.center()));
        assert!(app.dialog.is_none());
        assert!(app.settings.pending.is_empty());
        assert_eq!(app.tabs.len(), 1);
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .server_capabilities
            .push(DELETE_FAILED_TASK_CAPABILITY.into());
        let delete_id = egui::Id::new(("test-task-detail-delete", id));
        ctx.data_mut(|d| d.remove::<egui::Rect>(delete_id));
        let _ = draw(&mut app, vec![]);
        if ctx.data(|d| d.get_temp::<egui::Rect>(delete_id)).is_none() {
            let _ = draw(&mut app, click_events(more.center()));
        }
        for _ in 0..3 {
            let _ = draw(&mut app, vec![]);
        }
    }
    let _ = draw(
        &mut app,
        click_events(rect("test-task-detail-delete").center()),
    );
    assert!(matches!(app.dialog, Some(Dialog::Form(_))));
    assert!(app.settings.pending.is_empty());
    let draw_dialog = |app: &mut App| {
        ctx.run(frame_input(egui::vec2(820.0, 560.0), vec![]), |ctx| {
            app.draw_dialog(ctx)
        })
    };
    let _ = draw_dialog(&mut app);
    let output = draw_dialog(&mut app);
    let text = frame_text(&output);
    assert!(
        text.iter()
            .any(|line| line.contains("Dateien bleiben erhalten")),
        "{text:?}"
    );
    assert!(
        text.iter().any(|line| line == crate::tr!("Löschen")),
        "{text:?}"
    );
    assert!(
        text.iter().any(|line| line == crate::tr!("Abbrechen")),
        "{text:?}"
    );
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
        let no_run = matches!(
            state,
            TicketState::Draft | TicketState::DiscussionQueued | TicketState::Cancelled
        );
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
        let draw = |app: &mut App, events| shell_frame(app, egui::vec2(820.0, 560.0), events);
        for _ in 0..4 {
            let _ = draw(&mut app, vec![]);
        }
        let rect: egui::Rect = ctx
            .data(|d| d.get_temp(egui::Id::new(("test-task-card", id))))
            .unwrap();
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
            assert!(
                matches!(app.dialog, Some(Dialog::TaskEditing { id: edited, enqueue: false, .. }) if edited == id)
            );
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
                shell_frame(&mut app, size, vec![]);
            }
            assert!(ctx.data(|d| d.get_temp::<egui::Rect>(more)).is_some());
        }
        assert!(app.settings.pending.is_empty());
        assert!(app.settings.task_drafts.is_empty());
    }
}
