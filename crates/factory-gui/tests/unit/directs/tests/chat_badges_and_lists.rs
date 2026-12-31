#[test]
fn legacy_directs_indicator_prioritizes_input_in_the_selected_project() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    let command = &mut s.commands[0];
    command.agent_spec.as_mut().unwrap().role = ROLE.into();
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let manual = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: false,
        id: CommandId::new(),
        project_id: project,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: Some(command.stream_id),
        selection: None,
        root_command_id: Some(command.id),
        current_command_id: Some(command.id),
        preparation_failed: false,
    };
    s.directs.extend([
        manual.clone(),
        Direct {
            id: CommandId::new(),
            state: DirectState::Archived,
            current_command_id: None,
            ..manual.clone()
        },
        Direct {
            id: CommandId::new(),
            project_id: ProjectId::new(),
            current_command_id: None,
            ..manual.clone()
        },
        Direct {
            id: CommandId::new(),
            release_agent: true,
            current_command_id: None,
            ..manual.clone()
        },
    ]);
    let indicator = |s: &Snapshot| navigation_indicator(s, project, true, None);
    assert!(matches!(
        indicator(s),
        Some(design::RowIndicator::Activity(BLUE, _))
    ));
    assert!(navigation_badges(s, project, true, None).is_empty());
    s.directs.push(Direct {
        id: CommandId::new(),
        current_command_id: None,
        ..manual
    });
    assert!(
        matches!(indicator(s), Some(design::RowIndicator::Activity(BLUE, _))),
        "An idle chat must not mask another chat's work"
    );
    s.directs.pop();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    assert!(matches!(
        indicator(s),
        Some(design::RowIndicator::Status(_, PURPLE, _))
    ));
    let mut other = s.commands[0].clone();
    other.id = CommandId::new();
    other.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.directs.push(Direct {
        id: CommandId::new(),
        current_command_id: Some(other.id),
        ..s.directs[0].clone()
    });
    s.commands.push(other);
    assert!(matches!(
        indicator(s),
        Some(design::RowIndicator::Activity(PURPLE, _))
    ));
    s.directs.pop();
    s.commands.pop();
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert!(indicator(s).is_none());
    assert_eq!(navigation_badges(s, project, true, None), vec![(1, MUTED)]);
    assert!(navigation_indicator(s, project, false, None).is_none());
    s.directs.clear();
    assert!(navigation_badges(s, project, true, None).is_empty());
}

#[test]
fn indexed_chat_badge_uses_project_total_and_hides_zero_or_missing_totals() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.server_capabilities.push(desktop_reads::CAPABILITY.into());
    let mut counts = NavigationCounts {
        project_id: project,
        directs_attention: Some(DirectsAttention::Idle),
        directs_open: Some(42),
        ..Default::default()
    };
    assert_eq!(
        navigation_badges(s, project, true, Some(&counts)),
        vec![(42, MUTED)]
    );
    assert!(navigation_badges(s, ProjectId::new(), true, Some(&counts)).is_empty());
    for attention in [
        DirectsAttention::Working,
        DirectsAttention::NeedsInput,
        DirectsAttention::WorkingNeedsInput,
    ] {
        counts.directs_attention = Some(attention);
        assert!(navigation_badges(s, project, true, Some(&counts)).is_empty());
    }
    counts.directs_attention = Some(DirectsAttention::Idle);
    for total in [Some(0), None] {
        counts.directs_open = total;
        assert!(navigation_badges(s, project, true, Some(&counts)).is_empty());
    }
}

