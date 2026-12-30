#[test]
fn task_tabs_show_project_counts_active_selection_and_separate_lists() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut draft = snapshot.tickets[0].clone();
    draft.id = TicketId::new();
    draft.title = "Nur im Draft-Tab".into();
    draft.draft = true;
    draft.status = TicketState::Draft;
    draft.execution_command = None;
    snapshot.tickets.push(draft);
    let mut archived = snapshot.tickets[0].clone();
    archived.id = TicketId::new();
    archived.title = "Nur im Archiv-Tab".into();
    archived.status = TicketState::Done;
    let mut success = snapshot.commands[0].clone();
    success.id = CommandId::new();
    success.state = CommandState::Succeeded;
    success.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    archived.execution_command = Some(success.id);
    snapshot.commands.push(success);
    snapshot.tickets.push(archived);
    let mut failure = snapshot.tickets[0].clone();
    failure.id = TicketId::new();
    failure.title = "Fehler bleibt aktuell".into();
    failure.status = TicketState::HandoffBlocked;
    failure.execution_command = None;
    snapshot.tickets.push(failure);
    let mut foreign = snapshot.tickets[0].clone();
    foreign.id = TicketId::new();
    foreign.project_id = ProjectId::new();
    snapshot.tickets.push(foreign);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    let tab = |index: usize| {
        ctx.data_mut(|d| {
            d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new(("test-task-bucket-tab", index)))
        })
        .unwrap()
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    assert_eq!(app.task_filter, TaskBucket::Current.index());
    assert_eq!([tab(0).2, tab(1).2, tab(2).2], [Some(2), Some(1), Some(1)]);
    let controls = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-controls-row")))
        .unwrap();
    assert!((controls.right() - tab(2).0.right()).abs() < 1.0);
    assert!((controls.center().y - tab(0).0.center().y).abs() < 2.0);
    assert!(tab(0).0.right() < tab(1).0.left() && tab(1).0.right() < tab(2).0.left());
    for index in [0, 1, 2] {
        let pos = tab(index).0.center();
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
        let output = draw(&mut app, vec![]);
        assert!(tab(index).1);
        for other in [0, 1, 2] {
            assert_eq!(tab(other).1, other == index);
        }
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        for expected in ["Queue (2)", "Entwurf (1)", "Archiv (1)"] {
            assert!(text.iter().any(|t| t == expected));
        }
        assert_eq!(text.iter().any(|t| t == "Nur im Draft-Tab"), index == 1);
        assert_eq!(text.iter().any(|t| t == "Nur im Archiv-Tab"), index == 2);
        assert_eq!(
            text.iter().any(|t| t == "Fehler bleibt aktuell"),
            index == 0
        );
        assert!(!text
            .iter()
            .any(|t| t == "Aktiv / wartend" || t == "Erledigt / Fehler" || t == "Alle"));
        let rect = tab(index).0;
        assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::epaint::Shape::Rect(r) if r.fill==crate::app::BLUE && r.rect.left()==rect.left() && (r.rect.bottom()-rect.bottom()).abs()<1.0)),"Active tab must have an accent underline");
    }
    app.query = "Kein Treffer".into();
    let _ = draw(&mut app, vec![]);
    assert_eq!(
        [tab(0).2, tab(1).2, tab(2).2],
        [Some(2), Some(1), Some(1)],
        "Tab counts must not shrink with the search query"
    );
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let completed = snapshot
        .tickets
        .iter()
        .find(|t| t.title == "Nur im Archiv-Tab")
        .unwrap()
        .execution_command
        .unwrap();
    snapshot.questions[0].command_id = completed;
    snapshot.questions[0].state = QuestionState::Pending;
    snapshot.tickets.iter_mut().find(|t| t.title == "Nur im Archiv-Tab").unwrap().status =
        TicketState::ImplementationNeedsReply;
    let _ = draw(&mut app, vec![]);
    assert_eq!(
        [tab(0).2, tab(1).2, tab(2).2],
        [Some(3), Some(1), Some(0)],
        "A canonical NeedsReply server event must move the task back to current without a write"
    );
    assert!(
        app.settings.pending.is_empty(),
        "Archiving is a read-only grouping, not a workflow mutation"
    );
}

