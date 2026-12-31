#[test]
fn memorizer_lists_old_and_new_extractions_without_counting_them_as_orchestration() {
    let mut app = fixture();
    app.online = true;
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    for (role, state, phase) in [
        ("memorizer", CommandState::Accepted, AgentPhase::Running),
        (
            "orchestrator-memory",
            CommandState::Succeeded,
            AgentPhase::Succeeded,
        ),
    ] {
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.state = state;
        let agent = command.agent_spec.as_mut().unwrap();
        agent.role = role.into();
        agent.read_only = true;
        let session_id = command.session_id();
        let progress = command.agent_progress.as_mut().unwrap();
        progress.phase = phase;
        progress.session_id = session_id;
        s.commands.push(command);
    }
    let commands = sessions_for_page(s, project, Page::Memorizer);
    assert_eq!(commands.len(), 2);
    assert_eq!(
        commands
            .iter()
            .filter(|c| controller_archived(s, c))
            .count(),
        1
    );
    assert!(sessions_for_page(s, project, Page::Orchestrator).is_empty());
    assert!(sessions_for_page(s, project, Page::Supervisor).is_empty());
    assert_eq!(
        crate::views::project_navigation_badges(s, project, Page::Memorizer).0,
        [(1, crate::app::BLUE)]
    );
}

#[test]
fn reviewer_runs_remain_on_the_intent_and_out_of_directs() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let ticket = s.tickets[0].clone();
    for state in [
        CommandState::Pending,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.state = state;
        let spec = command.agent_spec.as_mut().unwrap();
        spec.read_only = true;
        spec.role = "reviewer".into();
        spec.review_of = Some(ticket.id);
        s.commands.push(command);
    }
    let reviews = sessions_for_page(s, project, Page::Reviewer);
    assert_eq!(reviews.len(), 3);
    assert_eq!(
        reviews.iter().filter(|c| controller_archived(s, c)).count(),
        2
    );
    assert!(reviews
        .iter()
        .all(|c| session_title(s, c) == task_summary(s, &ticket)));
    assert!(sessions_for_page(s, project, Page::Orchestrator).is_empty());
    assert!(sessions_for_page(s, project, Page::Sessions).is_empty());
    for review in &reviews {
        assert_eq!(intent_run_role(review), "Reviewer");
        assert_eq!(
            session_archived_for_page(s, review, Page::Reviewer, 0, &Default::default()),
            controller_archived(s, review),
        );
    }
    for (role, label, read_only) in [
        ("orchestrator-question", "Orchestrator", true),
        ("supervisor", "Supervisor", true),
        ("orchestrator-memory", "Memorizer", true),
        (MERGER_ROLE, "Integrator", false),
    ] {
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = role.into();
        spec.read_only = read_only;
        s.commands.push(command.clone());
        let listed = sessions_for_page(s, project, Page::Sessions);
        assert!(listed.is_empty());
        assert_eq!(intent_run_role(&command), label);
    }
    let activity = sessions_for_page(s, project, Page::ProjectActivity);
    assert_eq!(activity.len(), 3);
    assert!(activity.iter().all(|c| matches!(
        intent_run_role(c),
        "Orchestrator" | "Supervisor" | "Memorizer"
    )));
    assert!(sessions_for_page(s, ProjectId::new(), Page::Sessions).is_empty());
}

