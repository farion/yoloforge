#[test]
fn intent_integrator_uses_one_project_task_with_its_owned_native_history() {
    // Cover a short virtualized viewport and full timelines at both widths.
    for size in [
        egui::vec2(820.0, 560.0),
        egui::vec2(820.0, 900.0),
        egui::vec2(1440.0, 1000.0),
    ] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let ticket = snapshot.tickets[0].id;
        let mut git = snapshot.commands[0].clone();
        let source = git.id;
        git.id = CommandId::new();
        git.created_unix_ms += 1;
        git.state = CommandState::Failed;
        let spec = git.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
        let git_id = git.id;
        let mut agent = git.clone();
        agent.id = CommandId::new();
        agent.created_unix_ms += 1;
        agent.state = CommandState::Accepted;
        agent.agent_spec.as_mut().unwrap().prompt = format!("{MERGE_PARENT_PREFIX}{git_id}");
        let agent_id = agent.id;
        snapshot.tickets[0].execution_command = Some(agent_id);
        snapshot.commands.extend([git, agent.clone()]);
        assert_eq!(
            intent_stage_attempt(snapshot, &snapshot.tickets[0], &agent, "Integrator"),
            Some(1)
        );
        assert!(
            !crate::overview::intent_status_label(snapshot, &snapshot.tickets[0])
                .contains("Versuch 2")
        );

        app.view_intent_run(ticket, Some(agent_id));
        // Inspect the complete timeline from the beginning, not the live tail.
        app.tabs[app.active_tab - 1].follow = false;
        app.tabs[app.active_tab - 1].scroll_to_end = false;
        complete_session_archive_reads(&mut app);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| shell_frame(app, size, events);
        let _ = draw(&mut app, vec![]);
        let text = frame_text(&draw(&mut app, vec![]));
        assert!(!text.iter().any(|text| text == "Git Merge"));
        assert!(text.iter().any(|text| text == "Integrator"));
        assert!(!text.iter().any(|text| text.contains("Versuch 2")));
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", "Git Merge"))))
            .is_none());
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-attempt-menu")))
            .is_none());
        let tab = &mut app.tabs[app.active_tab - 1];
        for (sequence, command, time, text) in [
            (1, git_id, 2, "Submission archive"),
            (2, agent_id, 4, "OpenCode repair"),
        ] {
            tab.archives.insert(
                command,
                vec![Arc::new(ArchivedMessage {
                    sequence,
                    sample_revision: 1,
                    captured_unix_ms: time,
                    message: json!({"type":"assistant","id":command.to_string(),"text":text}),
                })],
            );
        }
        tab.follow = false;
        tab.scroll_to_end = false;

        let integration = serde_json::from_value(serde_json::json!({
            "progress":{"integration":1,"status":"integrated","target_confirmed":false,"working":false},
            "steps":[],
            "timeline":{
                "root":agent_id,"preparing":false,"blocker":null,
                "tasks":[{"integration":1,"source":"intent/source","title":"Test integration","intent_key":"TEST-625",
                    "commands":[agent_id],"progress":{"integration":1,"status":"integrated",
                        "commit":"candidate","branch":"main","target_confirmed":false,"working":false,"blocker":null}}],
                "git_operations":[],
                "integration_events":[{"sequence":1,"integration":1,"at_ms":3,"step":"conflict",
                    "commit":"candidate","branch":null,"directory":null,"blocker":null}]
            }
        })).unwrap();
        assert_eq!(
            crate::project_merger_view::intent_result(
                Some(TicketState::IntegrationQueued),
                Some(&integration)
            ),
            Some((
                crate::tr!("Integration abgeschlossen: im Factory-Stand übernommen."),
                crate::app::GREEN
            ))
        );
        assert_eq!(
            crate::project_merger_view::intent_result(Some(TicketState::WaitingAcceptance), None),
            Some((
                crate::tr!("Ergebnis an die Abnahme übergeben."),
                crate::app::GREEN
            ))
        );
        app.intent_integrations
            .insert(ticket, Arc::new(integration));
        // A newly received timeline replaces stale preparation/blocker flags
        // left by the previously loaded view.
        app.tabs[app.active_tab - 1].merger_preparing = true;
        app.tabs[app.active_tab - 1].merger_blocker = Some("target_checkout".into());
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status =
            TicketState::TargetMainConfirmed;
        let visible_text = |output: egui::FullOutput| frame_text(&output);
        let _ = draw(&mut app, vec![]);
        let text = visible_text(draw(&mut app, vec![]));
        assert_eq!(
            text.iter()
                .filter(|line| line.contains("OpenCode repair"))
                .count(),
            1,
            "owned native history is visible without expanding a parent: {text:?}"
        );
        assert!(
            !text.iter().any(|line| line.contains("Submission archive")),
            "the submission's historical source is not owned by this integration"
        );
        let conflict = text
            .iter()
            .position(|line| line.contains("Git-Konflikt auflösen"))
            .expect("the Factory event is visible in the flat timeline");
        let repair = text
            .iter()
            .position(|line| line.contains("OpenCode repair"))
            .unwrap();
        assert!(
            conflict < repair,
            "the native answer follows the conflict event: {text:?}"
        );
        assert!(!text
            .iter()
            .any(|line| line.contains("Integrator wird vorbereitet.")));
        let project = app.tabs[app.active_tab - 1].project;
        assert!(
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((
                "test-integrator-task",
                project,
                "integration/1"
            ))))
            .is_none(),
            "Intent history must not be hidden behind an integration parent"
        );
        assert!(!app.tabs[app.active_tab - 1].merger_preparing);
        assert!(app.tabs[app.active_tab - 1].merger_blocker.is_none());
        assert_eq!(app.tabs[app.active_tab - 1].merger_tasks.len(), 1);
        assert!(
            crate::project_agents::integrator_log(&app, ticket).is_none(),
            "no parallel Factory event-log request"
        );

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        agent.id = CommandId::new();
        agent.created_unix_ms += 1;
        agent.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: agent_id,
            previous_command_id: agent_id,
        });
        snapshot.commands.push(agent.clone());
        assert_eq!(
            intent_stage_attempt(snapshot, &snapshot.tickets[0], &agent, "Integrator"),
            Some(2)
        );
        assert!(
            !app.tabs[app.active_tab - 1].archive_in_phase(Some(snapshot), agent.id),
            "a shared-session continuation is not owned until assigned to this integration"
        );
        let mut unrelated = agent;
        unrelated.id = CommandId::new();
        unrelated.stream_id = StreamId::new();
        snapshot.commands.push(unrelated.clone());
        assert!(!app.tabs[app.active_tab - 1].archive_in_phase(Some(snapshot), unrelated.id));
    }
}

