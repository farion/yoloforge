#[test]
fn archive_menu_restores_chats_and_moves_closed_intents_without_requeueing() {
    use crate::backend::Event;
    use factory_protocol::directs::{Direct, DirectState};
    for chat in [true,false] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([INTENT_ACTION_CAPABILITY.into(),factory_protocol::UNARCHIVE_CAPABILITY.into()]);
        s.questions.clear();
        let root = s.commands[0].id;
        s.commands[0].state = CommandState::Succeeded;
        s.tickets[0].status = TicketState::Done;
        s.tickets[0].execution_command = Some(root);
        let mut ticket = s.tickets[0].clone();
        let mut direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None,
            queue_wait: None, decision_pending: false, id: CommandId::new(), project_id: ticket.project_id,
            state: DirectState::Archived, stream_id: Some(s.commands[0].stream_id), created_unix_ms: 1,
            root_command_id: Some(root), current_command_id: Some(root), reference: None,
            selection: None, preparation_failed: false, release_agent: false };
        if chat {
            s.commands[0].agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
            s.directs.push(direct.clone());
            app.open_direct(&direct);
        } else { app.view_intent(ticket.id); }
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0,900.0))),
                events, ..Default::default()
            }, |ctx| app.draw_shell(ctx));
        };
        let click = |app: &mut App, name: &str| {
            for _ in 0..3 { draw(app,vec![]); }
            let rect = || ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
            draw(app,vec![egui::Event::PointerMoved(rect().center())]);
            draw(app,click_events(rect().center()));
        };
        click(&mut app,"test-session-more");
        click(&mut app,if chat {"test-chat-unarchive"} else {"test-intent-archive-toggle"});
        let request = app.settings.pending.last().unwrap();
        let id = request.id;
        if chat {
            assert_eq!(request.path,format!("/v1/directs/{}/archive",direct.id));
            assert_eq!(request.body["archived"],json!(false));
            direct.state = DirectState::Open;
            app.backend.emit_for_test(Event::Request(id,Ok(json!(direct))));
            app.receive();
            assert!(app.snapshot.as_ref().unwrap().directs.iter().any(|d|d.id == direct.id && d.state == DirectState::Open));
        } else {
            assert_eq!(request.path,format!("/v1/tasks/{}/action",ticket.id));
            assert_eq!(request.body["action"],"unarchive");
            assert_eq!(request.body["expected_revision"],json!(ticket.revision));
            ticket.revision.0 += 1;
            app.backend.emit_for_test(Event::Request(id,Ok(json!(ticket))));
            app.receive();
            click(&mut app,"test-session-more");
            click(&mut app,"test-intent-archive-toggle");
            assert_eq!(app.settings.pending.last().unwrap().body["action"],"archive");
        }
    }
}