#[test]
fn directs_list_excludes_intent_work_and_plus_opens_the_confirmed_direct() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    let worker = snapshot.commands[0].session_root();
    snapshot.server_capabilities.push(CAPABILITY.into());
    let manual = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        reference: None,
        release_agent: false,
        id: CommandId::new(),
        project_id: project,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    let archived = Direct {
        id: CommandId::new(),
        state: DirectState::Archived,
        ..manual.clone()
    };
    snapshot.directs.extend([
        manual.clone(),
        archived.clone(),
        Direct {
            id: CommandId::new(),
            project_id: ProjectId::new(),
            ..manual.clone()
        },
    ]);
    app.set_page(Page::Sessions);
    crate::i18n::set_language(crate::i18n::Language::German);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(1200.0, 800.0), events),
            |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            },
        )
    };
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let text = crate::tests::frame_text(&draw(&mut app, vec![]));
    assert!(!text.iter().any(|line| line == "+ Chat"), "{text:?}");
    assert!(
        text.iter().any(|line| line == "Chats durchsuchen..."),
        "{text:?}"
    );
    let rect = |name, id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((name, id))));
    assert!(rect("test-session-row-open", worker).is_none());
    assert!(rect("test-manual-session-card", manual.id).is_some());
    assert!(rect("test-manual-session-card", archived.id).is_none());
    let add = || {
        ctx.data_mut(|d| {
            d.get_temp::<(egui::Rect, bool)>(egui::Id::new((
                "test-list-header-add",
                Page::Sessions,
            )))
        })
        .unwrap()
    };
    assert!(add().1);
    let _ = draw(&mut app, crate::tests::click_events(add().0.center()));
    let request = app
        .settings
        .pending
        .iter()
        .find(|r| r.path == "/v1/directs")
        .unwrap();
    assert_eq!(request.body["project_id"], json!(project));
    let request_id = request.id;
    let _ = draw(&mut app, vec![]);
    assert!(!add().1);
    // Scoped reads can omit the current command. Both lifecycle buttons
    // must still reach their confirmation and the server-side guard.
    let created = Direct {
        id: CommandId::new(),
        current_command_id: Some(CommandId::new()),
        ..manual
    };
    app.backend.emit_for_test(crate::backend::Event::Request(
        request_id,
        Ok(json!(created)),
    ));
    app.receive();
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(created.id));
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let trash_center = || {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-trash")))
            .unwrap()
            .center()
    };
    let archive_button = || {
        ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-direct-archive")))
            .unwrap()
    };
    assert_ne!(trash_center(), archive_button().0.center());
    assert!(!archive_button().1);
    let label = crate::tr!("Chat löschen");
    let reason = crate::tr!("Funktion deaktiviert: Serverversion inkompatibel");
    let text =
        crate::tests::hover_frame_text(&ctx, trash_center(), |events| draw(&mut app, events));
    assert_eq!(
        text.iter().filter(|line| line.as_str() == reason).count(),
        1,
        "{text:?}"
    );
    assert!(!text.iter().any(|line| line == label), "{text:?}");
    let _ = draw(&mut app, crate::tests::click_events(trash_center()));
    assert!(app.dialog.is_none());

    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .extend([DELETE_CAPABILITY.into(), ARCHIVE_CAPABILITY.into()]);
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    assert!(archive_button().1);
    let _ = draw(
        &mut app,
        crate::tests::click_events(archive_button().0.center()),
    );
    let path = format!("/v1/directs/{}/archive", created.id);
    assert!(matches!(app.dialog,Some(Dialog::Form(ref form)) if form.path == path));
    assert!(!app.settings.pending.iter().any(|r| r.path == path));
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let confirm = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-archive-confirm")))
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
    let request = app
        .settings
        .pending
        .iter()
        .find(|r| r.path == path)
        .unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.body["archived"], json!(true));
    let request_id = request.id;
    let created = Direct {
        state: DirectState::Archived,
        ..created
    };
    app.backend.emit_for_test(crate::backend::Event::Request(
        request_id,
        Ok(json!(created)),
    ));
    app.receive();
    assert_eq!(
        app.snapshot
            .as_ref()
            .unwrap()
            .directs
            .iter()
            .find(|d| d.id == created.id)
            .unwrap()
            .state,
        DirectState::Archived
    );
    assert!(app.tabs.iter().all(|tab| tab.direct_id != Some(created.id)));
    assert_eq!(app.active_tab, 0);
    app.open_direct(&created);
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(created.id));
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let text =
        crate::tests::hover_frame_text(&ctx, trash_center(), |events| draw(&mut app, events));
    assert_eq!(
        text.iter().filter(|line| line.as_str() == label).count(),
        1,
        "{text:?}"
    );
    assert!(!text.iter().any(|line| line == reason), "{text:?}");
    let _ = draw(&mut app, crate::tests::click_events(trash_center()));
    assert!(matches!(app.dialog,Some(Dialog::Form(ref form)) if form.method == "DELETE"));
    assert!(!app.settings.pending.iter().any(|r| r.method == "DELETE"));
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let confirm = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-delete-confirm")))
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
    let deletion = app
        .settings
        .pending
        .iter()
        .find(|r| r.method == "DELETE")
        .unwrap();
    assert_eq!(deletion.path, format!("/v1/directs/{}", created.id));
    let first_key = deletion.body["request_id"].clone();
    let deletion = deletion.id;
    let reason = "Warte, bis der laufende OpenCode-Turn beendet ist.";
    app.backend.emit_for_test(crate::backend::Event::Request(
        deletion,
        Err(crate::backend::Failure {
            message: reason.into(),
            uncertain: false,
        }),
    ));
    app.receive();
    assert!(app
        .notices
        .iter()
        .any(|notice| notice.0 == reason && notice.2 == crate::app::ToastKind::Error));
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    assert!(matches!(app.dialog, Some(Dialog::Form(ref form)) if form.request.is_none()));
    let confirm = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-direct-delete-confirm")))
        .unwrap();
    let _ = draw(&mut app, crate::tests::click_events(confirm.center()));
    let retry = app
        .settings
        .pending
        .iter()
        .find(|r| r.method == "DELETE")
        .unwrap();
    assert_ne!(retry.body["request_id"], first_key);
    let deletion = retry.id;
    app.backend
        .emit_for_test(crate::backend::Event::Request(deletion, Ok(json!(created))));
    app.receive();
    assert!(app.tabs.iter().all(|tab| tab.direct_id != Some(created.id)));
    assert!(app
        .snapshot
        .as_ref()
        .unwrap()
        .directs
        .iter()
        .all(|direct| direct.id != created.id));
    app.sessions_closed = true;
    let _ = draw(&mut app, vec![]);
    assert!(rect("test-manual-session-card", archived.id).is_some());
}