#[test]
fn opencode_tab_switches_runs_without_opening_another_tab() {
    for (size, wraps) in [
        (egui::vec2(820.0, 560.0), true),
        (egui::vec2(1440.0, 1000.0), false),
    ] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        let intent = snapshot.tickets[0].id;
        snapshot.tickets[0].key = "PARITY-42".into();
        snapshot.tickets[0].intent_title = Some("Vorschau verbessern".into());
        let mut discussion = snapshot.commands[0].clone();
        discussion.id = CommandId::new();
        let discussion_id = discussion.id;
        let spec = discussion.agent_spec.as_mut().unwrap();
        spec.discussion = true;
        spec.read_only = true;
        let mut git = snapshot.commands[0].clone();
        git.id = CommandId::new();
        let spec = git.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{root}");
        let mut merger = git.clone();
        merger.id = CommandId::new();
        merger.created_unix_ms += 1;
        let merger_id = merger.id;
        merger.agent_spec.as_mut().unwrap().prompt = format!("{MERGE_PARENT_PREFIX}{}", git.id);
        snapshot.commands.extend([discussion, git, merger]);
        let mut review = snapshot.commands[0].clone();
        review.id = CommandId::new();
        review.created_unix_ms = 1;
        let spec = review.agent_spec.as_mut().unwrap();
        spec.role = "reviewer".into();
        spec.read_only = true;
        spec.review_of = Some(intent);
        let first_review = review.id;
        snapshot.commands.push(review.clone());
        review.id = CommandId::new();
        review.created_unix_ms = 2;
        let latest_review = review.id;
        snapshot.commands.push(review.clone());
        review.id = CommandId::new();
        review.created_unix_ms = 3;
        let latest_turn = review.id;
        let spec = review.agent_spec.as_mut().unwrap();
        spec.review_source = Some(CommandId::new());
        spec.continuation = Some(SessionContinuation {
            root_command_id: latest_review,
            previous_command_id: latest_review,
        });
        snapshot.commands.push(review);

        let ctx = app.backend.context().clone();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let draw = |app: &mut App, events| {
            ctx.run(frame_input(size, events), |ctx| {
                complete_session_archive_reads(app);
                if app.active_tab > 0 {
                    app.draw_shell(ctx);
                }
                app.draw_dialog(ctx);
            })
        };
        let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(id)).unwrap();
        let toggle = egui::Id::new("test-intent-sidebar-toggle");
        let close = egui::Id::new("test-dialog-close-rect");
        let more = egui::Id::new("test-session-more");
        let roles = ["Discussion", "Implementer", "Reviewer", "Integrator"]
            .map(|role| egui::Id::new(("test-session-role", role)));
        let reviewer = roles[2];
        let transcript = || {
            ctx.data(|data| {
                data.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))
            })
            .unwrap()
            .1
        };
        let assert_header_fill = |output: &egui::FullOutput, action| {
            let bounds = rect(egui::Id::new("test-page-header"));
            let header = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == ctx.style().visuals.panel_fill && rect.rect == bounds =>
                    {
                        Some(rect.rect.intersect(shape.clip_rect))
                    }
                    _ => None,
                })
                .expect("OpenCode should paint a separate header background");
            assert!(
                (header.left() - rect(egui::Id::new("test-sidebar-panel")).right()).abs() <= 1.0,
                "{header:?}"
            );
            assert!(header.contains_rect(rect(action)));
            assert!(roles.iter().all(|&id| header.contains_rect(rect(id))));
            assert_eq!(rect(roles[0]).top() < rect(roles[3]).top(), wraps);
            let last_row_bottom = roles
                .iter()
                .map(|&id| rect(id).bottom())
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(
                (last_row_bottom - header.bottom()).abs() <= 1.0,
                "Phase tabs end at {last_row_bottom}, but the header ends at {}",
                header.bottom()
            );
            let transcript = transcript();
            let body = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == egui::Color32::BLACK
                            && rect.rect.contains_rect(transcript) =>
                    {
                        Some(rect.rect.intersect(shape.clip_rect))
                    }
                    _ => None,
                })
                .expect("OpenCode should paint a separate transcript background");
            assert!(
                (body.top() - header.bottom()).abs() <= 1.0,
                "{header:?} / {body:?}"
            );
        };
        let sidebar_drawn = |output: &egui::FullOutput| {
            let text = frame_text(&output);
            text.iter().any(|text| text == "PARITY-42")
        };

        app.view_intent(intent);
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let text = frame_text(&output);
        assert!(text
            .iter()
            .any(|text| text.contains("PARITY-42") && text.contains("Vorschau verbessern")));
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        assert_header_fill(&output, more);
        assert!(
            !sidebar_drawn(&output),
            "The tab has no separate intent sidebar"
        );
        assert!(ctx
            .data(|data| data.get_temp::<egui::Rect>(close))
            .is_none());
        let pill = rect(egui::Id::new("test-intent-title-pill"));
        let title = rect(egui::Id::new("test-intent-title"));
        assert!(title.right() < pill.left() && pill.right() < rect(more).left());
        assert!(ctx
            .data(|data| data.get_temp::<egui::Rect>(toggle))
            .is_none());
        for id in roles {
            let bounds = rect(id);
            assert!(bounds.top() >= rect(more).bottom());
            assert!(bounds.bottom() <= transcript().top() + 1.0);
            assert!(bounds.right() < size.x);
        }
        let _ = draw(&mut app, vec![]);
        let more = rect(egui::Id::new("test-session-more"));
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        assert!(rect(egui::Id::new("test-intent-history-button")).is_positive());
        for run in [first_review, latest_review, latest_turn] {
            assert!(ctx
                .data(|data| data
                    .get_temp::<egui::Rect>(egui::Id::new(("test-session-attempt", run))))
                .is_none());
        }
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, click_events(rect(reviewer).center()));
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs[0].root, latest_review);
        assert_eq!(app.tabs[0].selected_execution, None);
        let _ = draw(&mut app, vec![]);
        let attempts = rect(egui::Id::new("test-session-attempt-menu"));
        let _ = draw(&mut app, click_events(attempts.center()));
        let _ = draw(&mut app, vec![]);
        assert!(rect(egui::Id::new(("test-session-attempt", latest_turn))).is_positive());
        assert!(ctx
            .data(|data| data
                .get_temp::<egui::Rect>(egui::Id::new(("test-session-attempt", latest_review))))
            .is_none());
        let first = rect(egui::Id::new(("test-session-attempt", first_review)));
        let _ = draw(&mut app, click_events(first.center()));
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs[0].root, first_review);
        assert_eq!(app.tabs[0].selected_execution, None);

        for (role, run) in [(0, discussion_id), (3, merger_id), (1, root)] {
            let _ = draw(&mut app, vec![]);
            let _ = draw(&mut app, click_events(rect(roles[role]).center()));
            assert_eq!(app.tabs.len(), 1);
            assert_eq!(app.active_tab, 1);
            assert_eq!(app.tabs[0].root, run);
            assert_eq!(app.tabs[0].selected_execution, Some(run));
        }
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn intent_tab_title_does_not_expose_other_legacy_intents() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let first = &mut snapshot.tickets[0];
        first.key = "YOLO-25".into();
        first.status = TicketState::Done;
        let first_id = first.id;
        let mut next = first.clone();
        next.id = TicketId::new();
        next.key = "YOLO-26".into();
        next.title = "Ein sehr langer Intent-Titel für die linke Liste ".repeat(8);
        next.status = TicketState::Ready;
        next.created_unix_ms = first.created_unix_ms + 1;
        next.execution_command = None;
        next.requested_session = Some(root);
        snapshot.tickets.push(next);

        let ctx = app.backend.context().clone();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let draw = |app: &mut App, events| shell_frame(app, size, events);
        app.view_intent(first_id);
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let text = frame_text(&output);
        assert!(
            text.iter().any(|entry| entry.contains("YOLO-25")),
            "{text:?}"
        );
        assert!(!text.iter().any(|entry| entry.contains("YOLO-26")));
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        assert_eq!(app.tabs[0].intent, Some(first_id));
    }
}