#[test]
fn session_intent_actions_confirm_in_compact_dialogs_before_sending() {
    for size in [egui::vec2(680.0, 480.0), egui::vec2(1440.0, 1000.0)] {
        for action in [IntentAction::Requeue, IntentAction::Implement, IntentAction::Validate, IntentAction::Merge] {
            let mut app = fixture();
            app.online = true;
            let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
            s.server_capabilities.push(INTENT_ACTION_CAPABILITY.into());
            s.questions.clear();
            let command = &mut s.commands[0];
            let root = command.id;
            command.state = CommandState::Succeeded;
            command.agent_spec.as_mut().unwrap().defer_publication = true;
            let mut agent = command.agent_progress.clone().unwrap();
            agent.phase = AgentPhase::Succeeded;
            agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot ready");
            command.result = Some(CommandOutput::Agent { agent });
            let ticket = &mut s.tickets[0];
            ticket.execution_command = Some(root);
            ticket.status = if matches!(action, IntentAction::Validate | IntentAction::Merge) {
                TicketState::ValidationBlocked
            } else { TicketState::RecoveryQueued };
            let (id, revision) = (ticket.id, ticket.revision);
            ticket.key = "YOLO-103".into();
            app.view_intent(id);
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
            let menu_id = egui::Id::new(("test-session-intent-action", action as u8));
            let open = |app: &mut App| {
                for _ in 0..3 { let _ = draw(app, vec![]); }
                ctx.data_mut(|d| d.remove::<(egui::Rect, bool)>(menu_id));
                let _ = draw(app, click_events(rect("test-session-more").center()));
                let _ = draw(app, vec![]);
                let (item, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(menu_id)).expect("Expected open actions menu");
                assert!(enabled, "{action:?}");
                let _ = draw(app, vec![egui::Event::PointerMoved(item.center())]);
                let (item, _) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(menu_id)).unwrap();
                let [moved, press, release]: [_; 3] = click_events(item.center()).try_into().unwrap();
                let _ = draw(app, vec![moved, press]);
                let _ = draw(app, vec![release]);
            };
            for _ in 0..3 { let _ = draw(&mut app, vec![]); }
            assert!(ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(menu_id)).is_none());
            open(&mut app);
            let Some(Dialog::Form(form)) = &app.dialog else { panic!("Expected {action:?} confirmation"); };
            if action == IntentAction::Merge {
                assert!(form.title.ends_with(" · YOLO-103"), "{}", form.title);
            }
            let modal = egui::Id::new(("factory-form", form.id));
            let _ = draw(&mut app, vec![]);
            let confirm = rect("test-session-intent-action-confirm");
            let (body, scroll) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(modal.with("test-confirmation-body"))).unwrap();
            let bounds = ctx.memory(|m| m.area_rect(modal)).unwrap();
            let close = rect("test-dialog-close-rect");
            assert!(!scroll && bounds.width() <= 491.0 && bounds.height() < 290.0,
                "{size:?} {action:?}: {bounds:?}, {body:?}, {close:?}, {confirm:?}");
            assert!(bounds.contains_rect(close) && bounds.contains_rect(confirm) && close.bottom() < body.top());
            assert!((12.0..=44.0).contains(&(confirm.top() - body.bottom())));
            assert!((20.0..=36.0).contains(&(bounds.bottom() - confirm.bottom())));
            assert!(app.settings.pending.is_empty());
            let _ = draw(&mut app, vec![]);
            let _ = draw(&mut app, click_events(rect("test-dialog-close-rect").center()));
            assert!(app.dialog.is_none());
            assert_eq!(app.tabs[app.active_tab - 1].root, root);
            assert!(app.settings.pending.is_empty());
            open(&mut app);
            assert!(matches!(app.dialog, Some(Dialog::Form(_))), "{size:?} {action:?}: menu did not reopen confirmation");
            for _ in 0..2 { let _ = draw(&mut app, vec![]); }
            let point = rect("test-session-intent-action-confirm").center();
            let _ = draw(&mut app, vec![egui::Event::PointerMoved(point)]);
            let _ = draw(&mut app, click_events(point));
            let [request] = app.settings.pending.as_slice() else { panic!("{size:?} {action:?}: expected one confirmed write"); };
            assert_eq!(request.path, format!("/v1/tasks/{id}/action"));
            let body: RunIntentAction = serde_json::from_value(request.body.clone()).unwrap();
            assert_eq!((body.action, body.expected_revision), (action, revision));
            let request_id = request.id;
            if action == IntentAction::Merge {
                app.in_flight.insert(request_id);
                let Some(Dialog::Form(form)) = &app.dialog else { panic!("Expected loading confirmation"); };
                let modal = egui::Id::new(("factory-form", form.id));
                let _ = draw(&mut app, vec![]);
                assert_eq!(rect("test-dialog-loading-overlay"), ctx.memory(|m| m.area_rect(modal)).unwrap());
                let _ = draw(&mut app, click_events(rect("test-dialog-close-rect").center()));
                assert!(matches!(app.dialog, Some(Dialog::Form(_))));
            }
        }
    }
}

#[test]
fn accepted_draft_reset_moves_the_problem_to_archive_before_runner_confirmation() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].status = TicketState::RecoveryQueued;
    s.streams[0].status = StreamState::Blocked;
    s.questions.clear();
    let command = &mut s.commands[0];
    command.state = CommandState::Failed;
    let progress = command.agent_progress.as_mut().unwrap();
    progress.phase = AgentPhase::Failed;
    progress.summary = "Implementation failed".into();
    command.result = Some(CommandOutput::Agent { agent: progress.clone() });
    let project = s.projects[0].id;
    let ticket = s.tickets[0].id;
    let command = &s.commands[0];
    s.intent_problems.push(IntentProblem {
        ticket_id: ticket, command_id: command.id, reason: "Implementation failed".into(), solution: None, mcp: None,
    });
    assert_eq!(active_intent_problems(s, project).count(), 1);
    assert_eq!(intent_problems_for_status(s, project, true).count(), 0);
    s.draft_resets.push(DraftReset {
        request_id: RequestId::new(), ticket_id: ticket, command_id: command.id, root_id: command.session_root(),
        stream_id: command.stream_id, ownership_epoch: command.ownership_epoch, merger_commands: vec![],
    });
    assert_eq!(active_intent_problems(s, project).count(), 0);
    assert_eq!(intent_problems_for_status(s, project, true).count(), 1);
    s.draft_resets.clear();
    s.tickets[0].draft = true;
    s.tickets[0].status = TicketState::Draft;
    s.tickets[0].execution_command = None;
    assert_eq!(active_intent_problems(s, project).count(), 0);
    assert_eq!(intent_problems_for_status(s, project, true).count(), 1);
}

