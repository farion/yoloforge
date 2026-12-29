#[test]
fn queueing_a_draft_updates_the_list_without_waiting_for_a_snapshot() {
    use crate::backend::{Event, Failure};

    for (success, scenario) in [(false, "reservation"), (true, "reservation"),
        (true, "server-only"), (true, "local-only"), (true, "same-legacy"), (true, "conflict")] {
        let mut app = fixture();
        app.set_page(Page::Tasks);
        app.task_filter = TaskBucket::Draft.index();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.payloads_deferred = true;
        snapshot.commands.clear();
        snapshot.streams.clear();
        snapshot.questions.clear();
        let draft = &mut snapshot.tickets[0];
        draft.draft = true;
        draft.status = TicketState::Draft;
        draft.execution_command = None;
        draft.prompt = Some("Einzureihender Testentwurf".into());
        let mut draft = draft.clone();
        let file = PromptFile::from_bytes("test.txt".into(), b"Anhang").unwrap();
        let local_prompt = "Lokal fortgesetzter Entwurf";
        let token = RequestId::new();
        let Dialog::Task(mut saved) = Dialog::task(app.server.clone(), draft.project_id, Some(&draft)) else { unreachable!() };
        saved.draft.edit_token = Some(token);
        saved.draft.files.push(file.clone());
        saved.draft.local_mcps = Some(vec![]);
        saved.draft.base = Some(crate::persistence::TaskDraftBase {
            reasoning: Default::default(),
            content: saved.draft.content_digest(), model_known: false, implementer: None,
        });
        if scenario != "server-only" { saved.draft.prompt = local_prompt.into(); }
        if scenario == "same-legacy" { saved.draft.base = None; }
        if scenario != "reservation" {
            draft.revision.0 += 1;
            match scenario {
                "local-only" => {},
                "same-legacy" => draft.prompt = Some(local_prompt.into()),
                _ => draft.prompt = Some("Neu auf dem Server".into()),
            }
            if scenario != "server-only" {
                Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].revision = draft.revision;
            }
        }
        saved.persist(&mut app);
        let ctx = app.backend.context().clone();
        let input = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            events, ..Default::default()
        };
        let draw = |app: &mut App, events| ctx.run(input(events), |ctx| app.draw_shell(ctx));
        let draft_list_is_empty = |app: &mut App| {
            let mut text = Vec::new();
            for shape in draw(app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
            text.iter().any(|line| line == crate::tr!("Keine Entwürfe"))
        };
        for _ in 0..3 { assert!(!draft_list_is_empty(&mut app)); }
        let open_draft = |app: &mut App| {
            let card: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-row-title", draft.id)))).unwrap();
            let _ = draw(app, click_events(card.center()));
            let _ = draw(app, vec![]);
            assert_eq!(app.detail, Some(draft.id));
        };
        app.enqueue_draft(draft.id);
        let Some(Dialog::TaskEditing { request, enqueue: true, .. }) = app.dialog else {
            panic!("Queue action must reserve the draft first");
        };
        assert!(draft_list_is_empty(&mut app), "Hide the draft before the server responds");
        assert!(app.snapshot.as_ref().unwrap().tickets[0].draft);

        let request = if scenario == "server-only" {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].revision = draft.revision;
            app.backend.emit_for_test(Event::Request(request, Err(Failure {
                message: "Aggregate changed; reload before editing".into(), uncertain: false,
            })));
            app.receive();
            let Some(Dialog::TaskEditing { request, enqueue: true, .. }) = app.dialog else {
                panic!("The same click must retry admission when a newer draft is known");
            };
            assert_eq!(app.settings.pending[0].body["expected_revision"], json!(draft.revision));
            request
        } else { request };

        // Reacquiring an expired reservation increments the revision without touching
        // the draft content. A previously saved edit token must not block enqueueing.
        assert_eq!(app.settings.pending[0].body["edit_token"], json!(token));
        draft.revision.0 += 1;
        draft.files.push(file.clone());
        app.backend.emit_for_test(Event::Request(request, Ok(json!(TaskEdit {
            ticket: draft.clone(), edit_token: token, local_mcps: vec![], include_project_knowledge: false, grill_me: false,
        }))));
        app.receive();
        assert!(draft_list_is_empty(&mut app), "Keep it hidden between reservation and submission");
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        if scenario == "conflict" {
            assert!(app.dialog.is_none());
            assert!(app.settings.pending.is_empty(), "A newer server revision must not be overwritten");
            assert!(!draft_list_is_empty(&mut app));
            assert_eq!(app.settings.task_drafts[0].prompt, local_prompt);
            assert_eq!(app.notices.last().unwrap().0, crate::tr!(
                "Serverentwurf und lokale Änderungen lassen sich nicht sicher zusammenführen. Wähle „Lokale Änderungen separat sichern“ und danach erneut „Einreihen“."
            ));
            open_draft(&mut app);
            let separate: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-detail-separate", draft.id)))).unwrap();
            let _ = draw(&mut app, click_events(separate.center()));
            assert!(app.dialog.is_none());
            let copy = app.settings.offline_tasks[0].edit.as_ref().unwrap();
            assert_eq!(copy.prompt, local_prompt);
            assert_eq!(copy.files, [file.clone()]);
            assert!(copy.ticket.is_none());
            let _ = draw(&mut app, vec![]);
            let queue: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-detail-queue", draft.id)))).unwrap();
            let _ = draw(&mut app, click_events(queue.center()));
            let Some(Dialog::TaskEditing { request, enqueue: true, .. }) = app.dialog else {
                panic!("Retry must reserve the server draft without opening the editor");
            };
            app.backend.emit_for_test(Event::Request(request, Ok(json!(TaskEdit {
                ticket: draft.clone(), edit_token: token, local_mcps: vec![], include_project_knowledge: false, grill_me: false,
            }))));
            app.receive();
            let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        }
        let Some(Dialog::TaskQueue(task)) = &app.dialog else { panic!("Queue action must not open the editor"); };
        assert!(task.request.is_none(), "Wait for current MCP grants before submitting");
        let mcp_read = app.next_request - 1;
        assert!(app.in_flight.contains(&mcp_read));
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        assert!(matches!(&app.dialog, Some(Dialog::TaskQueue(task))
            if task.request.is_none()),
            "Keep the loading overlay open while MCP grants are loading");
        app.backend.emit_for_test(Event::Request(mcp_read, Ok(json!({
            "revision": 0, "required": [], "optional": [],
        }))));
        app.receive();
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        let Some(Dialog::TaskQueue(task)) = &app.dialog else { panic!("MCP response must continue queueing"); };
        let submit = task.request.expect("Queue action must submit automatically");
        let write = app.settings.pending.iter().find(|write| write.id == submit).unwrap();
        let (submission, _, _) = crate::model_settings::submitted(&write.path, &write.body).unwrap();
        let expected_prompt = if matches!(scenario, "server-only" | "conflict") { "Neu auf dem Server" } else { local_prompt };
        assert_eq!(submission.task.prompt, expected_prompt);
        assert_eq!(submission.task.expected_revision, draft.revision);
        assert_eq!(submission.files, [file]);
        assert!(draft_list_is_empty(&mut app));
        let stale = app.snapshot.as_ref().unwrap().as_ref().clone();
        let mut queued = draft.clone();
        queued.prompt = Some(expected_prompt.into());
        queued.draft = false;
        queued.status = TicketState::Backlog;
        queued.revision.0 += 1;
        app.backend.emit_for_test(Event::Request(submit, if success {
            Ok(json!(queued))
        } else {
            Err(Failure { message: "Revision conflict".into(), uncertain: false })
        }));
        app.receive();
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        assert!(app.dialog.is_none(), "Queue completion must not open the editor");
        assert_eq!(draft_list_is_empty(&mut app), success);
        let snapshot = app.snapshot.as_ref().unwrap();
        let ticket = &snapshot.tickets[0];
        assert_eq!(ticket.id, draft.id);
        assert_eq!(ticket.draft, !success);
        assert!(ticket.files[0].data.is_empty());
        if success {
            assert!(app.settings.task_drafts.is_empty());
            if scenario == "conflict" { assert_eq!(app.settings.offline_tasks[0].draft.prompt, local_prompt); }
            assert_eq!(task_bucket(snapshot, ticket), TaskBucket::Current);
            app.backend.emit_for_test(Event::Snapshot(Ok(stale.clone())));
            app.receive();
            assert!(draft_list_is_empty(&mut app), "An older snapshot must not resurrect the draft");
            let mut newer_draft = stale;
            newer_draft.tickets[0].revision.0 = queued.revision.0 + 1;
            app.backend.emit_for_test(Event::Snapshot(Ok(newer_draft)));
            app.receive();
            assert!(!draft_list_is_empty(&mut app), "A newer server draft remains visible");
        } else {
            assert_eq!(app.settings.task_drafts[0].prompt, local_prompt);
            assert_eq!(app.notices.last().unwrap().0, crate::tr!(
                "Intent konnte nicht eingereiht werden. Der Entwurf bleibt erhalten. Details stehen im Log."
            ));
        }
    }
}