#[test]
fn read_only_task_dialog_preserves_private_drafts_and_journal_and_rejects_drops() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let ticket = &mut s.tickets[0];
    ticket.prompt = Some("Gespeicherter Auftrag\nGrüße 界".into());
    ticket.intent_title = Some("Gespeicherter Auftrag".into());
    ticket
        .files
        .push(PromptFile::from_bytes("original.txt".into(), "Dateiinhalt".as_bytes()).unwrap());
    let ticket = ticket.clone();
    let mut local = Dialog::task(app.server.clone(), ticket.project_id, Some(&ticket));
    if let Dialog::Task(task) = &mut local {
        task.draft.prompt = "Mein ungespeicherter Entwurf".into();
        task.draft.edit_token = Some(RequestId::new());
    }
    local.persist_drafts(&mut app);
    app.settings.pending.push(crate::persistence::PendingWrite {
        import_existing: false,
        local_copy_path: None,
        id: 77,
        server: app.server.clone(),
        method: "POST".into(),
        path: "/v1/tasks/submit".into(),
        body: json!({"task":{"id":ticket.id,"project_id":ticket.project_id}}),
        label: "Vorhandene Zustellung".into(),
    });
    app.responses.insert(77, Ok(json!(ticket)));
    app.settings_dirty = false;
    let before = serde_json::to_value(&app.settings).unwrap();
    let ctx = app.backend.context().clone();
    app.view_task(ticket.id);
    let _ = ctx.run(
        egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some("/tmp/opencode/not-imported.txt".into()),
                ..Default::default()
            }],
            ..Default::default()
        },
        |ctx| app.handle_file_drop(ctx),
    );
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
    assert!(text.iter().any(|t| t == "Gespeicherter Auftrag"));
    assert!(text.iter().any(|t| t == "Gespeicherter Auftrag\nGrüße 界"));
    for forbidden in [
        "Einreihen",
        "Entwurf speichern",
        "Entwurf korrigieren",
        "Anhang original.txt entfernen",
    ] {
        assert!(!text.iter().any(|t| t == forbidden), "{forbidden}");
    }
    assert!(ctx
        .data_mut(
            |d| d.get_temp::<egui::Rect>(egui::Id::new(("test-attachment-remove", "original.txt")))
        )
        .is_none());
    if let Dialog::Task(task) = &dialog {
        assert!(task.read_only && task.payloads_complete);
        assert_eq!(task.draft.prompt, ticket.prompt.clone().unwrap());
        assert_eq!(task.draft.files, ticket.files);
        assert!(task.request.is_none() && task.draft.edit_token.is_none());
    } else {
        panic!("Expected read-only task dialog");
    }
    dialog.persist_drafts(&mut app);
    assert_eq!(serde_json::to_value(&app.settings).unwrap(), before);
    assert!(!app.settings_dirty);
}