#[test]
fn list_scroll_anchors_are_scoped_before_a_new_server_page_arrives() {
    let mut app=fixture();
    assert!(app.desktop_window.is_none());
    app.set_page(Page::Sessions);
    let sessions=app.desktop_scroll_scope();
    app.set_page(Page::ProjectActivity);
    assert_ne!(app.desktop_scroll_scope(),sessions);
    let activity=app.desktop_scroll_scope();
    app.query="new filter".into();
    assert_ne!(app.desktop_scroll_scope(),activity);
}

#[test]
fn intent_and_session_lists_show_neutral_observed_token_badges() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let worker = snapshot.commands[0].clone();
    snapshot.tickets[0].execution_command = Some(worker.id);
    snapshot.token_totals.by_execution.insert(worker.id, 1);
    let ticket_id=snapshot.tickets[0].id;
    snapshot.token_totals.by_intent.insert(ticket_id,1234);
    snapshot.token_totals.by_session.insert(worker.id, 5678);
    for (role, tokens) in [("orchestrator", 42), ("supervisor", 0), ("memorizer", 81)] {
        let mut command = worker.clone();
        command.id = CommandId::new();
        // These are independent role sessions, not competing current agents
        // on one stream (whose winner otherwise depends on random UUID order).
        let mut stream = snapshot.streams[0].clone();
        stream.id = StreamId::new();
        stream.ticket_ids.clear();
        command.stream_id = stream.id;
        snapshot.streams.push(stream);
        let spec = command.agent_spec.as_mut().unwrap();
        spec.read_only = true;
        spec.role = role.into();
        snapshot.token_totals.by_session.insert(command.id, tokens);
        snapshot.commands.push(command);
    }
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let muted = crate::app::MUTED;
    for (page, labels, foreground, background) in [
        // Token pills on Intent cards use high-contrast text over a neutral fill.
        (Page::Tasks, &["1.234 Tks"][..], crate::design::FLOW_STATUS_TEXT, crate::design::pill_fill(muted)),
    ] {
        app.set_page(page);
        let _ = draw(&mut app);
        let frame = draw(&mut app);
        let mut text = vec![];
        for shape in &frame.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert_eq!(text.iter().filter(|s| s.ends_with(" Tks")).count(), labels.len());
        for &label in labels {
            let bounds = frame.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label
                    && text.galley.job.sections[0].format.color == foreground =>
                    Some(text.galley.rect.translate(text.pos.to_vec2())),
                _ => None,
            }).unwrap_or_else(|| panic!("Missing {label} in the expected text color on {page:?}"));
            let pill = frame.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == background && rect.rect.contains_rect(bounds) => Some(rect.rect),
                _ => None,
            }).unwrap_or_else(|| panic!("Missing neutral badge behind {label} on {page:?}"));
            assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == egui_phosphor::regular::MINUS
                    && pill.contains(text.visual_bounding_rect().center()))));
        }
    }
    app.set_page(Page::Tasks);
    for tokens in [None, Some(0)] {
        let totals = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).token_totals.by_intent;
        totals.remove(&ticket_id);
        totals.extend(tokens.map(|tokens| (ticket_id, tokens)));
        let _ = draw(&mut app);
        let mut text = vec![];
        for shape in draw(&mut app).shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert_eq!(text.iter().any(|s| s=="0 Tks"),tokens==Some(0));
        assert!(!text.iter().any(|s| s.ends_with(" Tks") && s!="0 Tks"));
    }
}