#[test]
fn task_search_and_tabs_share_one_row_at_small_and_large_sizes() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for _ in 0..4 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            );
        }
        let search = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-search")))
            .unwrap();
        let first = ctx
            .data_mut(|d| {
                d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new((
                    "test-task-bucket-tab",
                    0_usize,
                )))
            })
            .unwrap()
            .0;
        let last = ctx
            .data_mut(|d| {
                d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new((
                    "test-task-bucket-tab",
                    2_usize,
                )))
            })
            .unwrap()
            .0;
        assert!(
            search.right() < first.left(),
            "{size:?}: {search:?} {first:?}"
        );
        assert!((search.center().y - first.center().y).abs() < 2.0);
        assert!(last.right() <= size.x - 20.0, "{size:?}: {last:?}");
    }
}

#[test]
fn question_archive_contains_only_answered_questions_and_sessions_close_only_on_evidence() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let project = s.projects[0].id;
    s.questions[0].state = QuestionState::Answered;
    for state in [
        QuestionState::Pending,
        QuestionState::Rejected,
        QuestionState::AnswerQueued,
        QuestionState::Unknown,
    ] {
        s.questions[1].state = state;
        let current = question_groups_for_tab(&s, project, false);
        let archived = question_groups_for_tab(&s, project, true);
        assert_eq!(current.values().flatten().count(), 1, "{state:?}");
        assert_eq!(archived.values().flatten().count(), 1);
        assert_eq!(current.values().next().unwrap()[0].state, state);
        assert_eq!(
            archived.values().next().unwrap()[0].state,
            QuestionState::Answered
        );
    }
    let mut command = s.commands[0].clone();
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert!(
        !session_closed(&s, &command),
        "Finishing a task must not close a reusable session"
    );
    s.runtime_terminations.push(RuntimeTermination {
        automatic_failover: false,
        binding: None,
        request_id: RequestId::new(),
        command_id: command.id,
        stream_id: command.stream_id,
        runner_id: command.runner_id,
        ownership_epoch: command.ownership_epoch,
        runtime: RuntimeRef {
            container_id: "container".into(),
            started_at: "time".into(),
        },
        previous_request: None,
        reason: "Test".into(),
        state: TerminationState::Requested,
        summary: String::new(),
        proof: None,
        result: None,
        archive_may_be_incomplete: false,
    });
    for state in [
        TerminationState::Requested,
        TerminationState::Unknown,
        TerminationState::Stopped,
    ] {
        s.runtime_terminations[0].state = state;
        assert_eq!(
            session_closed(&s, &command),
            state == TerminationState::Stopped
        );
    }
    s.runtime_terminations.clear();
    s.session_closures.push(SessionClosure {
        request_id: RequestId::new(),
        root_command_id: command.session_root(),
        last_command_id: command.id,
        session_id: command.session_id(),
        reason: "Geschlossen".into(),
        closed_unix_ms: 1,
    });
    assert!(session_closed(&s, &command));
}

#[test]
fn session_rows_use_the_latest_assigned_task_and_real_activity_across_continuations() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    s.questions.clear();
    s.commands[0].created_unix_ms = 10;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].created_unix_ms = 50;
    s.tickets[0].updated_unix_ms = 80;
    let root = s.commands[0].id;
    let mut next = s.commands[0].clone();
    next.id = CommandId::new();
    next.created_unix_ms = 20;
    next.state = CommandState::Pending;
    next.agent_progress = None;
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    let mut task = s.tickets[0].clone();
    task.id = TicketId::new();
    task.title = "Letzte tatsächlich zugewiesene Aufgabe".into();
    task.execution_command = Some(next.id);
    task.created_unix_ms = 1;
    task.updated_unix_ms = 200;
    s.commands.push(next.clone());
    s.tickets.push(task.clone());
    let mut unrelated = s.commands[0].clone();
    unrelated.id = CommandId::new();
    unrelated.created_unix_ms = 999;
    let mut unrelated_task = task.clone();
    unrelated_task.id = TicketId::new();
    unrelated_task.execution_command = Some(unrelated.id);
    unrelated_task.updated_unix_ms = 999;
    s.commands.push(unrelated);
    s.tickets.push(unrelated_task);
    assert_eq!(session_last_task(&s, &next).unwrap().id, task.id);
    assert_eq!(
        session_row_status(&s, &next),
        "Working",
        "A queued continuation must not hide an already running execution"
    );
    s.session_activity_unix_ms.insert(next.session_id(), 250);
    assert_eq!(session_last_activity(&s, &next), 250);
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    assert_eq!(session_row_status(&s, &next), "Offen");
    s.session_closures.push(SessionClosure {
        request_id: RequestId::new(),
        root_command_id: root,
        last_command_id: next.id,
        session_id: next.session_id(),
        reason: "Geschlossen".into(),
        closed_unix_ms: 300,
    });
    assert_eq!(session_row_status(&s, &next), "Geschlossen");
    assert_eq!(session_last_activity(&s, &next), 300);
}