#[test]
fn reopening_an_uncertain_task_save_reconciles_the_original_request_not_a_new_edit() {
    let mut app = fixture();
    app.online = true;
    let ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    let file = PromptFile::from_bytes("original.txt".into(), "Originalinhalt".as_bytes()).unwrap();
    let body = SubmitTask {
        runner_selection: None,
        include_project_knowledge: Some(false),
        grill_me: None,
        edit_token: Some(RequestId::new()),
        task: SaveTask {
            request_id: RequestId::new(),
            id: Some(ticket.id),
            expected_revision: ticket.revision,
            project_id: ticket.project_id,
            prompt: "Privater Entwurf".into(),
            images: vec![],
            requested_session: None,
        },
        draft: false,
        files: vec![file.clone()],
    };
    let request = app.write(
        "Aufgabe speichern",
        "POST",
        "/v1/tasks/submit".into(),
        json!(body),
    );
    app.edit_task(ticket.id);
    assert_eq!(app.settings.pending.len(), 1);
    if let Some(Dialog::Task(task)) = &app.dialog {
        assert_eq!(task.request, Some(request));
        assert_eq!(task.draft.prompt, "Privater Entwurf");
        assert_eq!(task.draft.files, vec![file]);
    } else {
        panic!("Expected locked reconciliation of the existing save");
    }
}