#[test]
fn controller_title_fallback_uses_role_not_the_shared_workspace_name() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.streams[0].goal = "Orchestrator".into();
    let mut command = s.commands[0].clone();
    command.agent_spec.as_mut().unwrap().read_only = true;
    for (role, expected) in [
        ("supervisor", "Supervisor-Auswertung"),
        ("orchestrator", "Orchestrator-Auswertung"),
        ("orchestrator-question", "Orchestrator-Rückfragenauswertung"),
        ("orchestrator-memory", "Memorizer-Wissensauswertung"),
        ("memorizer", "Memorizer-Wissensauswertung"),
    ] {
        command.agent_spec.as_mut().unwrap().role = role.into();
        for title in [
            None,
            Some("  ".to_string()),
            Some(format!("Factory {}", command.session_root())),
        ] {
            s.session_titles.clear();
            if let Some(title) = title {
                s.session_titles.insert(command.session_id(), title);
            }
            assert_eq!(session_title(s, &command), expected);
        }
        s.session_titles
            .insert(command.session_id(), "Eigener OpenCode-Titel".into());
        assert_eq!(session_title(s, &command), "Eigener OpenCode-Titel");
    }
    s.session_titles.clear();
    command.agent_spec.as_mut().unwrap().read_only = false;
    assert_eq!(session_title(s, &command), "Orchestrator");
    assert!(sessions_for_page(s, project, Page::Sessions).is_empty());
}

#[test]
fn assignment_hides_closed_sessions_and_uses_opencode_titles() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = sessions(snapshot, project, false)[0].clone();
    snapshot.session_titles.insert(
        command.session_id(),
        "Dateiimport und Vorschau verbessern".into(),
    );
    assert_eq!(
        session_title(snapshot, &command),
        "Dateiimport und Vorschau verbessern"
    );
    assert_eq!(assignable_sessions(snapshot, project).len(), 1);
    snapshot.session_closures.push(SessionClosure {
        request_id: RequestId::new(),
        root_command_id: command.session_root(),
        last_command_id: command.id,
        session_id: command.session_id(),
        reason: "geschlossen".into(),
        closed_unix_ms: 1,
    });
    assert!(assignable_sessions(snapshot, project).is_empty());
    // Closed sessions remain readable in the session archive.
    assert_eq!(sessions(snapshot, project, false).len(), 1);
    app.open_session(project, command.session_root());
    assert_eq!(app.tabs[0].title, "Dateiimport und Vorschau verbessern");
}

#[test]
fn selected_execution_details_survive_compact_session_refreshes() {
    let mut app = fixture();
    let full = app.snapshot.as_ref().unwrap().commands[0].clone();
    app.open_session(app.settings.project.unwrap(), full.session_root());
    let compact = Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0]
        .agent_spec
        .as_mut()
        .unwrap();
    compact.prompt.clear();
    compact.user_prompt = None;
    app.backend
        .emit_for_test(crate::backend::Event::SessionExecution(
            full.session_root(),
            full.id,
            Ok(full.clone()),
        ));
    app.receive();
    assert_eq!(app.tabs[0].execution_details[&full.id], full);
    let snapshot = app.snapshot.as_ref().unwrap();
    app.backend
        .emit_for_test(crate::backend::Event::SessionContext(
            full.session_root(),
            None,
            Ok(factory_protocol::desktop_reads::SessionContext {
                workspaces: Default::default(),
                streams: snapshot.streams.clone(),
                commands: snapshot.commands.clone(),
                questions: Vec::new(),
                next_before: None,
            }),
        ));
    app.receive();
    assert_eq!(
        app.tabs[0].execution_details[&full.id]
            .agent_spec
            .as_ref()
            .unwrap()
            .prompt,
        "Test"
    );
    assert!(app.snapshot.as_ref().unwrap().commands[0]
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .is_empty());
}

#[test]
fn inactive_intent_tab_keeps_its_caption_when_paged_context_disappears() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].key = "YOLO-206".into();
    s.tickets[0].intent_title = Some("Factory-Projektverwaltung vereinheitlichen".into());
    let intent = s.tickets[0].id;
    app.view_intent(intent);
    let expected = app.tabs[0]
        .display_title(app.snapshot.as_deref())
        .into_owned();
    app.active_tab = 0;
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .tickets
        .clear();
    assert_eq!(app.tabs[0].display_title(app.snapshot.as_deref()), expected);
    assert_eq!(app.tabs[0].display_title(None), expected);
    app.active_tab = 1;
    assert_eq!(app.window_title(), format!("Projekt 界 — {expected}"));
    // An unrelated intent on the same session must not relabel an explicitly bound tab.
    let mut other = fixture().snapshot.as_ref().unwrap().tickets[0].clone();
    other.id = TicketId::new();
    other.intent_title = Some("Unrelated".into());
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .tickets
        .push(other);
    assert_eq!(app.tabs[0].display_title(app.snapshot.as_deref()), expected);
}