#[test]
fn session_list_index_preserves_activity_and_last_task_semantics() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    s.questions.clear();
    let template = s.commands[0].clone();
    let ticket = s.tickets[0].clone();
    for i in 0..32 {
        let root = CommandId::new();
        for turn in 0..4 {
            let mut command = template.clone();
            command.id = if turn == 0 { root } else { CommandId::new() };
            command.created_unix_ms = i * 10 + turn;
            command.agent_spec.as_mut().unwrap().continuation = (turn != 0).then_some(SessionContinuation {
                root_command_id: root, previous_command_id: root,
            });
            let mut assigned = ticket.clone();
            assigned.id = TicketId::new();
            assigned.execution_command = Some(command.id);
            assigned.created_unix_ms = (turn % 2) * 10; // Exercise ties and creation vs assignment order.
            assigned.updated_unix_ms = i * 20 + turn;
            s.tickets.push(assigned);
            s.commands.push(command);
        }
        s.session_activity_unix_ms.insert(agent_session_id(root), i * 30);
        s.session_closures.push(SessionClosure {
            request_id: RequestId::new(), root_command_id: root, last_command_id: root,
            session_id: agent_session_id(root), reason: String::new(), closed_unix_ms: i * 40,
        });
    }
    let mut unassigned = ticket.clone();
    unassigned.id = TicketId::new();
    unassigned.execution_command = None;
    unassigned.created_unix_ms = 9_999;
    unassigned.updated_unix_ms = 99_999; // Unassigned tickets must not become session activity.
    s.streams[0].ticket_ids.push(unassigned.id);
    s.tickets.push(unassigned.clone());
    let mut missing = unassigned;
    missing.id = TicketId::new();
    missing.execution_command = Some(CommandId::new());
    s.tickets.push(missing);
    let mut reviewer = template.clone();
    reviewer.id = CommandId::new();
    reviewer.agent_spec.as_mut().unwrap().review_of = Some(ticket.id);
    s.commands.push(reviewer);
    let index = SessionListIndex::new(&s);
    for command in &s.commands {
        assert_eq!(index.activity(command), session_last_activity(&s, command));
        assert_eq!(index.last_task(command).map(|t| t.id), session_last_task(&s, command).map(|t| t.id));
    }
    let mut missing_review = template.clone();
    missing_review.agent_spec.as_mut().unwrap().review_of = Some(TicketId::new());
    assert!(index.last_task(&missing_review).is_none());
    let mut direct = factory_protocol::directs::Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
        reference: None,
        id: CommandId::new(), project_id: s.projects[0].id, release_agent: false,
        state: factory_protocol::directs::DirectState::Open, created_unix_ms: 42,
        stream_id: None, selection: None, root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    assert_eq!(index.direct_activity(&direct), 42);
    direct.root_command_id = Some(CommandId::new());
    assert_eq!(index.direct_activity(&direct), 42);
    direct.root_command_id = Some(template.id);
    assert_eq!(index.direct_activity(&direct), session_last_activity(&s, &template));
}

