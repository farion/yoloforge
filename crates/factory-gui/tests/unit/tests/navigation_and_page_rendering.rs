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
            let output = shell_frame(&mut app, size, vec![]);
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
            let output = ctx.run(frame_input(size, vec![]), |ctx| {
                dialog.show(ctx, &mut app);
            });
            assert!(!output.shapes.is_empty());
        }
    }
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn pages_keep_the_breadcrumb_without_repeating_the_page_heading() {
    let mut app = fixture();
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
            output = Some(shell_frame(&mut app, egui::vec2(1360.0, 900.0), vec![]));
        }
        let output = output.unwrap();
        let text = frame_text(&output);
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
        app.fixture_snapshot_mut()
            .server_capabilities
            .push(FACTORY_MERGER_CAPABILITY.into());
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| shell_frame(app, size, events);
        let rect = |name| {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name)))
                .unwrap()
        };

        draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let header = rect("test-page-header");
        let title = format!("Projekt 界  ›  {}", Page::Overview.title());
        let breadcrumb = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == title => {
                    Some(t.galley.rect.translate(t.pos.to_vec2()))
                }
                _ => None,
            })
            .expect("overview breadcrumb");
        assert!(header.contains_rect(breadcrumb));
        let text = frame_text(&output);
        assert!(!text
            .iter()
            .any(|text| text == crate::tr!("Integrator öffnen")));
        assert_eq!(app.active_tab, 0);
    }
}

#[test]
fn draft_cards_open_the_prefilled_editor_without_optional_editable_task_metadata() {
    for target in [
        "test-task-row-title",
        "status-pill",
        "status-description",
        "test-task-card",
    ] {
        assert_draft_card_opens_editor(target);
    }
}

fn assert_draft_card_opens_editor(target: &str) {
    let mut app = fixture();
    app.online = true;
    let snapshot = app.fixture_snapshot_mut();
    snapshot.commands.clear();
    snapshot.streams.clear();
    snapshot.questions.clear();
    snapshot.editable_tasks.clear();
    snapshot.server_capabilities.extend([
        DELETE_TASK_CAPABILITY.into(),
        DELETE_INACTIVE_TASK_CAPABILITY.into(),
    ]);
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
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        })
    };
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let output = draw(&mut app, vec![]);
    assert!(
        !frame_text(&output).contains(&"This is the draft prompt".into()),
        "Intent lists show the title and status, not a prompt preview"
    );
    let rect: egui::Rect = if matches!(target, "status-pill" | "status-description") {
        let label = if target == "status-pill" {
            crate::overview::intent_status_label(app.snapshot.as_ref().unwrap(), &ticket)
                .into_owned()
        } else {
            crate::model::intent_status_description(app.snapshot.as_ref().unwrap(), &ticket)
        };
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing visible {target}: {label}"))
    } else {
        ctx.data(|d| d.get_temp(egui::Id::new((target, id))))
            .unwrap()
    };
    let pos = if target == "test-task-card" {
        rect.left_center() + egui::vec2(6.0, 0.0)
    } else {
        rect.center()
    };
    let _ = draw(&mut app, click_events(pos));
    assert!(app.detail.is_none());
    let Some(Dialog::TaskEditing {
        id: edited,
        request,
        enqueue: false,
    }) = app.dialog
    else {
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
    let edit_token =
        serde_json::from_value(app.settings.pending[0].body["request_id"].clone()).unwrap();
    app.backend.emit_for_test(crate::backend::Event::Request(
        request,
        Ok(json!(TaskEdit {
            ticket: ticket.clone(),
            edit_token,
            local_mcps: vec![],
            include_project_knowledge: true,
            grill_me: true,
        })),
    ));
    app.receive();
    let Some(Dialog::Task(task)) = &app.dialog else {
        panic!("Expected the shared intent composer");
    };
    assert!(!task.read_only);
    assert_eq!(task.draft.ticket, Some(id));
    assert_eq!(task.draft.prompt, "This is the draft prompt");
    assert_eq!(task.draft.files, [file.clone()]);
    assert!(task.draft.include_project_knowledge);
    assert_eq!(task.draft.grill_me, Some(true));
    assert!(
        app.settings.pending.is_empty(),
        "Opening a draft does not submit it"
    );
    if target != "test-task-card" {
        return;
    }
    let editor = task.id;
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let delete: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-draft-delete", editor))))
        .unwrap();
    let _ = draw(&mut app, click_events(delete.center()));
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    assert!(
        app.settings.pending.is_empty(),
        "Opening confirmation must not delete"
    );
    let _ = draw(
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    assert!(
        matches!(&app.dialog, Some(Dialog::Task(task)) if task.id == editor && task.draft.files == [file])
    );
    assert!(
        app.settings.pending.is_empty(),
        "Cancelling confirmation must not delete"
    );
    let _ = draw(&mut app, click_events(delete.center()));
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let confirm: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new("test-task-delete-confirm")))
        .unwrap();
    let _ = draw(&mut app, click_events(confirm.center()));
    let [pending] = app.settings.pending.as_slice() else {
        panic!("expected one delete request");
    };
    assert_eq!(pending.method, "DELETE");
    assert_eq!(pending.path, format!("/v1/tasks/{id}/inactive"));
    assert_eq!(pending.body["expected_revision"], json!(ticket.revision));
    ticket.status = TicketState::Cancelled;
    ticket.draft = false;
    app.backend.emit_for_test(crate::backend::Event::Request(
        pending.id,
        Ok(json!(ticket)),
    ));
    app.receive();
    let _ = draw(&mut app, vec![]);
    assert!(app.dialog.is_none());
    assert!(app.settings.task_drafts.is_empty());
}