#[test]
fn opencode_tab_and_window_start_with_the_assigned_intent() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = snapshot.commands[0].clone();
    let intent = snapshot.tickets[0].id;
    let title = "Bildvergrößerung und Anhangsvorschau verbessern";
    let expected = format!("YOLO-123: {title}");
    snapshot.tickets[0].key = "YOLO-123".into();
    snapshot.tickets[0].prompt = Some("Bitte die Vorschau bei großen Bildern verbessern.".into());
    snapshot.tickets[0].intent_title = Some(title.into());
    snapshot.tickets[0].execution_command = None;
    snapshot.streams[0].ticket_ids.clear();
    snapshot
        .session_titles
        .insert(command.session_id(), "OpenCode-Vorschau".into());

    app.open_session(project, command.session_root());
    assert_eq!(
        app.tabs[0].display_title(app.snapshot.as_deref()),
        "OpenCode-Vorschau"
    );
    assert_eq!(app.window_title(), "Projekt 界 — YoloForge");

    // A snapshot update applies the assignment without reopening the tab.
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].execution_command = Some(command.id);
    assert_eq!(
        app.tabs[0].display_title(app.snapshot.as_deref()),
        expected.as_str()
    );
    assert_eq!(app.window_title(), format!("Projekt 界 — {expected}"));

    app.active_tab = 0;
    assert_eq!(app.window_title(), "Projekt 界 — YoloForge");
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let output = shell_frame(&mut app, size, vec![]);
        let title = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text.starts_with("YOLO-123: Bild") => {
                    Some(text)
                }
                _ => None,
            })
            .expect("The background tab must keep the Intent title");
        let visible: String = title.galley.rows[0]
            .glyphs
            .iter()
            .map(|glyph| glyph.chr)
            .collect();
        assert!(
            expected.starts_with(&visible)
                && visible.len() < expected.len()
                && !visible.ends_with('…'),
            "{visible}"
        );
    }

    app.tabs.clear();
    app.view_intent(intent);
    assert!(app.dialog.is_none());
    assert_eq!(app.tabs[app.active_tab - 1].root, command.session_root());
    assert_eq!(app.window_title(), format!("Projekt 界 — {expected}"));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].intent_title =
        Some("Bildvorschau aktualisieren".into());
    assert_eq!(
        app.window_title(),
        "Projekt 界 — YOLO-123: Bildvorschau aktualisieren"
    );
}

#[test]
fn advanced_intent_composer_does_not_offer_existing_sessions() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let command = sessions(app.snapshot.as_ref().unwrap(), project, false)[0].clone();
    let title =
        "Dateiimport verbessern und lange OpenCode-Sessiontitel ohne Abschneiden darstellen";
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .session_titles
        .insert(command.session_id(), title.into());
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    if let Dialog::Task(task) = &mut dialog {
        task.advanced = true;
    }
    let id = if let Dialog::Task(task) = &dialog {
        task.id
    } else {
        unreachable!()
    };
    let mut draw = || {
        ctx.run(frame_input(egui::vec2(938.0, 700.0), vec![]), |ctx| {
            dialog.show(ctx, &mut app);
        })
    };
    for _ in 0..4 {
        let _ = draw();
    }
    let text = frame_text(&draw());
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-target", id))))
        .is_none());
    assert!(text.iter().any(|label| label == "Projektwissen hinzufügen"));
    assert!(!text
        .iter()
        .any(|label| label == title || label == "Auto Runner"));
    if let Dialog::Task(task) = &dialog {
        assert_eq!(task.draft.requested_session, None);
    }
    assert!(app.settings.pending.is_empty());
}
