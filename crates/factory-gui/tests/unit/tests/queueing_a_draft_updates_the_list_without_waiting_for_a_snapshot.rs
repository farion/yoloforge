#[test]
fn queueing_a_draft_updates_the_list_without_waiting_for_a_snapshot() {
    use crate::backend::{Event, Failure};

    for (success, scenario) in [
        (false, "reservation"),
        (true, "reservation"),
        (true, "server-only"),
        (true, "local-only"),
        (true, "same-legacy"),
        (true, "conflict"),
    ] {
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
        let Dialog::Task(mut saved) =
            Dialog::task(app.server.clone(), draft.project_id, Some(&draft))
        else {
            unreachable!()
        };
        saved.draft.edit_token = Some(token);
        saved.draft.files.push(file.clone());
        saved.draft.local_mcps = Some(vec![]);
        saved.draft.base = Some(crate::persistence::TaskDraftBase {
            reasoning: Default::default(),
            content: saved.draft.content_digest(),
            model_known: false,
            implementer: None,
        });
        if scenario != "server-only" {
            saved.draft.prompt = local_prompt.into();
        }
        if scenario == "same-legacy" {
            saved.draft.base = None;
        }
        if scenario != "reservation" {
            draft.revision.0 += 1;
            match scenario {
                "local-only" => {}
                "same-legacy" => draft.prompt = Some(local_prompt.into()),
                _ => draft.prompt = Some("Neu auf dem Server".into()),
            }
            if scenario != "server-only" {
                Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].revision = draft.revision;
            }
        }
        saved.persist(&mut app);
        let ctx = app.backend.context().clone();
        let input = |events| frame_input(egui::vec2(1100.0, 800.0), events);
        let draw = |app: &mut App, events| ctx.run(input(events), |ctx| app.draw_shell(ctx));
        let draft_list_is_empty = |app: &mut App| {
            let text = frame_text(&draw(app, vec![]));
            text.iter().any(|line| line == crate::tr!("Keine Entwürfe"))
        };
        for _ in 0..3 {
            assert!(!draft_list_is_empty(&mut app));
        }
        let open_draft = |app: &mut App| {
            let card: egui::Rect = ctx
                .data(|d| d.get_temp(egui::Id::new(("test-task-row-title", draft.id))))
                .unwrap();
            let _ = draw(app, click_events(card.center()));
            let _ = draw(app, vec![]);
            assert_eq!(app.detail, Some(draft.id));
        };
        app.enqueue_draft(draft.id);
        let Some(Dialog::TaskEditing {
            request,
            enqueue: true,
            ..
        }) = app.dialog
        else {
            panic!("Queue action must reserve the draft first");
        };
        assert!(
            draft_list_is_empty(&mut app),
            "Hide the draft before the server responds"
        );
        assert!(app.snapshot.as_ref().unwrap().tickets[0].draft);

        let request = if scenario == "server-only" {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].revision = draft.revision;
            app.backend.emit_for_test(Event::Request(
                request,
                Err(Failure {
                    message: "Aggregate changed; reload before editing".into(),
                    uncertain: false,
                }),
            ));
            app.receive();
            let Some(Dialog::TaskEditing {
                request,
                enqueue: true,
                ..
            }) = app.dialog
            else {
                panic!("The same click must retry admission when a newer draft is known");
            };
            assert_eq!(
                app.settings.pending[0].body["expected_revision"],
                json!(draft.revision)
            );
            request
        } else {
            request
        };

        // Reacquiring an expired reservation increments the revision without touching
        // the draft content. A previously saved edit token must not block enqueueing.
        assert_eq!(app.settings.pending[0].body["edit_token"], json!(token));
        draft.revision.0 += 1;
        draft.files.push(file.clone());
        app.backend.emit_for_test(Event::Request(
            request,
            Ok(json!(TaskEdit {
                ticket: draft.clone(),
                edit_token: token,
                local_mcps: vec![],
                include_project_knowledge: false,
                grill_me: false,
            })),
        ));
        app.receive();
        assert!(
            draft_list_is_empty(&mut app),
            "Keep it hidden between reservation and submission"
        );
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        if scenario == "conflict" {
            assert!(app.dialog.is_none());
            assert!(
                app.settings.pending.is_empty(),
                "A newer server revision must not be overwritten"
            );
            assert!(!draft_list_is_empty(&mut app));
            assert_eq!(app.settings.task_drafts[0].prompt, local_prompt);
            assert_eq!(app.notices.last().unwrap().0, crate::tr!(
                "Serverentwurf und lokale Änderungen lassen sich nicht sicher zusammenführen. Wähle „Lokale Änderungen separat sichern“ und danach erneut „Einreihen“."
            ));
            open_draft(&mut app);
            let separate: egui::Rect = ctx
                .data(|d| d.get_temp(egui::Id::new(("test-task-detail-separate", draft.id))))
                .unwrap();
            let _ = draw(&mut app, click_events(separate.center()));
            assert!(app.dialog.is_none());
            let copy = app.settings.offline_tasks[0].edit.as_ref().unwrap();
            assert_eq!(copy.prompt, local_prompt);
            assert_eq!(copy.files, [file.clone()]);
            assert!(copy.ticket.is_none());
            let _ = draw(&mut app, vec![]);
            let queue: egui::Rect = ctx
                .data(|d| d.get_temp(egui::Id::new(("test-task-detail-queue", draft.id))))
                .unwrap();
            let _ = draw(&mut app, click_events(queue.center()));
            let Some(Dialog::TaskEditing {
                request,
                enqueue: true,
                ..
            }) = app.dialog
            else {
                panic!("Retry must reserve the server draft without opening the editor");
            };
            app.backend.emit_for_test(Event::Request(
                request,
                Ok(json!(TaskEdit {
                    ticket: draft.clone(),
                    edit_token: token,
                    local_mcps: vec![],
                    include_project_knowledge: false,
                    grill_me: false,
                })),
            ));
            app.receive();
            let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        }
        let Some(Dialog::TaskQueue(task)) = &app.dialog else {
            panic!("Queue action must not open the editor");
        };
        assert!(
            task.request.is_none(),
            "Wait for current MCP grants before submitting"
        );
        let mcp_read = app.next_request - 1;
        assert!(app.in_flight.contains(&mcp_read));
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        assert!(
            matches!(&app.dialog, Some(Dialog::TaskQueue(task))
            if task.request.is_none()),
            "Keep the loading overlay open while MCP grants are loading"
        );
        app.backend.emit_for_test(Event::Request(
            mcp_read,
            Ok(json!({
                "revision": 0, "required": [], "optional": [],
            })),
        ));
        app.receive();
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        let Some(Dialog::TaskQueue(task)) = &app.dialog else {
            panic!("MCP response must continue queueing");
        };
        let submit = task
            .request
            .expect("Queue action must submit automatically");
        let write = app
            .settings
            .pending
            .iter()
            .find(|write| write.id == submit)
            .unwrap();
        let (submission, _, _) =
            crate::model_settings::submitted(&write.path, &write.body).unwrap();
        let expected_prompt = if matches!(scenario, "server-only" | "conflict") {
            "Neu auf dem Server"
        } else {
            local_prompt
        };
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
        app.backend.emit_for_test(Event::Request(
            submit,
            if success {
                Ok(json!(queued))
            } else {
                Err(Failure {
                    message: "Revision conflict".into(),
                    uncertain: false,
                })
            },
        ));
        app.receive();
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        assert!(
            app.dialog.is_none(),
            "Queue completion must not open the editor"
        );
        assert_eq!(draft_list_is_empty(&mut app), success);
        let snapshot = app.snapshot.as_ref().unwrap();
        let ticket = &snapshot.tickets[0];
        assert_eq!(ticket.id, draft.id);
        assert_eq!(ticket.draft, !success);
        assert!(ticket.files[0].data.is_empty());
        if success {
            assert!(app.settings.task_drafts.is_empty());
            if scenario == "conflict" {
                assert_eq!(app.settings.offline_tasks[0].draft.prompt, local_prompt);
            }
            assert_eq!(task_bucket(snapshot, ticket), TaskBucket::Current);
            app.backend
                .emit_for_test(Event::Snapshot(Ok(stale.clone())));
            app.receive();
            assert!(
                draft_list_is_empty(&mut app),
                "An older snapshot must not resurrect the draft"
            );
            let mut newer_draft = stale;
            newer_draft.tickets[0].revision.0 = queued.revision.0 + 1;
            app.backend.emit_for_test(Event::Snapshot(Ok(newer_draft)));
            app.receive();
            assert!(
                !draft_list_is_empty(&mut app),
                "A newer server draft remains visible"
            );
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
    assert_eq!(
        task_display_status(snapshot, &snapshot.tickets[0]),
        crate::tr!("Wartet auf Runner")
    );
    assert_eq!(
        snapshot.tickets[0].status,
        TicketState::Backlog,
        "the offline routing run does not mutate the canonical queued state"
    );
    app.view_intent(id);
    assert!(app.dialog.is_none());
    let active = app.active_tab - 1;
    assert_eq!(app.tabs[active].root, root);
    assert_eq!(app.tabs[active].selected_execution, Some(root));
    assert!(
        app.tabs[active].awaiting_session,
        "The default view follows the Orchestrator log until implementation is assigned"
    );
    assert_eq!(
        crate::project_agents::log_role(&app, active),
        Some("orchestrator")
    );
    app.view_intent_run(id, Some(root));
    assert_eq!(app.tabs.len(), 1);
    let tab = &app.tabs[app.active_tab - 1];
    assert_eq!(tab.root, root);
    assert_eq!(tab.selected_execution, Some(root));
    assert!(
        !tab.awaiting_session,
        "An explicit execution link still selects the known run"
    );
}

#[test]
fn a_snapshot_in_flight_cannot_resurrect_a_deleted_intent() {
    let mut app = fixture();
    let before = app.snapshot.as_ref().unwrap().as_ref().clone();
    let ticket = before.tickets[0].id;
    let request = app.write(
        "Intent löschen",
        "DELETE",
        format!("/v1/tasks/{ticket}"),
        json!({"request_id": RequestId::new()}),
    );
    app.backend.emit_for_test(crate::backend::Event::Request(
        request,
        Ok(json!({"id": ticket, "status": "cancelled"})),
    ));
    app.receive();
    assert!(!app
        .snapshot
        .as_ref()
        .unwrap()
        .tickets
        .iter()
        .any(|t| t.id == ticket));
    let mut after = before.clone();
    after.tickets.retain(|t| t.id != ticket);
    after.event_cursor += 1;
    for snapshot in [before.clone(), after, before] {
        app.backend
            .emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
        app.receive();
        assert!(!app
            .snapshot
            .as_ref()
            .unwrap()
            .tickets
            .iter()
            .any(|t| t.id == ticket));
    }
}