#[test]
fn read_only_task_shows_prompt_offline_and_loads_deferred_attachments_without_writes() {
    let mut app = fixture();
    app.online = false;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.payloads_deferred = true;
    let ticket = &mut s.tickets[0];
    ticket.files.push(PromptFile {
        name: "vollständig.txt".into(),
        mime: "text/plain".into(),
        data: String::new(),
    });
    let mut full = ticket.clone();
    full.files[0] =
        PromptFile::from_bytes("vollständig.txt".into(), "Grüße vollständig".as_bytes()).unwrap();
    let id = full.id;
    let before = serde_json::to_value(&app.settings).unwrap();
    app.view_task(id);
    let mut dialog = app.dialog.take().unwrap();
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        dialog.show(ctx, &mut app);
    });
    assert!(
        matches!(&dialog,Dialog::Task(task) if task.read_only && !task.payloads_complete && task.draft.prompt==full.prompt.clone().unwrap_or(full.description.clone()))
    );
    assert!(app.task_loading.is_empty());
    app.task_payloads.insert(id, Arc::new(full.clone()));
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        dialog.show(ctx, &mut app);
    });
    assert!(
        matches!(&dialog,Dialog::Task(task) if task.payloads_complete && task.draft.files==full.files)
    );
    dialog.persist_drafts(&mut app);
    assert_eq!(serde_json::to_value(&app.settings).unwrap(), before);
}