#[test]
fn offline_runner_keeps_its_routing_run_in_the_active_orchestrator_view() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0].connection = ConnectionState::Unreachable;
    let command = &mut snapshot.commands[0];
    command.runner_id = snapshot.runners[0].id;
    command.state = CommandState::Accepted;
    let root = command.id;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = "orchestrator".into();
    spec.read_only = true;
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::Backlog;
    ticket.execution_command = None;
    let id = ticket.id;
    snapshot.intent_routing_commands.insert(id, root);
    assert_eq!(task_display_status(snapshot, &snapshot.tickets[0]), crate::tr!("Wartet auf Runner"));
    assert_eq!(snapshot.tickets[0].status, TicketState::Backlog,
        "the offline routing run does not mutate the canonical queued state");
    app.view_intent(id);
    assert!(app.dialog.is_none());
    let active = app.active_tab - 1;
    assert_eq!(app.tabs[active].root, root);
    assert_eq!(app.tabs[active].selected_execution, Some(root));
    assert!(app.tabs[active].awaiting_session, "The default view follows the Orchestrator log until implementation is assigned");
    assert_eq!(crate::project_agents::log_role(&app, active), Some("orchestrator"));
    app.view_intent_run(id, Some(root));
    assert_eq!(app.tabs.len(), 1);
    let tab = &app.tabs[app.active_tab - 1];
    assert_eq!(tab.root, root);
    assert_eq!(tab.selected_execution, Some(root));
    assert!(!tab.awaiting_session, "An explicit execution link still selects the known run");
}

#[test]
fn a_snapshot_in_flight_cannot_resurrect_a_deleted_intent() {
    let mut app = fixture();
    let before = app.snapshot.as_ref().unwrap().as_ref().clone();
    let ticket = before.tickets[0].id;
    let request = app.write("Intent löschen", "DELETE", format!("/v1/tasks/{ticket}"),
        json!({"request_id": RequestId::new()}));
    app.backend.emit_for_test(crate::backend::Event::Request(request,
        Ok(json!({"id": ticket, "status": "cancelled"}))));
    app.receive();
    assert!(!app.snapshot.as_ref().unwrap().tickets.iter().any(|t| t.id == ticket));
    let mut after = before.clone();
    after.tickets.retain(|t| t.id != ticket);
    after.event_cursor += 1;
    for snapshot in [before.clone(), after, before] {
        app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
        app.receive();
        assert!(!app.snapshot.as_ref().unwrap().tickets.iter().any(|t| t.id == ticket));
    }
}