fn large_session_list_snapshot(sessions: usize) -> Snapshot {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let template = s.commands[0].clone();
    let ticket = s.tickets[0].clone();
    let stream = s.streams[0].clone();
    s.commands.clear();
    s.tickets.clear();
    s.streams.clear();
    s.questions.clear();
    s.directs.clear();
    for i in 0..sessions {
        let root = CommandId::new();
        let mut owner = stream.clone();
        owner.id = StreamId::new();
        let mut assigned = ticket.clone();
        assigned.id = TicketId::new();
        assigned.title = format!("Session {i}");
        assigned.created_unix_ms = i as u64;
        assigned.updated_unix_ms = i as u64 + 100_000;
        owner.ticket_ids = vec![assigned.id];
        for turn in 0..4 {
            let mut command = template.clone();
            command.id = if turn == 0 { root } else { CommandId::new() };
            command.stream_id = owner.id;
            command.created_unix_ms = (i * 4 + turn) as u64;
            command.state = CommandState::Succeeded;
            command.agent_progress = None;
            command.result = None;
            command.agent_spec.as_mut().unwrap().continuation = (turn != 0).then_some(SessionContinuation {
                root_command_id: root, previous_command_id: root,
            });
            assigned.execution_command = Some(command.id);
            s.commands.push(command);
        }
        s.streams.push(owner);
        s.tickets.push(assigned);
    }
    s
}

#[test]
fn session_list_index_scales_to_ten_thousand_sessions() {
    let s = large_session_list_snapshot(10_000);
    let started = std::time::Instant::now();
    let index = SessionListIndex::new(&s);
    let mut rows: Vec<_> = s.commands.iter().step_by(4).collect();
    rows.sort_by_cached_key(|command| std::cmp::Reverse(index.activity(command)));
    for (position, command) in rows.iter().enumerate() {
        let expected = 9_999 - position;
        assert_eq!(index.activity(command), expected as u64 + 100_000);
        assert_eq!(index.last_task(command).unwrap().title, format!("Session {expected}"));
    }
    let elapsed = started.elapsed();
    eprintln!("Indexing, sorting and metadata for 10,000 sessions / 40,000 commands: {elapsed:?}");
    assert!(elapsed < std::time::Duration::from_secs(3), "Snapshot joins must not become nested row scans: {elapsed:?}");
}

#[test]
fn direct_list_large_snapshot_only_renders_visible_rows() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let mut snapshot = large_session_list_snapshot(300);
        for command in snapshot.commands.iter().step_by(4) {
            snapshot.directs.push(factory_protocol::directs::Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
                id: command.id, reference: None, release_agent: false, project_id: snapshot.projects[0].id,
                state: factory_protocol::directs::DirectState::Open,
                created_unix_ms: command.created_unix_ms, stream_id: Some(command.stream_id), selection: None,
                root_command_id: Some(command.id), current_command_id: Some(command.id), preparation_failed: false,
            });
        }
        app.snapshot = Some(Arc::new(snapshot));
        app.settings.project = Some(app.snapshot.as_ref().unwrap().projects[0].id);
        app.settings.page = Page::Sessions;
        let oldest = app.snapshot.as_ref().unwrap().commands[0].session_root();
        let newest = app.snapshot.as_ref().unwrap().commands.last().unwrap().session_root();
        let ctx = app.backend.context().clone();
        let started = std::time::Instant::now();
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let elapsed = started.elapsed();
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(!text.is_empty());
        let row = |root| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-manual-session-card", root))));
        assert!(row(newest).is_some(), "Latest activity remains first");
        assert!(row(oldest).is_none(), "Offscreen rows must not be rendered");
        let range = ctx.data(|data| data.get_temp::<std::ops::Range<usize>>(
            egui::Id::new("test-session-list-range"))).unwrap();
        assert!(range.len() < 30, "Only the viewport and a small overscan should be rendered: {range:?}");
        eprintln!("Session list frame at {size:?}, 300 sessions / 1,200 commands: {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_secs(3), "Session list must return control to the event loop: {elapsed:?}");
    }
}