#[test]
fn completed_intent_lists_keep_lifetime_tokens_without_an_execution_pointer() {
    for status in [TicketState::Done,TicketState::Cancelled] {
        let mut app=fixture();
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.tickets[0].status=status;
        s.tickets[0].execution_command=None;
        let id=s.tickets[0].id;
        s.token_totals.by_intent.insert(id,987654);
        assert_eq!(task_tokens(s,&s.tickets[0]),Some(987654));
        app.settings.page=Page::Tasks;
        app.task_filter=TaskBucket::Archive.index();
        let ctx=app.backend.context().clone();
        let mut text=vec![];
        for _ in 0..3 {
            let frame=ctx.run(egui::RawInput {
                screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.0,800.0))),
                ..Default::default()
            },|ctx|app.draw_shell(ctx));
            text.clear();
            for shape in &frame.shapes {shape_text(&shape.shape,&mut text);}
        }
        assert!(text.iter().any(|label|label=="987.654 Tks"),"{status:?}: {text:?}");
    }
}

#[test]
fn task_pill_reflects_orchestration_before_worker_execution() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    let mut ticket = snapshot.tickets[0].clone();
    snapshot.streams[0].ticket_ids.clear();
    ticket.execution_command = None;
    ticket.status = TicketState::Backlog;
    for (note, state) in [
        ("Wartet auf Orchestrator", TicketState::Backlog),
        ("Wartet auf laufenden Orchestrator", TicketState::Backlog),
        ("Orchestrator wird vorbereitet", TicketState::DispatchPreparing),
        ("Orchestrator entscheidet ueber die Session", TicketState::Dispatching),
        ("Orchestrator wartet: Im Ausführungsprofil fehlt ein Modell", TicketState::DispatchBlocked),
        ("Orchestrator-Vorbereitung fehlgeschlagen; siehe Diagnose", TicketState::DispatchRetry),
        ("Orchestrator wartet: Weitere Informationen nötig", TicketState::DispatchWaiting),
    ] {
        ticket.routing_note = note.into();
        ticket.status = state;
        assert_eq!(task_status(&snapshot, &ticket), state.label_de(), "{note}");
    }
    snapshot.projects[0].paused = true;
    assert_eq!(task_status(&snapshot, &ticket), TicketState::DispatchWaiting.label_de());
    snapshot.projects[0].paused = false;
    ticket.execution_command = Some(snapshot.commands[0].id);
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.commands[0].agent_progress = None;
    snapshot.questions.clear();
    ticket.status = TicketState::ImplementationStarting;
    assert_eq!(task_status(&snapshot, &ticket), TicketState::ImplementationStarting.label_de());
    snapshot.commands[0].kind = CommandKind::PrepareWorkspace;
    snapshot.commands[0].state = CommandState::Succeeded;
    ticket.status = TicketState::ImplementationPreparing;
    assert_eq!(task_status(&snapshot, &ticket), TicketState::ImplementationPreparing.label_de());
}

#[test]
fn implementation_startup_labels_follow_the_assigned_command_only() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    snapshot.questions.clear();
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::ImplementationPreparing;
    let cmd = &mut snapshot.commands[0];
    ticket.execution_command = Some(cmd.id);
    cmd.kind = CommandKind::PrepareWorkspace;
    cmd.state = CommandState::Pending;
    cmd.agent_progress = None;
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]).as_deref(), Some(crate::tr!("Warte auf Runner")));
    let cmd = &mut snapshot.commands[0];
    cmd.state = CommandState::Accepted;
    cmd.agent_progress = Some(factory_protocol::directs::startup_progress(cmd, "fetch", ""));
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]).as_deref(), Some(crate::tr!("Aktualisiere Git-Stand")));
    let cmd = &mut snapshot.commands[0];
    cmd.kind = CommandKind::RunAgent;
    cmd.agent_spec.as_mut().unwrap().role = "implementer".into();
    cmd.agent_progress = Some(factory_protocol::directs::startup_progress(cmd, "mcp_wait", "GitHub"));
    snapshot.tickets[0].status = TicketState::InProgress;
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]), Some(crate::tr!("Warte auf MCP: {}", "GitHub")));
    snapshot.tickets[0].status = TicketState::ImplementationWaitingRunner;
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]), None);
    snapshot.tickets[0].status = TicketState::InProgress;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]), None);
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Starting;
    snapshot.tickets[0].execution_command = Some(CommandId::new());
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]), None);
}

#[test]
fn abbreviated_question_shows_loading_not_an_unsupported_format() {
    let app=fixture();
    let mut question=app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.kind=QuestionKind::Form;
    for payload in [
        serde_json::json!({"_factory_metadata_only":true,"questions":[{"header":"Title","question":"Choose"}]}),
        serde_json::json!({"questions":[{"header":"Title","question":"Choose"}]}),
    ] {
        question.external.payload=payload;
        assert!(question_metadata_only(&question));
        let ctx=egui::Context::default();
        let output=ctx.run(Default::default(),|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{
                crate::conversation::question(ui,&question,None);
            });
        });
        let mut labels=vec![];
        for shape in &output.shapes {shape_text(&shape.shape,&mut labels);}
        assert!(labels.iter().any(|label|label.contains("Frage wird geladen")));
        assert!(!labels.iter().any(|label|label.contains("Frageformat")));
    }
}