#[test]
fn navigation_restores_project_scoped_search_and_filter_without_stale_details() {
    let mut app = fixture();
    let project = app.settings.project;
    app.settings.page = Page::Tasks;
    app.query = "Grüße".into();
    app.task_filter = 1;
    app.set_page(Page::Sessions);
    assert!(app.query.is_empty());
    app.set_page(Page::Tasks);
    assert_eq!(app.query, "Grüße");
    assert_eq!(app.task_filter, 1);
    app.set_project(Some(ProjectId::new()));
    assert!(app.query.is_empty());
    assert_eq!(app.task_filter, 0);
    app.set_project(project);
    assert_eq!(app.query, "Grüße");
}

#[test]
fn every_page_and_dialog_renders_at_small_and_large_sizes_without_writes() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let pages = [
        Page::Tasks,
        Page::Sessions,
        Page::Orchestrator,
        Page::Supervisor,
        Page::Diagnostics,
        Page::Overview,
        Page::Infrastructure,
    ];
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for page in pages {
            app.settings.page = page;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            );
            assert!(!output.shapes.is_empty());
        }
        let project = app.settings.project.unwrap();
        for mut dialog in [
            Dialog::task(app.server.clone(), project, None),
            Dialog::FactorySettings,
            Dialog::connection(app.server.clone()),
            Dialog::ConnectionInfo,
            Dialog::project_settings(project),
        ] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    dialog.show(ctx, &mut app);
                },
            );
            assert!(!output.shapes.is_empty());
        }
    }
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn pages_keep_the_breadcrumb_without_repeating_the_page_heading() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let repeated = [
        "Intents",
        "Fragen",
        "Sessions",
        "Orchestrator",
        "Supervisor",
        "Runner · alle Projekte",
        "Diagnose",
        "Benachrichtigungen · alle Projekte",
        "Factory Overview",
        "Einstellungen",
    ];
    for page in [
        Page::Tasks,
        Page::Sessions,
        Page::Orchestrator,
        Page::Supervisor,
        Page::Overview,
        Page::Infrastructure,
        Page::Diagnostics,
    ] {
        app.settings.page = page;
        let mut output = None;
        for _ in 0..4 {
            output = Some(ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1360.0, 900.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            ));
        }
        let output = output.unwrap();
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert!(
            text.iter()
                .any(|text| text.contains(&format!("›  {}", page.title()))),
            "{page:?}: breadcrumb missing"
        );
        fn has_repeated_heading(shape: &egui::epaint::Shape, titles: &[&str]) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    titles.contains(&t.galley.job.text.as_str())
                        && t.galley
                            .job
                            .sections
                            .iter()
                            .any(|s| s.format.font_id.size == 27.0)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().any(|s| has_repeated_heading(s, titles))
                }
                _ => false,
            }
        }
        assert!(
            !output
                .shapes
                .iter()
                .any(|s| has_repeated_heading(&s.shape, &repeated)),
            "{page:?} repeats its title in the content"
        );
    }
}

#[test]
fn overview_header_has_no_integrator_action() {
    use factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY;

    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
        let mut app = fixture();
        app.settings.page = Page::Overview;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(FACTORY_MERGER_CAPABILITY.into());
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();

        draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let header = rect("test-page-header");
        let title = format!("Projekt 界  ›  {}", Page::Overview.title());
        let breadcrumb = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == title => Some(t.galley.rect.translate(t.pos.to_vec2())),
            _ => None,
        }).expect("overview breadcrumb");
        assert!(header.contains_rect(breadcrumb));
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert!(!text.iter().any(|text| text == crate::tr!("Integrator öffnen")));
        assert_eq!(app.active_tab, 0);
    }
}

#[test]
fn draft_cards_open_the_prefilled_editor_without_optional_editable_task_metadata() {
    for target in ["test-task-row-title", "test-task-row-prompt", "test-task-card"] {
        assert_draft_card_opens_editor(target);
    }
}