#[test]
fn intent_title_shows_a_static_placeholder_until_generated_without_replacing_the_prompt() {
    let app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let mut ticket = snapshot.tickets[0].clone();
    let original = "Grüße 界 und noch mehr Auftragstext".to_owned();
    ticket.prompt = Some(original.clone());
    assert_eq!(
        task_intent_text(&ticket),
        crate::tr!("Intent wird bearbeitet...")
    );
    ticket.intent_title_requested_unix_ms = Some(1_000);
    assert_eq!(
        task_intent_text(&ticket),
        crate::tr!("Intent wird bearbeitet...")
    );
    ticket.intent_title = Some("Grüße erfassen".into());
    assert_eq!(task_intent_text(&ticket), "Grüße erfassen");
    assert_eq!(task_summary(snapshot, &ticket), "Grüße erfassen");
    assert_eq!(ticket.prompt.as_deref(), Some(original.as_str()));
}

#[test]
fn intent_result_stays_out_of_the_overview_and_is_short_in_the_intent_history() {
    let mut app = fixture();
    app.settings.page = Page::Tasks;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let ticket = &mut snapshot.tickets[0];
    ticket.title = "Originalauftrag".into();
    ticket.intent_title = Some("Kurzer Auftrag".into());
    ticket.prompt = Some("Originalauftrag mit Details".into());
    let id = ticket.id;
    assert_eq!(task_text(snapshot, &snapshot.tickets[0]), "Kurzer Auftrag");

    let command = &mut snapshot.commands[0];
    let mut agent = command.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "\n Ergebnis der Arbeit\nEindeutiges Suchwort \n".into();
    command.state = CommandState::Succeeded;
    command.result = Some(CommandOutput::Agent { agent });
    let mut unrelated = snapshot.tickets[0].clone();
    unrelated.id = TicketId::new();
    unrelated.execution_command = None;
    snapshot.streams[0].ticket_ids.push(unrelated.id);
    assert_eq!(task_text(snapshot, &unrelated), "Kurzer Auftrag");

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let mut text = Vec::new();
        for _ in 0..4 {
            let output = ctx.run(frame_input(egui::vec2(1360.0, 900.0), vec![]), |ctx| {
                app.draw_shell(ctx);
                if let Some(mut dialog) = app.dialog.take() {
                    if !dialog.show(ctx, app) {
                        app.dialog = Some(dialog);
                    }
                }
            });
            text = frame_text(&output);
        }
        text
    };
    app.query = "eindeutiges suchwort".into();
    assert!(!draw(&mut app)
        .iter()
        .any(|text| text.contains("Ergebnis der Arbeit") || text == "Kurzer Auftrag"));
    app.query = "mit details".into();
    let text = draw(&mut app);
    assert!(text.iter().any(|text| text == "Kurzer Auftrag"));
    assert!(!text.iter().any(|text| text.contains("Ergebnis der Arbeit")));
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let Some(CommandOutput::Agent { agent }) = &mut snapshot.commands[0].result else {
        unreachable!()
    };
    let result_summary = std::mem::replace(
        &mut agent.summary,
        format!("{PUBLICATION_CONFIRMED_PREFIX}\nGit: interne Details"),
    );
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    let previous_status = std::mem::replace(&mut snapshot.tickets[0].status, TicketState::Done);
    let questions = std::mem::take(&mut snapshot.questions);
    app.task_filter = TaskBucket::Archive.index();
    let text = draw(&mut app);
    assert!(text.iter().any(|text| text == "Kurzer Auftrag"), "{text:?}");
    assert!(!text.iter().any(
        |text| text.contains(PUBLICATION_CONFIRMED_PREFIX) || text.contains("interne Details")
    ));
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let Some(CommandOutput::Agent { agent }) = &mut snapshot.commands[0].result else {
        unreachable!()
    };
    agent.summary = result_summary;
    snapshot.tickets[0].status = previous_status;
    snapshot.questions = questions;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    app.query.clear();
    app.settings.page = Page::Overview;
    let text = draw(&mut app);
    assert!(text.iter().any(|text| text == "Kurzer Auftrag"));
    assert!(!text
        .iter()
        .any(|text| text.contains("Ergebnis der Arbeit") || text.contains("Eindeutiges Suchwort")));
    app.view_task(id);
    let text = draw(&mut app);
    assert!(text
        .iter()
        .any(|text| text.contains("Originalauftrag mit Details")));
    assert!(text.iter().any(|text| text == "Ergebnis der Arbeit…"));
    assert!(!text.iter().any(|text| text == "Ergebnis"
        || text.contains("Eindeutiges Suchwort")
        || text.contains("[yoloforge:")));
}