#[test]
fn implementation_label_requires_running_evidence_and_manual_idle_is_discussion() {
    let app=fixture();
    let mut s=(*app.snapshot.unwrap()).clone();
    s.questions.clear();
    s.tickets[0].status=TicketState::InProgress;
    s.tickets[0].routing_note.clear();
    let id=s.commands[0].id;
    s.tickets[0].execution_command=Some(id);
    for (state,phase,status) in [
        (CommandState::Pending,AgentPhase::Starting,TicketState::ImplementationQueued),
        (CommandState::Accepted,AgentPhase::Starting,TicketState::ImplementationStarting),
        (CommandState::Accepted,AgentPhase::Running,TicketState::InProgress),
        (CommandState::Accepted,AgentPhase::WaitingInput,TicketState::ImplementationNeedsReply),
        (CommandState::Accepted,AgentPhase::Finalizing,TicketState::InProgress),
        (CommandState::Succeeded,AgentPhase::Succeeded,TicketState::Review),
        (CommandState::Failed,AgentPhase::Failed,TicketState::RecoveryQueued),
    ] {
        s.commands[0].state=state;
        s.commands[0].agent_progress.as_mut().unwrap().phase=phase;
        s.tickets[0].status = status;
        assert_eq!(task_display_status(&s,&s.tickets[0]),status.label_de());
    }
    s.commands[0].state=CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
    s.manual_sessions.push(s.commands[0].session_root());
    s.tickets[0].status = TicketState::DiscussionNeedsDecision;
    assert_eq!(task_display_status(&s,&s.tickets[0]),TicketState::DiscussionNeedsDecision.label_de());
}

#[test]
fn failed_attempt_does_not_label_the_intent_as_failed() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    snapshot.questions.clear();
    snapshot.commands[0].state = CommandState::Failed;
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    assert_eq!(task_display_status(&snapshot, &snapshot.tickets[0]), TicketState::RecoveryQueued.label_de());

    snapshot.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    snapshot.tickets[0].status = TicketState::IntegrationQueued;
    assert_eq!(task_display_status(&snapshot, &snapshot.tickets[0]), TicketState::IntegrationQueued.label_de());
}

#[test]
fn orchestrator_preparation_failure_is_listed_without_a_native_session() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project = s.projects[0].id;
    s.streams[0].goal = "Orchestrator".into();
    let c = &mut s.commands[0];
    c.kind = CommandKind::PrepareWorkspace;
    c.state = CommandState::Failed;
    c.agent_spec = None;
    c.agent_progress = None;
    c.result = Some(CommandOutput::WorkspaceError { workspace_error: "OpenCode unavailable".into() });
    let command = c.clone();
    assert_eq!(sessions_for_page(s, project, Page::Orchestrator), [command.clone()]);
    assert_eq!(session_title(s, &command), "Orchestrator-Vorbereitung");
    assert!(sessions_for_page(s, project, Page::Sessions).is_empty());
    assert!(sessions_for_page(s, project, Page::Supervisor).is_empty());
}

#[test]
fn orchestrator_failures_archive_one_hour_after_failure_not_creation() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    let mut command = snapshot.commands[0].clone();
    command.state = CommandState::Failed;
    command.created_unix_ms = 1;
    snapshot.command_failed_unix_ms.insert(command.id, 7_200_000);
    let manual = Default::default();
    for kind in [CommandKind::RunAgent, CommandKind::PrepareWorkspace] {
        command.kind = kind;
        assert!(!session_archived_for_page(&snapshot, &command, Page::Orchestrator, 10_799_999, &manual));
        assert!(session_archived_for_page(&snapshot, &command, Page::Orchestrator, 10_800_000, &manual));
    }
    assert!(session_archived_for_page(&snapshot, &command, Page::Supervisor, 7_200_000, &manual));
}

