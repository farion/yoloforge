#[test]
fn intent_details_show_clickable_images_above_the_prompt_and_icons_in_settings() {
    let mut app = fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let ticket = &mut snapshot.tickets[0];
    let (id, revision) = (ticket.id, ticket.revision);
    ticket.status = TicketState::Backlog;
    ticket.execution_command = None;
    ticket.prompt = Some("Prompt mit Bild und Datei".into());
    ticket.images.push(PromptImage {
        name: "screenshot.png".into(),
        mime: "image/png".into(),
        data: "AA==".into(),
    });
    ticket
        .files
        .push(factory_core::PromptFile::from_bytes("notes.txt".into(), b"notes").unwrap());
    app.task_payloads.insert(id, Arc::new(ticket.clone()));
    app.view_intent(id);
    app.tabs[0].phase_log = Some("intent");
    app.tabs[0].intent_settings.value = Some(Some(factory_protocol::IntentSettings {
        dependencies: vec![],
        revision,
        include_project_knowledge: true,
        grill_me: false,
        local_mcps: vec![],
        models: None,
    }));

    let ctx = app.backend.context().clone();
    let key = format!("intent/{id}/{}/0", revision.0);
    let texture = ctx.load_texture(
        "test-intent-thumbnail",
        egui::ColorImage::filled([80, 60], egui::Color32::BLUE),
        Default::default(),
    );
    app.previews.insert(key.clone(), Some(Ok(texture)));
    let draw = |app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1000.0, 700.0), events), |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        })
    };
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let output = draw(&mut app, vec![]);
    let thumb: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-image-surface", &key))))
        .unwrap();
    fn text_rect(shape: &egui::epaint::Shape, prefix: &str) -> Option<egui::Rect> {
        match shape {
            egui::epaint::Shape::Text(text)
                if text.galley.job.text == prefix
                    || (prefix == "Runner:" && text.galley.job.text.starts_with(prefix)) =>
            {
                Some(text.galley.rect.translate(text.pos.to_vec2()))
            }
            egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(|s| text_rect(s, prefix)),
            _ => None,
        }
    }
    let text = |prefix| {
        output
            .shapes
            .iter()
            .find_map(|s| text_rect(&s.shape, prefix))
            .unwrap()
    };
    let line_height = ctx
        .fonts_mut(|f| f.row_height(&egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE)));
    assert!(thumb.top() - text("Prompt").bottom() >= line_height - 1.0);
    assert!(thumb.bottom() < text("Prompt mit Bild und Datei").top());
    assert!(text("Runner:").top() - text("Settings").bottom() >= line_height - 1.0);
    let lines = frame_text(&output);
    for icon in [
        egui_phosphor::regular::CHECK_CIRCLE,
        egui_phosphor::regular::X,
    ] {
        assert!(lines.iter().any(|line| line == icon));
    }
    assert!(lines.iter().any(|line| line.contains("notes.txt")));
    assert!(!lines.iter().any(|line| line.contains("screenshot.png")));
    let _ = draw(&mut app, click_events(thumb.center()));
    assert!(
        app.image_preview.is_some(),
        "The thumbnail opens the shared image dialog"
    );
}

#[test]
fn waiting_intent_tab_reuses_the_assigned_session_without_closing_a_dialog() {
    for focus in ["session", "other", "overview"] {
        assert_waiting_intent_reuses_assigned_session(focus);
    }
}

