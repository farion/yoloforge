#[test]
fn reopening_drafts_reconciles_server_revisions_without_losing_edits() {
    use crate::backend::Event;
    use crate::persistence::TaskDraftBase;

    for scenario in [
        "reservation",
        "same",
        "server-only",
        "conflict",
        "legacy",
        "mcp-change",
    ] {
        let mut app = fixture();
        app.online = true;
        app.settings.task_as_draft = true;
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands.clear();
        snapshot.streams.clear();
        snapshot.questions.clear();
        let ticket = &mut snapshot.tickets[0];
        ticket.status = TicketState::Draft;
        ticket.draft = true;
        ticket.execution_command = None;
        ticket.prompt = Some("Original".into());
        ticket.files =
            vec![PromptFile::from_bytes("draft.txt".into(), b"Full attachment").unwrap()];
        let mut current = ticket.clone();
        let token = RequestId::new();
        let Dialog::Task(mut local) =
            Dialog::task(app.server.clone(), current.project_id, Some(&current))
        else {
            unreachable!()
        };
        local.draft.edit_token = Some(token);
        let local_mcps = if scenario == "mcp-change" {
            vec!["retired-mcp".into()]
        } else {
            vec![]
        };
        local.draft.local_mcps = Some(local_mcps.clone());
        local.draft.base = Some(TaskDraftBase {
            reasoning: Default::default(),
            content: local.draft.content_digest(),
            model_known: false,
            implementer: None,
        });
        if scenario != "server-only" {
            local.draft.prompt = "Local edit".into();
        }
        match scenario {
            "same" | "legacy" => current.prompt = Some("Local edit".into()),
            "server-only" | "conflict" => current.prompt = Some("Server edit".into()),
            _ => {}
        }
        if scenario == "legacy" {
            local.draft.base = None;
        }
        let local_prompt = local.draft.prompt.clone();
        local.persist(&mut app);

        // More than the single reservation increment: the local copy predates
        // metadata changes or the receipt of a previously successful save.
        current.revision.0 += 2;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0] = current.clone();
        app.edit_task(current.id);
        let Some(Dialog::TaskEditing { request, .. }) = app.dialog else {
            panic!("Editor must acquire its reservation");
        };
        current.revision.0 += 1;
        app.backend.emit_for_test(Event::Request(
            request,
            Ok(json!(TaskEdit {
                ticket: current.clone(),
                edit_token: token,
                local_mcps,
                include_project_knowledge: false,
                grill_me: false,
            })),
        ));
        app.receive();
        let Some(Dialog::Task(task)) = &app.dialog else {
            panic!("Expected editor");
        };
        assert!(task.restoring_draft);
        assert_eq!(
            app.settings.task_drafts[0].prompt, local_prompt,
            "Do not replace unsent input before comparing the full payload"
        );
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
                app.draw_dialog(ctx)
            })
        };
        for _ in 0..4 {
            let _ = draw(&mut app, vec![]);
        }
        let Some(Dialog::Task(task)) = &app.dialog else {
            panic!("Expected editor");
        };
        assert!(!task.restoring_draft);
        assert_eq!(task.draft.files, current.files);
        if scenario == "conflict" {
            assert_eq!(task.draft.prompt, local_prompt);
            assert!(task.error.is_some());
            assert!(matches!(
                task.draft.queue_resolution,
                Some(crate::persistence::DraftQueueResolution::Conflict)
            ));
            assert!(task.draft.revision.0 < current.revision.0);
            assert!(app.settings.pending.is_empty());
            continue;
        }
        let expected = if scenario == "server-only" {
            "Server edit"
        } else {
            "Local edit"
        };
        assert_eq!(task.draft.prompt, expected, "{scenario}");
        assert_eq!(task.draft.revision, current.revision, "{scenario}");
        assert_eq!(task.draft.edit_token, Some(token));
        assert!(task.error.is_none());
        let editor = task.id;
        let submit = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-action", editor, false))))
            .unwrap();
        let _ = draw(&mut app, click_events(submit.center()));
        // Complete the existing MCP settings read, then inspect the actual write.
        let read = app.next_request - 1;
        app.backend.emit_for_test(Event::Request(
            read,
            Ok(json!({
                "revision": 0, "required": [], "optional": [],
            })),
        ));
        app.receive();
        let _ = draw(&mut app, vec![]);
        let write = app
            .settings
            .pending
            .iter()
            .find(|write| crate::model_settings::submitted(&write.path, &write.body).is_some())
            .unwrap();
        let (submission, _, _) =
            crate::model_settings::submitted(&write.path, &write.body).unwrap();
        assert_eq!(submission.task.expected_revision, current.revision);
        assert_eq!(submission.task.prompt, expected);
        assert_eq!(submission.files, current.files);
        assert!(submission.draft);
        assert!(app.notices.is_empty());
        let submitted = write.id;
        current.prompt = Some(expected.into());
        current.revision.0 += 1;
        app.backend
            .emit_for_test(Event::Request(submitted, Ok(json!(current.clone()))));
        app.receive();
        let _ = draw(&mut app, vec![]);
        assert!(app.dialog.is_none(), "Close only after the save receipt");
        assert!(
            app.settings.task_drafts.is_empty(),
            "Do not resurrect a confirmed local copy"
        );

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0] = current.clone();
        app.edit_task(current.id);
        let Some(Dialog::TaskEditing { request, .. }) = app.dialog else {
            panic!("Reopening must reserve the saved draft again");
        };
        let next_token = serde_json::from_value(
            app.settings
                .pending
                .iter()
                .find(|pending| pending.id == request)
                .unwrap()
                .body["request_id"]
                .clone(),
        )
        .unwrap();
        current.revision.0 += 1;
        app.backend.emit_for_test(Event::Request(
            request,
            Ok(json!(TaskEdit {
                ticket: current.clone(),
                edit_token: next_token,
                local_mcps: vec![],
                include_project_knowledge: false,
                grill_me: false,
            })),
        ));
        app.receive();
        let Some(Dialog::Task(task)) = &app.dialog else {
            panic!("Expected reopened editor");
        };
        assert_eq!(task.draft.prompt, expected);
        assert_eq!(task.draft.revision, current.revision);
        assert!(task.error.is_none());
    }
}