#[test]
fn diagnostics_keep_action_errors_visible_with_an_unrelated_event_filter() {
    let mut app = fixture();
    app.set_page(Page::Diagnostics);
    app.query = "unrelated event query".into();
    app.action_errors
        .push((1, "Runner confirmation timed out".into()));
    let mut text = vec![];
    for _ in 0..4 {
        let output = shell_frame(&mut app, egui::vec2(1000.0, 760.0), vec![]);
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
    }
    assert!(text
        .iter()
        .any(|line| line.contains("Runner confirmation timed out")));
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
        for (filter, expected) in [
            (None, [true; 4]),
            (Some(LogSource::Gui), [true, false, false, false]),
            (Some(LogSource::Factory), [false, true, false, false]),
            (Some(LogSource::Runner(runner)), [false, false, true, false]),
        ] {
            app.log_source = filter;
            let mut text = vec![];
            for _ in 0..3 {
                let frame = shell_frame(&mut app, size, vec![]);
                let area = ctx
                    .data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-log-area")))
                    .unwrap();
                assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(rect) if rect.fill == egui::Color32::BLACK
                        && (rect.rect.min - area.min).length() <= 1.0
                        && (rect.rect.right() - area.right()).abs() <= 1.0)));
                text = frame_text(&frame);
            }
            for (needle, expected) in [
                "GUI error fixture",
                "scheduled-fixture",
                "runner-fixture",
                "other-fixture",
            ]
            .into_iter()
            .zip(expected)
            {
                assert_eq!(
                    text.iter().any(|line| line.contains(needle)),
                    expected,
                    "{needle}: {text:?}"
                );
            }
            assert!(!text.iter().any(|line| line.contains("raw-private-fixture")));
        }
    }
}

#[test]
fn saved_runner_page_opens_infrastructure_instead() {
    assert_eq!(
        serde_json::from_value::<Page>(json!("Runners")).unwrap(),
        Page::Infrastructure
    );
}

#[test]
fn empty_project_lists_center_the_matching_icon_and_short_message_below_the_toolbar() {
    let mut app = fixture();
    let snapshot = app.fixture_snapshot_mut();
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
            let draw = || frame_input(size, vec![]);
            let _ = ctx.run(draw(), |ctx| app.draw_shell(ctx));
            let output = ctx.run(draw(), |ctx| app.draw_shell(ctx));
            let text = frame_text(&output);
            assert!(
                text.iter().any(|value| value == expected),
                "{page:?}: {text:?}"
            );
            assert!(
                text.iter().any(|value| value == page.icon()),
                "{page:?}: {text:?}"
            );
            let (bounds, state): (egui::Rect, egui::Rect) = ctx
                .data_mut(|d| d.get_temp(egui::Id::new("test-list-empty-state")))
                .unwrap();
            assert!(bounds.height() > 200.0);
            assert!(
                (bounds.center() - state.center()).length() < 1.0,
                "{bounds:?} {state:?}"
            );
        }
    }
}

#[test]
fn overview_menu_shows_activity_only_for_the_selected_project() {
    let mut app = fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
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
        let output = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..frame_input(egui::vec2(1360.0, 900.0), vec![])
            },
            |ctx| app.draw_shell(ctx),
        );
        let row = ctx
            .data(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", Page::Overview)))
            })
            .unwrap();
        let spinner = output.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else {
                return None;
            };
            (text.galley.job.text == egui_phosphor::regular::GEAR_SIX && row.contains(text.pos))
                .then_some(text.angle)
        });
        (row, spinner)
    };
    let _ = draw(&mut app);
    let (idle_row, spinner) = draw(&mut app);
    assert!(spinner.is_none(), "Waiting for input is not active work");

    let snapshot = app.fixture_without_questions();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    snapshot.tickets[0].status = TicketState::InProgress;
    let busy_project = snapshot.tickets[0].project_id;
    assert!(
        draw(&mut app).1.is_none(),
        "Work in another project must not show the spinner"
    );
    app.set_project(Some(busy_project));
    let (busy_row, spinner) = draw(&mut app);
    assert!((busy_row.width() - idle_row.width()).abs() <= 2.0);
    let spinner = spinner.expect("Active work in the selected project must show the spinner");
    assert_ne!(
        draw(&mut app).1.unwrap(),
        spinner,
        "The spinner should animate"
    );
    assert_eq!(app.settings.page, Page::Tasks);

    app.online = false;
    assert!(
        draw(&mut app).1.is_none(),
        "Cached work must not animate offline"
    );
}