fn assert_waiting_intent_reuses_assigned_session(focus: &str) {
    let mut app = fixture();
    let snapshot = app.fixture_snapshot_mut();
    let project = snapshot.projects[0].id;
    let run = snapshot.commands[0].clone();
    let root = run.session_root();
    let intent = snapshot.tickets[0].id;
    snapshot.tickets[0].status = TicketState::Backlog;
    snapshot.tickets[0].execution_command = None;
    snapshot.tickets[0].prompt = Some("Originaler Testprompt".into());
    snapshot.streams[0].ticket_ids.clear();
    snapshot.questions.clear();
    let revision = snapshot.tickets[0].revision;
    app.view_intent(intent);
    assert!(app.tabs[app.active_tab - 1].awaiting_session);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1000.0, 700.0), events);
    let rect =
        |role| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", role))));
    // Let egui settle the shell panels before using the tab rect for hit testing.
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    assert_eq!(
        crate::project_agents::log_role(&app, 0),
        Some("orchestrator")
    );
    // Missing phases remain visible as disabled placeholders.
    for role in ["Discussion", "Implementer", "Reviewer", "Integrator"] {
        let button = rect(role).expect("Phase placeholder must remain visible");
        assert_eq!(
            ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-role-enabled", role)))),
            Some(false),
            "{role}"
        );
        let before = (
            app.tabs[0].phase_log,
            app.tabs[0].selected_execution,
            app.tabs[0].root,
        );
        let _ = draw(&mut app, click_events(button.center()));
        assert_eq!(
            (
                app.tabs[0].phase_log,
                app.tabs[0].selected_execution,
                app.tabs[0].root
            ),
            before,
            "Clicking disabled {role} must preserve the current view"
        );
        assert!(app.tabs[0].awaiting_session);
        assert_eq!(app.tabs.len(), 1);
        assert!(app.dialog.is_none());
    }
    assert!(rect("Intent").unwrap().right() <= rect("Orchestrator").unwrap().left());

    app.tabs[0].intent_settings.value = Some(None);
    let _ = draw(&mut app, click_events(rect("Intent").unwrap().center()));
    let text = frame_text(&draw(&mut app, vec![]));
    assert!(
        text.iter().any(|line| line == "Originaler Testprompt"),
        "{text:?}"
    );
    assert!(
        text.iter().any(|line| line.contains("Runner: ")),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|line| line.contains("Aktualisiere die Factory")
                || line.contains("Update the Factory")),
        "{text:?}"
    );
    assert!(
        !text
            .iter()
            .any(|line| line.contains("Factory HTTP") || line.starts_with("MCPs:")),
        "{text:?}"
    );

    app.tabs[0].intent_settings.value = Some(Some(factory_protocol::IntentSettings {
        dependencies: vec![],
        revision,
        include_project_knowledge: true,
        grill_me: false,
        local_mcps: vec!["docs".into()],
        models: None,
    }));
    let text = frame_text(&draw(&mut app, vec![]));
    assert_eq!(app.tabs[0].phase_log, Some("intent"));
    assert!(
        text.iter().any(|line| line == "Originaler Testprompt"),
        "{text:?}"
    );
    assert!(text.iter().any(|line| line == "MCPs: docs"), "{text:?}");

    // The session is opened separately while assignment to the Intent is still pending.
    app.open_session(project, root);
    assert_eq!(app.tabs.len(), 2);
    app.tabs[1].sidebar_visible = true;
    app.tabs[1].cursors.insert(root, 42);
    if focus == "other" {
        let mut other = run.clone();
        other.id = CommandId::new();
        other.agent_spec.as_mut().unwrap().continuation = None;
        let other_root = other.session_root();
        app.fixture_snapshot_mut().commands.push(other);
        app.open_session(project, other_root);
        assert_eq!(app.tabs.len(), 3);
    } else if focus == "overview" {
        app.active_tab = 0;
    }
    let selected_root = app
        .active_tab
        .checked_sub(1)
        .map(|index| app.tabs[index].root);
    app.fixture_snapshot_mut().tickets[0].execution_command = Some(run.id);
    app.poll_tabs();
    assert_eq!(
        app.active_tab
            .checked_sub(1)
            .map(|index| app.tabs[index].root),
        selected_root,
        "Assignment must preserve the selected view when merging duplicate tabs"
    );
    let remaining_tabs = if focus == "other" { 2 } else { 1 };
    assert_eq!(
        app.tabs.len(),
        remaining_tabs,
        "Assignment must merge the placeholder immediately"
    );
    assert_eq!(app.tabs.iter().filter(|tab| tab.root == root).count(), 1);

    app.active_tab = 1;
    app.dialog = Some(Dialog::ConnectionInfo);
    app.poll_tabs();
    assert_eq!(app.tabs.len(), remaining_tabs);
    let tab = &app.tabs[app.active_tab - 1];
    assert_eq!(tab.root, root);
    assert_eq!(tab.intent, Some(intent));
    assert!(!tab.awaiting_session);
    assert_eq!(
        tab.phase_log,
        Some("intent"),
        "Assignment must not replace the chosen view"
    );
    assert!(
        tab.sidebar_visible,
        "Preserve the existing session tab state"
    );
    assert_eq!(
        tab.cursors.get(&root),
        Some(&42),
        "Preserve the destination archive state"
    );
    assert!(matches!(app.dialog, Some(Dialog::ConnectionInfo)));
    app.dialog = None;
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let _ = draw(
        &mut app,
        click_events(rect("Orchestrator").unwrap().center()),
    );
    assert_eq!(
        crate::project_agents::log_role(&app, 0),
        Some("orchestrator")
    );
    let _ = draw(&mut app, click_events(rect("Intent").unwrap().center()));
    assert_eq!(app.tabs[0].phase_log, Some("intent"));
}