fn assert_draft_card_opens_editor(target: &str) {
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    snapshot.streams.clear();
    snapshot.questions.clear();
    snapshot.editable_tasks.clear();
    snapshot.server_capabilities.push(DELETE_TASK_CAPABILITY.into());
    let ticket = &mut snapshot.tickets[0];
    ticket.draft = true;
    ticket.status = TicketState::Draft;
    ticket.execution_command = None;
    ticket.prompt = Some("This is the draft prompt".into());
    let mut ticket = ticket.clone();
    let id = ticket.id;
    app.task_filter = TaskBucket::Draft.index();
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
            |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); },
        )
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let rect: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new((target, id)))).unwrap();
    let pos = if target == "test-task-card" { rect.left_center() + egui::vec2(6.0, 0.0) } else { rect.center() };
    let _ = draw(&mut app, click_events(pos));
    assert!(app.detail.is_none());
    let Some(Dialog::TaskEditing { id: edited, request, enqueue: false }) = app.dialog else {
        panic!("{target} must reserve the draft for editing");
    };
    assert_eq!(edited, id);
    assert!(app.tabs.is_empty());
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].path, format!("/v1/tasks/{id}/edit"));
    assert!(
        app.settings.task_drafts.is_empty(),
        "Never bypass the server reservation"
    );
    let file = PromptFile::from_bytes("draft.txt".into(), b"Full attachment").unwrap();
    ticket.files.push(file.clone());
    ticket.revision.0 += 1;
    let edit_token = serde_json::from_value(app.settings.pending[0].body["request_id"].clone()).unwrap();
    app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(TaskEdit {
        ticket: ticket.clone(), edit_token, local_mcps: vec![], include_project_knowledge: true, grill_me: true,
    }))));
    app.receive();
    let Some(Dialog::Task(task)) = &app.dialog else { panic!("Expected the shared intent composer"); };
    assert!(!task.read_only);
    assert_eq!(task.draft.ticket, Some(id));
    assert_eq!(task.draft.prompt, "This is the draft prompt");
    assert_eq!(task.draft.files, [file.clone()]);
    assert!(task.draft.include_project_knowledge);
    assert_eq!(task.draft.grill_me, Some(true));
    assert!(app.settings.pending.is_empty(), "Opening a draft does not submit it");
    if target != "test-task-card" { return; }
    let editor = task.id;
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let delete: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-draft-delete", editor)))).unwrap();
    let _ = draw(&mut app, click_events(delete.center()));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    assert!(app.settings.pending.is_empty(), "Opening confirmation must not delete");
    let _ = draw(&mut app, vec![egui::Event::Key { key: egui::Key::Escape,
        physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if task.id == editor && task.draft.files == [file]));
    assert!(app.settings.pending.is_empty(), "Cancelling confirmation must not delete");
    let _ = draw(&mut app, click_events(delete.center()));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let confirm: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-task-delete-confirm"))).unwrap();
    let _ = draw(&mut app, click_events(confirm.center()));
    let [pending] = app.settings.pending.as_slice() else { panic!("expected one delete request"); };
    assert_eq!(pending.method, "DELETE");
    assert_eq!(pending.path, format!("/v1/tasks/{id}/intent"));
    ticket.status = TicketState::Cancelled;
    ticket.draft = false;
    app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(ticket))));
    app.receive();
    let _ = draw(&mut app, vec![]);
    assert!(app.dialog.is_none());
    assert!(app.settings.task_drafts.is_empty());
}

pub(crate) fn shape_text(shape: &egui::epaint::Shape, text: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(value) => text.push(value.galley.job.text.clone()),
        egui::epaint::Shape::Vec(shapes) => {
            for shape in shapes {
                shape_text(shape, text);
            }
        }
        _ => {}
    }
}

#[test]
fn diagnostics_keep_action_errors_visible_with_an_unrelated_event_filter() {
    let mut app = fixture();
    app.set_page(Page::Diagnostics);
    app.query = "unrelated event query".into();
    app.action_errors.push((1, "Runner confirmation timed out".into()));
    let ctx = app.backend.context().clone();
    let mut text = vec![];
    for _ in 0..4 {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 760.0))),
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        );
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
    }
    assert!(text.iter().any(|line| line.contains("Runner confirmation timed out")));
}