#[test]
fn orchestrator_archive_button_moves_only_project_failures_independent_of_search() {
    let mut app = fixture();
    app.set_page(Page::Orchestrator);
    app.sessions_closed = false;
    app.query = "absichtlich kein Treffer".into();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.streams[0].goal = "Orchestrator".into();
    let now = crate::overview::now_ms();
    let mut running = s.commands[0].clone();
    running.id = CommandId::new();
    running.agent_spec.as_mut().unwrap().read_only = true;
    running.agent_spec.as_mut().unwrap().role = "orchestrator".into();
    let mut failed = running.clone();
    failed.id = CommandId::new();
    failed.state = CommandState::Failed;
    let mut prep = failed.clone();
    prep.id = CommandId::new();
    prep.kind = CommandKind::PrepareWorkspace;
    prep.agent_spec = None;
    let mut other = failed.clone();
    other.id = CommandId::new();
    let mut other_stream = s.streams[0].clone();
    other_stream.id = StreamId::new();
    other_stream.project_id = ProjectId::new();
    other.stream_id = other_stream.id;
    s.streams.push(other_stream);
    for c in [&failed, &prep, &other] {
        s.command_failed_unix_ms.insert(c.id, now);
    }
    // The automatic evaluation is already history; only preparation needs this action.
    let expected = [prep.id].into_iter().collect();
    s.commands.extend([running, failed, prep, other]);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, size, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect = |name| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
    let count = |index| ctx.data_mut(|d| {
        d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new(("test-controller-bucket-tab", index)))
    }).unwrap().2;
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for _ in 0..4 { let _ = draw(&mut app, size, vec![]); }
        let action = rect("test-controller-action");
        let search = rect("test-controller-search");
        assert!(action.right() <= search.left() || action.bottom() <= search.top());
        assert_eq!([count(0_usize), count(1_usize)], [Some(2), Some(1)]);
    }
    let size = egui::vec2(1360.0, 900.0);
    let _ = draw(&mut app, size, click_events(rect("test-controller-action").center()));
    assert_eq!(app.settings.archived_orchestrator_failures, expected);
    assert!(app.settings_dirty);
    assert!(app.settings.pending.is_empty());
    let _ = draw(&mut app, size, vec![]);
    assert_eq!([count(0_usize), count(1_usize)], [Some(1), Some(2)]);
    let restored: crate::persistence::Settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    assert_eq!(restored.archived_orchestrator_failures, expected);
}

#[test]
fn choice_tile_centers_icons_and_wrapped_labels_inside_their_own_bounds() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    for side in [180.0, 252.0] {
        for label in ["Neues Projekt", "Lokalen Ordner importieren", "New project", "Import a local folder"] {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::design::choice_tile(ui, side, egui_phosphor::regular::FOLDER_SIMPLE, label, None);
                });
            });
            let (tile, icon, title) = ctx.data_mut(|data| data.get_temp::<(egui::Rect,egui::Rect,egui::Rect)>(
                egui::Id::new(("test-choice-tile-content", label)))).unwrap();
            assert!(tile.shrink(16.0).contains_rect(icon), "{label}: {tile:?} {icon:?}");
            assert!(tile.shrink(16.0).contains_rect(title), "{label}: {tile:?} {title:?}");
            assert!((icon.center().x - tile.center().x).abs() <= 1.0, "{label}");
            assert!((title.center().x - tile.center().x).abs() <= 1.0, "{label}");
            assert!((icon.union(title).center().y - tile.center().y).abs() <= 1.0, "{label}");
            assert!((title.top() - icon.bottom() - 16.0).abs() <= 1.0, "{label}");
        }
    }
}

#[test]
fn project_choice_uses_two_square_tiles_without_explanatory_text() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        app.project_editor(None);
        let ctx = app.backend.context().clone();
        for _ in 0..3 {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| { app.draw_dialog(ctx); });
            let new = ctx.data_mut(|data| data.get_temp::<egui::Rect>(
                egui::Id::new("test-project-kind-new"))).unwrap();
            let import = ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
                egui::Id::new("test-project-kind-import"))).unwrap().0;
            assert!((new.width() - new.height()).abs() <= 1.0, "{new:?}");
            assert!((import.width() - import.height()).abs() <= 1.0, "{import:?}");
            assert!((new.size() - import.size()).length() <= 1.0);
            assert!((new.top() - import.top()).abs() <= 1.0);
            assert!((import.left() - new.right() - 16.0).abs() <= 1.0);
            for shape in &output.shapes {
                if let egui::epaint::Shape::Text(text) = &shape.shape {
                    assert!(!text.galley.job.text.contains("Wie möchtest"));
                    assert!(!text.galley.job.text.contains("Mit einem leeren"));
                    assert!(!text.galley.job.text.contains("Einen vorhandenen"));
                }
            }
        }
    }
}