#[test]
fn direct_row_opens_its_session_without_legacy_intent_actions() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    app.settings.page = Page::Sessions;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = s.commands[0].clone();
    let root = command.session_root();
    s.directs.push(factory_protocol::directs::Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,
        id: root, reference: Some("DEMO-17".into()), release_agent: false, project_id: s.projects[0].id,
        state: factory_protocol::directs::DirectState::Open, created_unix_ms: 10,
        stream_id: Some(command.stream_id), selection: None, root_command_id: Some(root),
        current_command_id: Some(command.id), preparation_failed: false,
    });
    s.session_titles
        .insert(command.session_id(), "Titel aus OpenCode".into());
    let activity = 1_700_000_000_000;
    s.session_activity_unix_ms
        .insert(command.session_id(), activity);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, size, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    let rect = |name| {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((name, root))))
            .unwrap()
    };
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for _ in 0..4 {
            let _ = draw(&mut app, size, vec![]);
        }
        let output = draw(&mut app, size, vec![]);
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|t| t == "Titel aus OpenCode"));
        assert!(text.iter().any(|t| t.starts_with("DEMO-17: ")));
        assert!(!text.iter().any(|t| t.starts_with("Letzter Intent:")));
        assert!(text
            .iter()
            .any(|t| t == &format!("Manuell · Zuletzt aktiv {}", timestamp(activity))));
        for removed in [
            "Verwaltung …",
            "Rolle:",
            "Runtime-Beendigung:",
            "Runner:",
            "Metadaten und Ausführung",
            "OpenCode-Präsenz unbekannt",
        ] {
            assert!(
                !text.iter().any(|t| t.contains(removed)),
                "{removed} must not clutter the row"
            );
        }
        let card = rect("test-manual-session-card");
        let title = rect("test-manual-session-title");
        assert!(card.contains_rect(title) && title.left() > card.left() + f32::from(design::FLOW_CARD_INSET));
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-row-close", root)))).is_none());
        assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,egui::epaint::Shape::Text(t) if t.galley.job.text=="Titel aus OpenCode" && t.galley.job.sections.iter().all(|s|s.format.font_id.size==14.0))));
    }
    let _ = draw(&mut app, egui::vec2(1360.0, 900.0), click_events(rect("test-manual-session-title").center()));
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(root));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn opening_a_draft_blocks_the_full_window_until_the_edit_response() {
    for size in [egui::vec2(600.0, 400.0), egui::vec2(1440.0, 900.0)] {
        let mut app = fixture();
        app.online = true;
        let ticket = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
        ticket.draft = true;
        ticket.status = TicketState::Draft;
        let ticket = ticket.clone();
        let ctx = app.backend.context().clone();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let scrim = egui::Color32::from_black_alpha(200);
        let button = std::cell::Cell::new(egui::Rect::NOTHING);
        let clicks = std::cell::Cell::new(0);
        let draw = |app: &mut App, events| {
            ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = ui.button("Underlying action");
                    button.set(response.rect);
                    if response.clicked() { clicks.set(clicks.get() + 1); }
                });
                app.draw_dialog(ctx);
            })
        };
        draw(&mut app, vec![]);
        app.edit_task(ticket.id);
        let request = app.settings.pending[0].clone();
        let output = draw(&mut app, vec![]);
        let cover = output.shapes.iter().position(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == screen && rect.fill == scrim
        )).expect("the scrim covers the window on the first frame");
        assert!(output.shapes[cover + 1..].iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Path(path) if !path.points.is_empty() && path.points.iter().all(|point|
                (point.distance(screen.center()) - 14.0).abs() < 0.1)
        )), "the spinner is centered in the window");
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert_eq!(text, ["Underlying action"], "no loading dialog or inline text");

        let mut events = click_events(button.get().center());
        events.push(egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        draw(&mut app, events);
        assert!(matches!(app.dialog, Some(Dialog::TaskEditing { .. })));

        let detail = "Technical reservation failure";
        app.backend.emit_for_test(crate::backend::Event::Request(request.id, Err(crate::backend::Failure {
            message: detail.into(), uncertain: true,
        })));
        app.receive();
        let output = draw(&mut app, vec![]);
        assert!(app.dialog.is_none());
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == scrim
        )));
        assert!(app.notices.is_empty(), "Automatic request recovery needs no toast");
        assert!(app.action_errors.iter().any(|(_, message)| message.contains(detail)));
        assert_eq!(clicks.get(), 0, "the action behind the overlay must not receive the click");
        draw(&mut app, click_events(button.get().center()));
        assert_eq!(clicks.get(), 1, "the window is interactive again after a failure");

        app.edit_task(ticket.id);
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].id, request.id);
        let edit_token = serde_json::from_value(request.body["request_id"].clone()).unwrap();
        app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(TaskEdit {
            ticket, edit_token, local_mcps: vec![], include_project_knowledge: false, grill_me: false,
        }))));
        app.receive();
        assert!(matches!(app.dialog, Some(Dialog::Task(_))));
    }
}