#[test]
fn intent_preview_ignores_status_only_empty_failed_and_controller_results() {
    let app = fixture();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    let ticket = snapshot.tickets[0].clone();
    let mut agent = snapshot.commands[0].agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Finalizing;
    agent.summary = "Final session archive pending".into();
    snapshot.commands[0].agent_progress = Some(agent.clone());
    assert_eq!(snapshot.task_result_summary(&ticket), None);
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "\n \t".into();
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].result = Some(CommandOutput::Agent {
        agent: agent.clone(),
    });
    assert_eq!(snapshot.task_result_summary(&ticket), None);
    agent.phase = AgentPhase::Failed;
    agent.summary = "OpenCode execution failed".into();
    snapshot.commands[0].state = CommandState::Failed;
    snapshot.commands[0].result = Some(CommandOutput::Agent {
        agent: agent.clone(),
    });
    assert_eq!(snapshot.task_result_summary(&ticket), None);
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "Controller decision".into();
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].result = Some(CommandOutput::Agent { agent });
    snapshot.commands[0].agent_spec.as_mut().unwrap().read_only = true;
    assert_eq!(snapshot.task_result_summary(&ticket), None);
}

#[test]
fn non_cancelled_task_archive_requires_confirmed_success_and_no_unresolved_question() {
    let app = fixture();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    let mut ticket = snapshot.tickets[0].clone();
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Current);
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert_eq!(
        task_bucket(&snapshot, &ticket),
        TaskBucket::Current,
        "Success progress without confirmed completion is not archived"
    );
    snapshot.commands[0].state = CommandState::Succeeded;
    for state in [
        QuestionState::Pending,
        QuestionState::Rejected,
        QuestionState::Unknown,
        QuestionState::AnswerQueued,
    ] {
        for question in &mut snapshot.questions {
            question.state = state;
        }
        assert_eq!(
            task_bucket(&snapshot, &ticket),
            TaskBucket::Current,
            "{state:?}"
        );
    }
    for question in &mut snapshot.questions {
        question.state = QuestionState::Answered;
    }
    // Only the canonical server completion event archives the Intent.
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Current);
    ticket.status = TicketState::Done;
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Archive);
    snapshot.commands[0].state = CommandState::Failed;
    ticket.status = TicketState::RecoveryQueued;
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Current);
    snapshot.commands[0].state = CommandState::Succeeded;
    for phase in [
        AgentPhase::WaitingInput,
        AgentPhase::Running,
        AgentPhase::Unknown,
        AgentPhase::Failed,
        AgentPhase::Interrupted,
    ] {
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = phase;
        assert_eq!(
            task_bucket(&snapshot, &ticket),
            TaskBucket::Current,
            "{phase:?}"
        );
    }
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    ticket.draft = true;
    ticket.status = TicketState::Draft;
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Draft);
    ticket.draft = false;
    ticket.status = TicketState::RecoveryQueued;
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Current);
    ticket.status = TicketState::Review;
    snapshot.commands[0].kind = CommandKind::PrepareWorkspace;
    assert_eq!(
        task_bucket(&snapshot, &ticket),
        TaskBucket::Current,
        "A successful preparation does not fulfill the task"
    );
}