#[test]
fn navigation_plus_buttons_use_primary_fill_and_hover_above_the_row() {
    use crate::design::{primary_action_fill, primary_action_hover_fill, HOVER_FILL};

    let mut app = crate::tests::fixture();
    app.online = true;
    app.set_page(Page::Tasks);
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(CAPABILITY.into());
    let ctx = app.backend.context().clone();
    let draw =
        |app: &mut App, events| crate::tests::shell_frame(app, egui::vec2(1200.0, 800.0), events);
    let _ = draw(&mut app, vec![]);
    let idle = draw(&mut app, vec![]);
    // The sidebar scrollbar can still change the row width between frames.
    // Match each output against the geometry recorded while drawing it.
    let geometry = || {
        ctx.data(|d| {
            (
                d.get_temp::<egui::Rect>(egui::Id::new((
                    "test-project-navigation",
                    Page::Sessions,
                )))
                .unwrap(),
                d.get_temp::<egui::Rect>(egui::Id::new((
                    "test-navigation-action",
                    crate::tr!("+ Chat"),
                )))
                .unwrap(),
            )
        })
    };
    let has_fill = |output: &egui::FullOutput, rect: egui::Rect, fill| {
        output.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Rect(r)
            if r.fill == fill && r.rect.center().distance(rect.center()) < 1.0)
        })
    };

    let (row, plus) = geometry();
    let intent_plus = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new((
                "test-navigation-action",
                crate::tr!("+ Intent"),
            )))
        })
        .unwrap();
    assert!(row.contains_rect(plus));
    assert!(has_fill(&idle, plus, primary_action_fill()));
    assert!(has_fill(&idle, intent_plus, primary_action_fill()));
    assert!(!has_fill(&idle, row, HOVER_FILL));
    assert!(!has_fill(&idle, plus, primary_action_hover_fill()));
    let row_hover = draw(&mut app, vec![egui::Event::PointerMoved(row.center())]);
    let (row, plus) = geometry();
    assert!(has_fill(&row_hover, row, HOVER_FILL));
    assert!(has_fill(&row_hover, plus, primary_action_fill()));
    let plus_hover = draw(&mut app, vec![egui::Event::PointerMoved(plus.center())]);
    let (row, plus) = geometry();
    assert!(has_fill(&plus_hover, row, HOVER_FILL));
    let hover = primary_action_hover_fill();
    let idle = primary_action_fill();
    assert!(has_fill(&plus_hover, plus, hover));
    assert!(hover.r() > idle.r() && hover.g() > idle.g() && hover.b() > idle.b());
}