#[test]
fn project_import_choice_picks_a_folder_and_skips_the_local_copy_step() {
    let directory = tempfile::tempdir().unwrap();
    let canonical = directory.path().canonicalize().unwrap();
    std::fs::write(directory.path().join("existing.txt"), "keep").unwrap();
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(
        factory_protocol::project_sync::TARGETS_CAPABILITY.into());
    app.project_editor(None);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 650.0))),
        events, ..Default::default()
    }, |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let (pick, enabled) = ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
        egui::Id::new("test-project-kind-import"))).unwrap();
    assert!(enabled);
    let _ = render(&mut app, click_events(pick.center()));
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
    assert_eq!(form.body["_create_kind"], "import_pick");
    form.complete_project_import_picker(None);
    let _ = render(&mut app, vec![]);
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
    assert!(form.body["_create_kind"].is_null(), "Cancelling must return to the choice");
    form.body["_create_kind"] = json!("import_pick");
    form.complete_project_import_picker(Some(directory.path().to_str().unwrap().into()));
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
    assert_eq!(form.body["_create_kind"], "import");
    assert!(!form.body["name"].as_str().unwrap().is_empty());
    form.body["name"] = json!("Imported project");
    form.body["key"] = json!("IMP");
    for _ in 0..2 { let _ = render(&mut app, vec![]); }
    let (forward, enabled) = ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
        egui::Id::new("test-project-create-forward"))).unwrap();
    assert!(enabled);
    let _ = render(&mut app, click_events(forward.center()));
    let request = app.settings.pending.iter().find(|request| request.path == "/v1/projects").unwrap().clone();
    assert!(request.import_existing);
    assert_eq!(request.local_copy_path.as_deref(), canonical.to_str());
    assert!(request.body.get("_create_kind").is_none());
    assert!(!directory.path().join(".git").exists(), "Do not mutate folders before Factory confirmation");
    app.dialog = None;
    app.settings = serde_json::from_slice(&serde_json::to_vec(&app.settings).unwrap()).unwrap();
    let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
    project.id = ProjectId::new();
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(project))));
    app.receive();
    let copy = app.settings.local_copies.iter().find(|copy| copy.project == project.id).unwrap();
    assert!(copy.import_existing);
    assert_eq!(copy.path, canonical.to_str().unwrap());
}

#[test]
fn project_creation_wizard_sends_only_after_both_steps_and_retains_the_local_copy_receipt() {
    for with_copy in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let copy_path = directory.path().join("my-project");
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(
            factory_protocol::project_sync::TARGETS_CAPABILITY.into());
        app.project_editor(None);
        let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
        form.body["_create_kind"] = json!("new");
        form.body["name"] = json!("My project");
        form.body["key"] = json!("mine");
        form.body["runner_mapping"] = json!(ProjectRunnerMapping::Runner(RunnerId::new()));
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 650.0))),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        for _ in 0..3 { let _ = render(&mut app, vec![]); }
        let forward = || ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
            egui::Id::new("test-project-create-forward"))).unwrap();
        assert!(forward().1);
        let _ = render(&mut app, click_events(forward().0.center()));
        assert!(app.settings.pending.is_empty(), "Next must not create anything");
        for _ in 0..2 { let _ = render(&mut app, vec![]); }
        let back: egui::Rect = ctx.data_mut(|data| data.get_temp::<Option<egui::Rect>>(
            egui::Id::new("test-project-create-back"))).unwrap().unwrap();
        let _ = render(&mut app, click_events(back.center()));
        let Dialog::Form(form) = app.dialog.as_ref().unwrap() else { unreachable!() };
        assert_eq!(form.body["name"], "My project");
        assert_eq!(form.body["key"], "mine");
        for _ in 0..2 { let _ = render(&mut app, vec![]); }
        let _ = render(&mut app, click_events(forward().0.center()));
        for _ in 0..2 { let _ = render(&mut app, vec![]); }
        if with_copy {
            let checkbox: egui::Rect = ctx.data_mut(|data| data.get_temp(
                egui::Id::new("test-project-create-copy"))).unwrap();
            let _ = render(&mut app, click_events(checkbox.center()));
            let _ = render(&mut app, vec![]);
            assert!(!forward().1, "A selected local copy requires a path");
            let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
            form.body["_create_copy_path"] = json!(copy_path);
            for _ in 0..2 { let _ = render(&mut app, vec![]); }
        }
        assert!(forward().1);
        let _ = render(&mut app, click_events(forward().0.center()));
        let request = app.settings.pending.iter().find(|request| request.path == "/v1/projects").unwrap().clone();
        let body: CreateProject = serde_json::from_value(request.body.clone()).unwrap();
        assert_eq!(body.key.as_deref(), Some("MINE"));
        assert!(request.body.get("runner_mapping").is_none());
        assert_eq!(request.local_copy_path.as_deref(), with_copy.then(|| copy_path.to_str().unwrap()));
        assert!(!copy_path.exists(), "Creating the project must not touch the checkout before confirmation");
        // Simulate closing the wizard and reloading the durable outbox before admission completes.
        app.dialog = None;
        app.settings = serde_json::from_slice(&serde_json::to_vec(&app.settings).unwrap()).unwrap();
        let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
        project.id = ProjectId::new();
        project.name = body.name;
        project.key = "MINE".into();
        app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(project))));
        app.receive();
        let copies: Vec<_> = app.settings.local_copies.iter().filter(|copy| copy.project == project.id).collect();
        assert_eq!(copies.len(), usize::from(with_copy));
        if with_copy { assert_eq!(copies[0].path, copy_path.to_str().unwrap()); }
        assert!(app.settings.pending.iter().all(|pending| pending.id != request.id));
    }
}