#[test]
fn intent_edit_loading_overlay_explains_why_the_window_is_blocked() {
    let mut app = fixture();
    let id = app.snapshot.as_ref().unwrap().tickets[0].id;
    let request = 42;
    app.in_flight.insert(request);
    let mut dialog = Dialog::TaskEditing { id, request, enqueue: false };
    let ctx = app.backend.context().clone();
    assert_hover_tooltip(&ctx, egui::pos2(160.0, 180.0),
        crate::tr!("Der Intent wird zur Bearbeitung geladen."), |events| {
            ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                events, ..Default::default()
            }, |ctx| assert!(!dialog.show(ctx, &mut app)))
        });
}

#[test]
fn editing_waits_for_admission_and_keeps_full_payload_and_ownership_when_closed() {
    let mut app = fixture();
    app.online = true;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.payloads_deferred = true;
    s.commands.clear();
    s.streams.clear();
    s.questions.clear();
    let ticket = &mut s.tickets[0];
    ticket.execution_command = None;
    ticket.status = TicketState::Backlog;
    let id = ticket.id;
    s.editable_tasks.insert(id, ticket.revision);
    let mut full = ticket.clone();
    full.draft = true;
    full.status = TicketState::Draft;
    full.revision.0 += 1;
    full.files
        .push(PromptFile::from_bytes("notizen.txt".into(), "Grüße".as_bytes()).unwrap());
    app.take_out_of_queue(id);
    let request = match app.dialog {
        Some(Dialog::TaskEditing { request, .. }) => request,
        _ => panic!("Must wait for server admission"),
    };
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].path, format!("/v1/tasks/{id}/edit"));
    assert!(app.settings.task_drafts.is_empty());
    let token = RequestId::new();
    // Closing before the response must not lose the reservation.
    app.dialog = None;
    app.accept_task_edit(
        request,
        TaskEdit {
            include_project_knowledge: false,
            grill_me: false,
            ticket: full.clone(),
            edit_token: token,
            local_mcps: vec!["blender".into()],
        },
    );
    assert!(app.dialog.is_none());
    let saved = &app.settings.task_drafts[0];
    assert_eq!(saved.edit_token, Some(token));
    assert_eq!(saved.local_mcps.as_deref(), Some(&["blender".into()][..]));
    assert_eq!(saved.files, full.files);
    assert!(app.snapshot.as_ref().unwrap().tickets[0].files[0]
        .data
        .is_empty());
    app.dialog = Some(Dialog::TaskEditing { id, request, enqueue: false });
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0]
        .revision
        .0 += 1;
    app.accept_task_edit(
        request,
        TaskEdit {
            include_project_knowledge: false,
            grill_me: false,
            ticket: full,
            edit_token: token,
            local_mcps: Vec::new(),
        },
    );
    let mut dialog = app.dialog.take().unwrap();
    assert_eq!(
        app.snapshot.as_ref().unwrap().tickets[0].revision.0,
        app.settings.task_drafts[0].revision.0 + 1,
        "A late edit receipt must not roll back newer snapshot metadata"
    );
    if let Dialog::Task(task) = &mut dialog {
        task.draft.prompt.clear();
        task.draft.images.clear();
        task.draft.files.clear();
    } else {
        panic!("Expected task composer");
    }
    dialog.persist_drafts(&mut app);
    assert_eq!(
        app.settings.task_drafts[0].edit_token,
        Some(token),
        "Even an emptied local draft must retain its server reservation"
    );
}