#[test]
fn reopening_drafts_reconciles_models_and_preserves_full_local_options() {
    use crate::persistence::TaskDraftBase;
    let app = fixture();
    let ticket = &app.snapshot.as_ref().unwrap().tickets[0];
    let Dialog::Task(task) = Dialog::task(app.server.clone(), ticket.project_id, Some(ticket))
    else {
        unreachable!()
    };
    let mut baseline = task.draft;
    baseline.local_mcps = Some(vec!["blender".into()]);
    baseline.model_loaded = true;
    baseline.base = Some(TaskDraftBase {
        reasoning: Default::default(),
        content: baseline.content_digest(),
        model_known: true,
        implementer: None,
    });
    let model = factory_protocol::models::ModelSelection {
        access_id: "provider".into(),
        model_id: "model".into(),
    };
    let mut local = baseline.clone();
    local.prompt = "Local prompt".into();
    local.requested_runner = Some(RunnerId::new());
    local.include_project_knowledge = true;
    local.grill_me = Some(true);
    local.local_mcps = Some(vec![]);
    local.implementer = Some(model.clone());
    let mut fresh = baseline.clone();
    fresh.revision.0 += 3;
    fresh.edit_token = Some(RequestId::new());
    let rebased = local
        .rebase_onto(&fresh)
        .expect("Only the reservation changed on the server");
    assert_eq!(rebased.content_digest(), local.content_digest());
    assert_eq!(rebased.implementer, local.implementer);
    assert_eq!(rebased.revision, fresh.revision);
    assert_eq!(rebased.edit_token, fresh.edit_token);
    assert_eq!(
        rebased.base.as_ref().unwrap().content,
        fresh.content_digest()
    );

    // A server-side model change is a real conflict even when prompt and files
    // are identical to the baseline.
    fresh.implementer = Some(model.clone());
    local.implementer = None;
    assert!(local.rebase_onto(&fresh).is_none());
    let rebased = baseline
        .rebase_onto(&fresh)
        .expect("Untouched local copy uses the server");
    assert_eq!(rebased.implementer, Some(model));
    assert_eq!(rebased.revision, fresh.revision);
}
