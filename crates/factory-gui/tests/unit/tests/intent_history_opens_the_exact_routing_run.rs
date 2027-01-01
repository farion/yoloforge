#[test]
fn intent_history_opens_the_exact_routing_run() {
    let mut app = fixture();
    let snapshot = app.fixture_snapshot_mut();
    snapshot.tickets[0].prompt = Some("Kurzer Test-Intent".into());
    let ticket = snapshot.tickets[0].id;
    let execution = snapshot.commands[0].id;
    let execution_created = 1795510043691;
    snapshot.commands[0].created_unix_ms = execution_created;
    let mut routing = snapshot.commands[0].clone();
    routing.id = CommandId::new();
    let spec = routing.agent_spec.as_mut().unwrap();
    spec.role = "orchestrator".into();
    spec.read_only = true;
    let run = routing.id;
    let root = routing.session_root();
    snapshot.commands.push(routing);
    let mut memory = snapshot.commands[0].clone();
    memory.id = CommandId::new();
    memory.agent_spec.as_mut().unwrap().role = "memorizer".into();
    memory.state = CommandState::Succeeded;
    let mut result = memory.agent_progress.clone().unwrap();
    result.phase = AgentPhase::Succeeded;
    let takeaway = "GUI-Lokalisierung über Übersetzungsschlüssel gemerkt.";
    result.summary = json!({"memory":"Ausführliche Beobachtung", "summary":takeaway}).to_string();
    memory.result = Some(CommandOutput::Agent { agent: result });
    let memory_run = memory.id;
    snapshot.commands.push(memory);
    app.view_task(ticket);
    let mut dialog = app.dialog.take().unwrap();
    let Dialog::Task(task) = &mut dialog else {
        panic!("expected intent dialog");
    };
    task.receive_history(
        None,
        Ok(TaskHistoryPage {
            next_before: None,
            entries: vec![
                TaskHistoryEntry {
                    sequence: 2,
                    created_unix_ms: execution_created + 2000,
                    message: "Memorizer hat Wissen für den Branch gespeichert".into(),
                    level: TaskHistoryLevel::Success,
                    command_id: Some(memory_run),
                    factory_order: None,
                    review_rework: false,
                    log: None,
                    command_state: None,
                },
                TaskHistoryEntry {
                    sequence: 1,
                    created_unix_ms: execution_created + 1000,
                    message: "Orchestrator-Lauf abgeschlossen".into(),
                    level: TaskHistoryLevel::Success,
                    command_id: Some(run),
                    factory_order: None,
                    review_rework: false,
                    log: None,
                    command_state: None,
                },
            ],
        }),
    );
    let ctx = app.backend.context().clone();
    let mut closed = false;
    let mut render = |events| {
        ctx.run(frame_input(egui::vec2(1100.0, 900.0), events), |ctx| {
            closed = dialog.show(ctx, &mut app);
        })
    };
    for _ in 0..2 {
        let _ = render(vec![]);
    }
    let output = render(vec![]);
    let texts: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) => Some(&text.galley.job),
            _ => None,
        })
        .collect();
    assert!(texts
        .iter()
        .any(|job| job.text == takeaway && job.sections[0].format.color == crate::app::GREEN));
    assert!(!texts.iter().any(
        |job| job.text == crate::tr!("Verwaltung …") || job.text == "Ausführliche Beobachtung"
    ));
    for (id, at) in [
        (execution, execution_created),
        (memory_run, execution_created + 2000),
        (run, execution_created + 1000),
    ] {
        let link = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-intent-run-open", id))))
            .unwrap();
        assert!(
            output.shapes.iter().any(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) =>
                    text.galley.job.text == timestamp(at)
                        && text.pos.x < link.left()
                        && (text.pos.y - link.top()).abs() < 4.0
                        && text.galley.job.sections[0].format.color == crate::app::MUTED,
                _ => false,
            }),
            "Missing log timestamp before link for {id}"
        );
    }
    let button_id = egui::Id::new(("test-intent-run-open", run));
    let pos = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(button_id))
        .unwrap()
        .center();
    let _ = render(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    let _ = render(vec![egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert!(closed);
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(run));
}

#[test]
fn intent_history_only_calls_a_confirmed_merge_successful() {
    let app = fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    command.state = CommandState::Succeeded;
    let mut agent = command.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nGit: private technical details");
    command.result = Some(CommandOutput::Agent {
        agent: agent.clone(),
    });
    assert_eq!(
        intent_run_summary(&command, None),
        (
            crate::tr!("Merge erfolgreich durchgeführt.").into(),
            Some(TaskHistoryLevel::Success),
        )
    );
    agent.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\nGit: conflict");
    command.result = Some(CommandOutput::Agent { agent });
    assert_eq!(
        intent_run_summary(&command, None).0,
        crate::tr!("Übernahme blockiert")
    );
    command.agent_spec.as_mut().unwrap().role.clear();
    assert_eq!(
        intent_run_summary(&command, None),
        (
            crate::tr!("Arbeitsstand erhalten · Git-Schritt nicht abgeschlossen").into(),
            Some(TaskHistoryLevel::Warning),
        )
    );
}

#[test]
fn task_history_is_colored_and_rendered_below_the_prompt() {
    let mut app = fixture();
    let snapshot = app.fixture_snapshot_mut();
    let runner = snapshot
        .runners
        .iter_mut()
        .find(|runner| runner.id == snapshot.commands[0].runner_id)
        .unwrap();
    runner.name = format!("{} {}", "Test Runner", "mit langem Namen ".repeat(20));
    let profile = &mut snapshot.commands[0].agent_spec.as_mut().unwrap().profile;
    profile.model_id = "test-model".into();
    profile.provider_id = "test-provider".into();
    let ticket = &mut snapshot.tickets[0];
    ticket.prompt = Some("Kurze Aufgabe".into());
    let ticket = ticket.id;
    app.view_task(ticket);
    let Some(Dialog::Task(task)) = &mut app.dialog else {
        unreachable!()
    };
    let dialog_id = task.id;
    let message = "Orchestrator wartet: Im Ausführungsprofil fehlt ein Modell";
    app.backend
        .emit_for_test(crate::backend::Event::TaskHistory(
            dialog_id,
            None,
            Ok(TaskHistoryPage {
                next_before: None,
                entries: vec![
                    TaskHistoryEntry {
                        sequence: 1,
                        created_unix_ms: 1795510043691,
                        message: message.into(),
                        level: task_routing_level(message),
                        command_id: None,
                        factory_order: None,
                        review_rework: false,
                        log: None,
                        command_state: None,
                    },
                    TaskHistoryEntry {
                        sequence: 2,
                        created_unix_ms: 1795510043692,
                        message: DISCUSSION_OPEN_NOTE.into(),
                        level: TaskHistoryLevel::Info,
                        command_id: None,
                        factory_order: None,
                        review_rework: false,
                        log: None,
                        command_state: None,
                    },
                ],
            }),
        ));
    app.receive();
    let mut dialog = app.dialog.take().unwrap();
    let ctx = app.backend.context().clone();
    let mut output = None;
    for _ in 0..4 {
        output = Some(
            ctx.run(frame_input(egui::vec2(1360.0, 900.0), vec![]), |ctx| {
                dialog.show(ctx, &mut app);
            }),
        );
    }
    let output = output.unwrap();
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::epaint::Shape::Text(text) if text.galley.job.text == DISCUSSION_OPEN_NOTE)));
    let message = crate::i18n::label(message);
    let text = |wanted: &str| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == wanted => Some(text),
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing text: {wanted}"))
    };
    let prompt = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-prompt")))
        .unwrap();
    let model = text(&crate::tr!("Modell: {}", "test-model / test-provider"));
    let runner = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text)
                if text.galley.job.text.starts_with("Zuordnung: Test Runner") =>
            {
                Some(text)
            }
            _ => None,
        })
        .expect("runner assignment below prompt");
    assert!(runner.galley.elided);
    assert!(prompt.bottom() <= model.pos.y && model.pos.y < runner.pos.y);
    assert!(runner.pos.y < text("Verlauf").pos.y);
    assert!(text("Verlauf").pos.y < text(message).pos.y);
    assert_eq!(
        text(message).galley.job.sections[0].format.color,
        crate::app::RED
    );
    assert!((text(&timestamp(1795510043691)).pos.y - text(message).pos.y).abs() < 2.0);
}