#[test]
fn acceptance_checkmark_sits_between_status_and_menu_in_opencode() {
    for width in [820.0, 1440.0] {
        let mut app = fixture();
        let snapshot = app.fixture_snapshot_mut();
        snapshot
            .server_capabilities
            .push(INTENT_ACTION_CAPABILITY.into());
        snapshot.questions.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.tickets[0].status = TicketState::WaitingAcceptance;
        let id = snapshot.tickets[0].id;
        let revision = snapshot.tickets[0].revision;
        app.view_intent(id);

        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| shell_frame(app, egui::vec2(width, 600.0), events);
        let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(id)).unwrap();
        for _ in 0..3 {
            let _ = draw(&mut app, vec![]);
        }
        let pill = rect(egui::Id::new("test-intent-title-pill"));
        let more = rect(egui::Id::new("test-session-more"));
        let accept_id = egui::Id::new(("test-intent-accept", id));
        let accept = rect(accept_id);
        assert!(pill.right() < accept.left() && accept.right() < more.left());
        assert!((more.center().y - accept.center().y).abs() <= 1.0);
        assert_eq!(
            accept.size(),
            egui::Vec2::splat(crate::design::ICON_BUTTON_SIZE)
        );

        let _ = draw(&mut app, click_events(more.center()));
        let menu = draw(&mut app, vec![]);
        let text = frame_text(&menu);
        assert!(text.iter().any(|label| label == crate::tr!("Verlauf")));
        assert!(!text
            .iter()
            .any(|label| label == crate::tr!("Intent abnehmen")));
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![egui::Event::PointerMoved(accept.center())]);
        for _ in 0..2 {
            let _ = draw(&mut app, click_events(accept.center()));
        }
        let [request] = app.settings.pending.as_slice() else {
            panic!("expected one acceptance")
        };
        assert_eq!(request.path, format!("/v1/tasks/{id}/action"));
        let body: RunIntentAction = serde_json::from_value(request.body.clone()).unwrap();
        assert_eq!(body.action, IntentAction::Accept);
        assert_eq!(body.expected_revision, revision);

        app.fixture_snapshot_mut().tickets[0].status = TicketState::Accepted;
        ctx.data_mut(|data| data.remove::<egui::Rect>(accept_id));
        let _ = draw(&mut app, vec![]);
        assert!(ctx
            .data(|data| data.get_temp::<egui::Rect>(accept_id))
            .is_none());
    }
}