#[test]
fn log_filters_gui_factory_and_individual_runners() {
    let mut app = fixture();
    app.set_page(Page::Diagnostics);
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    let other = RunnerId::new();
    app.action_errors.push((1, "GUI error fixture".into()));
    app.events = [
        FactoryEvent { sequence: 2, kind: "command.created".into(), aggregate_id: "scheduled-fixture".into(),
            created_unix_ms: 2, payload: json!({"runner_id": runner, "state": "pending"}) },
        FactoryEvent { sequence: 3, kind: "command.updated".into(), aggregate_id: "runner-fixture".into(),
            created_unix_ms: 3, payload: json!({"runner_id": runner, "state": "failed", "detail": "raw-private-fixture"}) },
        FactoryEvent { sequence: 4, kind: "command.updated".into(), aggregate_id: "other-fixture".into(),
            created_unix_ms: 4, payload: json!({"runner_id": other, "state": "succeeded"}) },
    ].into_iter().collect();
    use crate::views::LogSource;
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for (filter, expected) in [(None, [true; 4]),
            (Some(LogSource::Gui), [true, false, false, false]),
            (Some(LogSource::Factory), [false, true, false, false]),
            (Some(LogSource::Runner(runner)), [false, false, true, false])]
        {
            app.log_source = filter;
            let mut text = vec![];
            for _ in 0..3 {
                let frame = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| app.draw_shell(ctx));
                let area = ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-log-area"))).unwrap();
                assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(rect) if rect.fill == egui::Color32::BLACK
                        && (rect.rect.min - area.min).length() <= 1.0
                        && (rect.rect.right() - area.right()).abs() <= 1.0)));
                text.clear();
                for shape in &frame.shapes { shape_text(&shape.shape, &mut text); }
            }
            for (needle, expected) in ["GUI error fixture", "scheduled-fixture", "runner-fixture", "other-fixture"].into_iter().zip(expected) {
                assert_eq!(text.iter().any(|line| line.contains(needle)), expected, "{needle}: {text:?}");
            }
            assert!(!text.iter().any(|line| line.contains("raw-private-fixture")));
        }
    }
}

#[test]
fn saved_runner_page_opens_infrastructure_instead() {
    assert_eq!(serde_json::from_value::<Page>(json!("Runners")).unwrap(), Page::Infrastructure);
}

#[test]
fn empty_project_lists_center_the_matching_icon_and_short_message_below_the_toolbar() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets.clear();
    snapshot.commands.clear();
    snapshot.questions.clear();
    let ctx = app.backend.context().clone();
    for (page, expected) in [
        (Page::Tasks, crate::tr!("Keine Aufgaben")),
        (Page::Sessions, "Keine Sessions"),
        (Page::Orchestrator, "Keine Orchestrator-Läufe"),
        (Page::Supervisor, "Keine Supervisor-Läufe"),
        (Page::Memorizer, "Keine Memorizer-Läufe"),
    ] {
        app.set_page(page);
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
            let draw = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let _ = ctx.run(draw(), |ctx| app.draw_shell(ctx));
            let output = ctx.run(draw(), |ctx| app.draw_shell(ctx));
            let mut text = Vec::new();
            for shape in &output.shapes {
                shape_text(&shape.shape, &mut text);
            }
            assert!(text.iter().any(|value| value == expected), "{page:?}: {text:?}");
            assert!(text.iter().any(|value| value == page.icon()), "{page:?}: {text:?}");
            let (bounds, state): (egui::Rect, egui::Rect) =
                ctx.data_mut(|d| d.get_temp(egui::Id::new("test-list-empty-state"))).unwrap();
            assert!(bounds.height() > 200.0);
            assert!((bounds.center() - state.center()).length() < 1.0, "{bounds:?} {state:?}");
        }
    }
}

#[test]
fn overview_menu_shows_activity_only_for_the_selected_project() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets[0].status = TicketState::ImplementationNeedsReply;
    let mut other = snapshot.projects[0].clone();
    other.id = ProjectId::new();
    app.settings.project = Some(other.id);
    app.settings.page = Page::Tasks;
    snapshot.projects.push(other);

    let ctx = app.backend.context().clone();
    let mut time = 0.5;
    let mut draw = |app: &mut App| {
        time += 0.03;
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            time: Some(time),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let row = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", Page::Overview)))).unwrap();
        let spinner = output.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else { return None };
            (text.galley.job.text == egui_phosphor::regular::GEAR_SIX
                && row.contains(text.pos)).then_some(text.angle)
        });
        (row, spinner)
    };
    let _ = draw(&mut app);
    let (idle_row, spinner) = draw(&mut app);
    assert!(spinner.is_none(), "Waiting for input is not active work");

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    snapshot.tickets[0].status = TicketState::InProgress;
    let busy_project = snapshot.tickets[0].project_id;
    assert!(draw(&mut app).1.is_none(), "Work in another project must not show the spinner");
    app.set_project(Some(busy_project));
    let (busy_row, spinner) = draw(&mut app);
    assert!((busy_row.width() - idle_row.width()).abs() <= 2.0);
    let spinner = spinner.expect("Active work in the selected project must show the spinner");
    assert_ne!(draw(&mut app).1.unwrap(), spinner, "The spinner should animate");
    assert_eq!(app.settings.page, Page::Tasks);

    app.online = false;
    assert!(draw(&mut app).1.is_none(), "Cached work must not animate offline");
}