#[test]
fn draft_editor_hides_history_and_reports_revision_conflicts_without_a_comparison() {
    for size in [egui::vec2(938.0, 470.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        app.online = true;
        app.settings.task_as_draft = true;
        let mut reserved = app.snapshot.as_ref().unwrap().tickets[0].clone();
        reserved.draft = true;
        reserved.revision.0 += 1;
        app.fixture_snapshot_mut().tickets[0] = reserved.clone();
        let mut dialog = Dialog::task(app.server.clone(), reserved.project_id, Some(&reserved));
        let Dialog::Task(task) = &mut dialog else {
            unreachable!()
        };
        task.draft.edit_token = Some(RequestId::new());
        task.draft.prompt = "Mein ungespeicherter Entwurf".into();
        let id = task.id;
        let ctx = app.backend.context().clone();
        let draw = |dialog: &mut Dialog, app: &mut App, events| {
            let output = ctx.run(frame_input(size, events), |ctx| {
                dialog.show(ctx, app);
            });
            frame_text(&output)
        };
        let loading = crate::tr!("Verlauf wird geladen …");
        let history = crate::tr!("Verlauf");
        let compare = "Serverstand vergleichen";
        for _ in 0..4 {
            let text = draw(&mut dialog, &mut app, vec![]);
            assert!(!text
                .iter()
                .any(|t| t == history || t == loading || t == compare));
        }
        let (viewport, content) = ctx
            .data(|d| {
                d.get_temp::<(egui::Rect, egui::Vec2)>(
                    egui::Id::new(("factory-task", id)).with("test-body-scroll"),
                )
            })
            .unwrap();
        assert!(
            content.y <= viewport.height() + 1.0,
            "Short draft must fit at {size:?}"
        );

        let Dialog::Task(task) = &mut dialog else {
            unreachable!()
        };
        task.receive_history(
            None,
            Ok(TaskHistoryPage {
                next_before: None,
                entries: vec![TaskHistoryEntry {
                    sequence: 1,
                    created_unix_ms: 1795510043691,
                    message: "Vorhandener Verlaufseintrag".into(),
                    level: TaskHistoryLevel::Info,
                    command_id: None,
                    factory_order: None,
                    review_rework: false,
                    log: None,
                    command_state: None,
                }],
            }),
        );
        let snapshot = app.fixture_snapshot_mut();
        snapshot.event_cursor += 1;
        snapshot.tickets[0].revision.0 = reserved.revision.0 + 1;
        let text = draw(&mut dialog, &mut app, vec![]);
        assert!(!text.iter().any(|t| t == "Vorhandener Verlaufseintrag"));
        assert!(!text
            .iter()
            .any(|t| t == history || t == loading || t == compare));
        assert!(
            app.notices.is_empty(),
            "A revision change must be silent until submit"
        );
        let submit = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-action", id, false))))
            .unwrap();
        draw(&mut dialog, &mut app, click_events(submit.center()));
        let text = draw(&mut dialog, &mut app, vec![]);
        assert!(!text
            .iter()
            .any(|t| t == compare || t == "Compare server state"));
        assert_eq!(app.notices.last().unwrap().0, crate::tr!(
            "Der Serverentwurf enthält andere Änderungen. Deine lokalen Änderungen bleiben erhalten; der Serverstand wird nicht überschrieben."
        ));
        assert!(
            app.settings.pending.is_empty(),
            "Do not overwrite a different revision"
        );
        let Dialog::Task(task) = &dialog else {
            unreachable!()
        };
        assert_eq!(task.draft.prompt, "Mein ungespeicherter Entwurf");
        assert_eq!(task.draft.revision, reserved.revision);
    }
}

#[test]
fn intent_history_colors_queued_mergers_and_runner_warnings_yellow() {
    use crate::app::AMBER;

    let mut app = fixture();
    let s = app.fixture_snapshot_mut();
    let ticket = s.tickets[0].id;
    s.tickets[0].prompt = Some("Kurzer Test-Intent".into());
    let command = &mut s.commands[0];
    command.state = CommandState::Pending;
    command.agent_progress = None;
    command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    let command_id = command.id;
    let runner = command.runner_id;
    s.tickets[0].execution_command = Some(command_id);

    app.view_task(ticket);
    let mut dialog = app.dialog.take().unwrap();
    let Dialog::Task(task) = &mut dialog else {
        unreachable!()
    };
    task.receive_history(
        None,
        Ok(TaskHistoryPage {
            next_before: None,
            entries: vec![TaskHistoryEntry {
                sequence: 1,
                created_unix_ms: 1795510043691,
                message: "Merger eingereiht".into(),
                level: TaskHistoryLevel::Info,
                command_id: Some(command_id),
                factory_order: None,
                review_rework: false,
                log: None,
                command_state: None,
            }],
        }),
    );

    let ctx = app.backend.context().clone();
    let mut check_color = |app: &mut App, label: &str, expected| {
        let mut render = || {
            ctx.run(frame_input(egui::vec2(1360.0, 900.0), vec![]), |ctx| {
                dialog.show(ctx, app);
            })
        };
        render();
        let output = render();
        let color = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                Some(text.galley.job.sections[0].format.color)
            }
            _ => None,
        });
        let text = frame_text(&output);
        assert_eq!(color, Some(expected), "{label}: {text:?}");
    };

    check_color(
        &mut app,
        crate::tr!("Runner unterstützt Merger nicht"),
        AMBER,
    );
    app.fixture_snapshot_mut()
        .runners
        .iter_mut()
        .find(|r| r.id == runner)
        .unwrap()
        .capabilities
        .push(MERGER_CAPABILITY.into());
    check_color(&mut app, crate::tr!("Merger eingereiht"), AMBER);

    // The history event still uses the queue color after its command is gone.
    app.fixture_snapshot_mut().commands.clear();
    check_color(&mut app, crate::tr!("Merger eingereiht"), AMBER);
}