#[test]
fn chat_statistics_precedes_more_and_right_aligned_workspace_and_opens_dialog() {
    use factory_protocol::directs::{Direct, DirectState};
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        for state in [DirectState::Open, DirectState::Archived] {
            let mut app = fixture();
            let snapshot = app.fixture_without_questions();
            let direct = Direct {
                state,
                reference: Some("Ein sehr langer Chat-Titel ".repeat(12)),
                ..crate::tests::fixture_chat(snapshot.projects[0].id, None)
            };
            snapshot.directs.push(direct.clone());
            app.open_direct(&direct);
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| {
                ctx.run(frame_input(size, events), |ctx| {
                    app.draw_shell(ctx);
                    app.draw_dialog(ctx);
                    crate::statistics::show(ctx, app);
                })
            };
            for _ in 0..3 {
                let _ = draw(&mut app, vec![]);
            }
            let rect = |name| {
                ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name)))
                    .unwrap()
            };
            let statistics = rect("test-statistics-button");
            let more = rect("test-session-more");
            let trash = rect("test-direct-trash");
            let workspace = ctx
                .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-workspace-button")))
                .unwrap()
                .0;
            let header = rect("test-page-header");
            let back = rect("test-session-back");
            assert!(trash.right() < statistics.left());
            if state == DirectState::Open {
                let archive = ctx
                    .data(|d| {
                        d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-direct-archive"))
                    })
                    .unwrap()
                    .0;
                assert!(trash.right() < archive.left() && archive.right() < statistics.left());
            }
            assert!(statistics.right() <= more.left());
            assert!((statistics.center().y - more.center().y).abs() < 1.0);
            assert!((more.left() - statistics.right() - 10.0).abs() < 1.0);
            assert!((workspace.left() - more.right() - 10.0).abs() < 1.0);
            assert!((workspace.center().y - more.center().y).abs() < 1.0);
            for control in [statistics, more, workspace] {
                assert!(header.contains_rect(control));
                assert_eq!(
                    control.size(),
                    egui::Vec2::splat(crate::design::ICON_BUTTON_SIZE)
                );
            }
            assert!(
                (header.right() - workspace.right() - (back.left() - header.left())).abs() < 1.0,
                "Arbeitsordner und Zurück müssen an den gegenüberliegenden Inhaltskanten liegen"
            );
            assert!(workspace.right() <= size.x && workspace.right() > size.x - 64.0);
            let _ = draw(&mut app, click_events(more.center()));
            let output = draw(&mut app, vec![]);
            let text = frame_text(&output);
            assert!(text.iter().any(|text| text == crate::tr!("Modell ändern")));
            let _ = draw(&mut app, click_events(more.center()));
            let _ = draw(&mut app, click_events(statistics.center()));
            let output = draw(&mut app, vec![]);
            let text = frame_text(&output);
            assert!(text.iter().any(|text| text == crate::tr!("Statistik")));
        }
    }
}

#[test]
fn intent_statistics_is_immediately_left_of_more_and_opens_dialog() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = app.fixture_without_questions();
        snapshot.tickets[0].title = "Ein sehr langer Intent-Titel ".repeat(12);
        let id = snapshot.tickets[0].id;
        app.view_intent(id);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(frame_input(size, events), |ctx| {
                app.draw_shell(ctx);
                crate::statistics::show(ctx, app);
            })
        };
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, vec![]);
        let rect = |name| {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name)))
                .unwrap_or_else(|| panic!("missing {name}, size={size:?}"))
        };
        let statistics = rect("test-statistics-button");
        let more = rect("test-session-more");
        let pill = rect("test-intent-title-pill");
        assert!(pill.right() < statistics.left());
        assert!(statistics.right() <= more.left());
        assert!((statistics.center().y - more.center().y).abs() < 1.0);
        assert!(more.left() - statistics.right() <= crate::design::ICON_BUTTON_SIZE);
        let _ = draw(&mut app, click_events(statistics.center()));
        let output = draw(&mut app, vec![]);
        let text = frame_text(&output);
        assert!(
            text.iter().any(|text| text == crate::tr!("Statistik")),
            "The statistics click opens the dialog at {size:?}"
        );
    }
}