#[test]
fn project_creation_copy_choice_changes_height_without_separating_the_actions() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(
        factory_protocol::project_sync::TARGETS_CAPABILITY.into());
    app.project_editor(None);
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
    form.body["_create_kind"] = json!("new");
    form.body["name"] = json!("My project");
    form.body["_create_step"] = json!(1);
    let modal_id = egui::Id::new(("factory-form", form.id));
    let ctx = app.backend.context().clone();
    let mut heights = vec![];
    for selected in [false, true, false] {
        let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
        form.body["_create_copy"] = json!(selected);
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            let modal = ctx.memory(|memory| memory.area_rect(modal_id)).unwrap();
            let (button, _) = ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
                egui::Id::new("test-project-create-forward"))).unwrap();
            assert!(modal.contains_rect(button));
            assert!(modal.bottom() - button.bottom() <= 32.0, "{modal:?}: {button:?}");
        }
        heights.push(ctx.memory(|memory| memory.area_rect(modal_id)).unwrap().height());
    }
    assert!(heights[1] > heights[0] + 30.0, "{heights:?}");
    assert!((heights[0] - heights[2]).abs() < 2.0, "{heights:?}");
}

#[test]
fn project_create_and_edit_render_basic_fields_and_automatic_runner_default() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    for (project, scale) in [(None, 2.0), (app.project().cloned(), 1.0)] {
        app.project_editor(project.as_ref());
        let mut dialog = app.dialog.take().unwrap();
        if project.is_none() {
            let Dialog::Form(form) = &mut dialog else { unreachable!() };
            form.body["_create_kind"] = json!("new");
        }
        let Dialog::Form(form) = &dialog else { unreachable!() };
        let modal_id = egui::Id::new(("factory-form", form.id));
        let mut output = None;
        for _ in 0..4 {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
                ..Default::default()
            };
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                .native_pixels_per_point = Some(scale);
            output = Some(ctx.run(input, |ctx| { dialog.show(ctx, &mut app); }));
        }
        let output = output.unwrap();
        let dialog_rect = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let title = if project.is_none() { "Neues Projekt" } else { "Allgemein" };
        assert_dialog_header_ink_alignment(&output, dialog_rect, title);
        let mut text = Vec::new();
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        for label in ["Name", "Projektkürzel",
            if project.is_none() { "Weiter" } else { "Speichern" }] {
            assert!(text.iter().any(|text| text == label), "{text:?}");
        }
        for hidden in ["Projektquelle", "Factory-verwaltet", "Lokaler Ordner", "Pfad auf dem Runner", "Git-Repository",
            "Basisbranch", "Harness", "Request-ID", "Provider", "Toolchain",
            "Die Runner-Zuordnung erfolgt automatisch."] {
            assert!(!text.iter().any(|text| text.contains(hidden)), "{text:?}");
        }
        let [name, key] = ctx.data_mut(|d| {
            d.get_temp::<[egui::Rect; 2]>(egui::Id::new("test-project-basic-field-rects"))
        }).unwrap();
        assert!((name.right() - key.right()).abs() <= 1.0);
        assert!(!text.iter().any(|text| text == "Runner-Zuordnung"));
        assert_eq!(text.iter().any(|text| text == "Das Repository wird von der Factory verwaltet."), project.is_some());
    }
}
