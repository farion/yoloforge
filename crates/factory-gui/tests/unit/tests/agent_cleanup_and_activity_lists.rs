#[test]
fn retired_engineer_is_absent_from_agent_cards_even_with_cached_sessions() {
    use factory_protocol::directs::{Direct, DirectState};
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        reference: None,
        project_id: project,
        release_agent: true,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: Some(root),
        current_command_id: Some(root),
        preparation_failed: false,
    };
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .directs
        .push(direct.clone());
    let stale = CommandId::new();
    crate::project_agents::set_test_data(
        &mut app,
        ProjectAgents {
            sessions: vec![AgentSession {
                role: "engineer".into(),
                root: stale,
                latest: stale,
                state: "succeeded".into(),
                created_unix_ms: 0,
            }],
            ..Default::default()
        },
    );
    app.set_page(Page::ProjectActivity);
    app.active_tab = 0;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1100.0, 750.0), events);
    let _ = draw(&mut app, vec![]);
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-agent-card", "engineer"))))
        .is_none());
    assert!(app.tabs.is_empty());
    let text = frame_text(&draw(&mut app, vec![]));
    assert!(!text.iter().any(|text| text == "Engineer"));
    assert!(!app
        .settings
        .pending
        .iter()
        .any(|r| r.path.contains("/agents/engineer/")));
}

#[test]
fn engineer_survives_partial_snapshots_and_ignores_delayed_pre_clear_roots() {
    use crate::backend::Event;
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        reference: None,
        project_id: project,
        release_agent: true,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: None,
        selection: None,
        root_command_id: None,
        current_command_id: None,
        preparation_failed: false,
    };
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.event_cursor = 10;
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let mut partial = app.snapshot.as_ref().unwrap().as_ref().clone();
    partial.event_cursor = 11;
    partial.directs.clear();
    app.backend
        .emit_for_test(Event::Snapshot(Ok(partial.clone())));
    app.receive();
    assert_eq!(app.snapshot.as_ref().unwrap().directs.len(), 1);
    assert_eq!(app.snapshot.as_ref().unwrap().directs[0].id, direct.id);
    partial.event_cursor = 9;
    let mut stale = direct.clone();
    stale.root_command_id = Some(CommandId::new());
    stale.current_command_id = stale.root_command_id;
    partial.directs = vec![stale];
    app.backend.emit_for_test(Event::Snapshot(Ok(partial)));
    app.receive();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].root, direct.id);
    assert_eq!(
        app.snapshot.as_ref().unwrap().directs[0].root_command_id,
        None
    );
}

#[test]
fn agent_cleanup_rejections_are_visible_and_preserve_the_conversation() {
    use crate::app::ToastKind;
    use crate::backend::{Event, Failure};
    use factory_protocol::project_agents::DeleteSessions;
    for role in ["merger", "orchestrator", "memorizer", "supervisor"] {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let root = CommandId::new();
        app.push_session_tab(project, root, role.into(), None);
        let error = "Factory HTTP 403: Projektzugriff verweigert.";
        let request = app.write(
            "Cleanup",
            "POST",
            format!("/v1/projects/{project}/agents/{role}/cleanup"),
            serde_json::json!(DeleteSessions {
                request_id: RequestId::new()
            }),
        );
        app.backend.emit_for_test(Event::Request(
            request,
            Err(Failure {
                message: error.into(),
                uncertain: false,
            }),
        ));
        app.receive();
        assert!(
            app.notices
                .iter()
                .any(|notice| notice.0 == error && notice.2 == ToastKind::Error),
            "{role}: a rejected cleanup must not silently disappear"
        );
        assert!(app
            .action_errors
            .iter()
            .any(|(_, message)| message.contains(error)));
        assert_eq!(
            app.tabs[0].root, root,
            "a rejected cleanup must retain its context"
        );
        assert!(
            !app.settings
                .pending
                .iter()
                .any(|pending| pending.id == request),
            "a definitive rejection must not be replayed automatically"
        );
    }
}

#[test]
fn agent_cleanup_transport_failure_keeps_the_saved_request_for_automatic_retry() {
    use crate::backend::{Event, Failure};
    use factory_protocol::project_agents::DeleteSessions;
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let request = app.write(
        "Integrator-Verlauf leeren",
        "POST",
        format!("/v1/projects/{project}/agents/merger/cleanup"),
        serde_json::json!(DeleteSessions {
            request_id: RequestId::new()
        }),
    );
    let notices = app.notices.len();
    app.backend.emit_for_test(Event::Request(
        request,
        Err(Failure {
            message: "HTTP timeout".into(),
            uncertain: true,
        }),
    ));
    app.receive();
    assert!(app
        .settings
        .pending
        .iter()
        .any(|pending| pending.id == request));
    assert!(app.delivery_waiting(request));
    assert_eq!(
        app.notices.len(),
        notices,
        "automatic recovery is not a definitive rejection"
    );
    assert!(app
        .action_errors
        .iter()
        .any(|(_, message)| message.contains("HTTP timeout")));
}

#[test]
fn engineer_cleanup_snapshot_switches_the_open_tab_to_an_empty_session() {
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let mut direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: CommandId::new(),
        reference: None,
        project_id: project,
        release_agent: true,
        state: DirectState::Open,
        created_unix_ms: 10,
        stream_id: None,
        selection: None,
        root_command_id: Some(root),
        current_command_id: Some(root),
        preparation_failed: false,
    };
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .directs
        .push(direct.clone());
    app.open_direct(&direct);
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
    app.tabs[0].archives.insert(
        root,
        vec![std::sync::Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 10,
            message: serde_json::json!({"id":"old-engineer-message","type":"user",
            "parts":[{"type":"text","text":"Alter Engineer-Verlauf"}]}),
        })],
    );
    complete_session_archive_reads(&mut app);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let output = ctx.run(frame_input(egui::vec2(1100.0, 750.0), vec![]), |ctx| {
            app.update(ctx)
        });
        frame_text(&output)
    };
    assert!(draw(&mut app)
        .iter()
        .any(|text| text.contains("Alter Engineer-Verlauf")));
    direct.root_command_id = None;
    direct.current_command_id = None;
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs = vec![direct.clone()];
    assert!(
        !draw(&mut app)
            .iter()
            .any(|text| text.contains("Alter Engineer-Verlauf")),
        "cached messages from the deleted context must disappear from the actual transcript"
    );
    let tab = &app.tabs[0];
    assert_eq!(tab.direct_id, Some(direct.id));
    assert_eq!(
        tab.root, direct.id,
        "the old archive must no longer be displayed"
    );
}

#[test]
fn agent_session_actions_are_in_the_top_right_header() {
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let sessions: Vec<_> = [(120_000, "waiting_input"), (60_000, "succeeded")]
        .into_iter()
        .map(|(created_unix_ms, state)| {
            let root = CommandId::new();
            AgentSession {
                role: "orchestrator".into(),
                root,
                latest: root,
                state: state.into(),
                created_unix_ms,
            }
        })
        .collect();
    let first = sessions[0].root;
    let older = crate::model::timestamp(sessions[1].created_unix_ms);
    crate::project_agents::set_test_data(
        &mut app,
        ProjectAgents {
            sessions,
            ..Default::default()
        },
    );
    app.set_page(Page::ProjectActivity);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, width, events| shell_frame(app, egui::vec2(width, 750.0), events);
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let delete = || {
        ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-agent-session-delete")))
            .unwrap()
    };
    let choose = || rect(egui::Id::new("test-agent-session-choose"));
    let text = |output: egui::FullOutput| frame_text(&output);

    let _ = draw(&mut app, 1100.0, vec![]);
    let engineer = rect(egui::Id::new(("test-agent-card", "orchestrator")));
    let _ = draw(
        &mut app,
        1100.0,
        click_events(engineer.left_center() + egui::vec2(6.0, 0.0)),
    );
    assert_eq!(app.tabs[app.active_tab - 1].root, first);
    for width in [820.0, 1100.0] {
        let _ = draw(&mut app, width, vec![]);
        let title = rect(egui::Id::new("test-intent-title"));
        let more = rect(egui::Id::new("test-session-more"));
        assert!(title.right() < choose().left());
        assert!(choose().right() < delete().0.left() && delete().0.right() < more.left());
        assert_eq!(choose().center().y, more.center().y);
        assert_eq!(delete().0.center().y, more.center().y);
        assert!(delete().1);
    }
    app.online = false;
    let _ = draw(&mut app, 1100.0, vec![]);
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.tabs.len(), 1);
    app.online = true;
    app.active_tab = 1;
    let _ = draw(&mut app, 1100.0, vec![]);
    let _ = draw(&mut app, 1100.0, click_events(choose().center()));
    assert!(text(draw(&mut app, 1100.0, vec![])).contains(&older));
    egui::Popup::close_all(&ctx);
    let _ = draw(&mut app, 1100.0, vec![]);
    let _ = draw(&mut app, 1100.0, click_events(delete().0.center()));
    assert!(text(draw(&mut app, 1100.0, vec![])).iter().any(|label| {
        label == crate::tr!("Ältere beendete OpenCode-Sessions dieser Rolle werden dauerhaft gelöscht. Die aktuelle Session, laufende Arbeit und Intent-Logs bleiben erhalten.")
    }));
    let path = format!(
        "/v1/projects/{}/agents/orchestrator/cleanup",
        app.tabs[app.active_tab - 1].project
    );
    assert!(!app.settings.pending.iter().any(|r| r.path == path));
    let confirm = rect(egui::Id::new("test-agent-session-confirm-cleanup"));
    let _ = draw(&mut app, 1100.0, click_events(confirm.center()));
    assert!(app
        .settings
        .pending
        .iter()
        .any(|r| r.method == "POST" && r.path == path));
}

#[test]
fn agents_dashboard_wraps_into_fewer_columns_at_narrow_widths() {
    let mut app = fixture();
    app.set_page(Page::ProjectActivity);
    crate::project_agents::set_test_data(&mut app, Default::default());
    let project = app.settings.project;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, width, events| {
        ctx.run(frame_input(egui::vec2(width, 1000.0), events), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| crate::project_agents::show(app, ui));
        })
    };
    let card = |role: &'static str| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-agent-card", role))))
            .unwrap()
    };
    let roles = [
        "orchestrator",
        "implementer",
        "reviewer",
        "merger",
        "memorizer",
        "supervisor",
        "direct",
    ];
    for (width, columns) in [(360.0, 1), (500.0, 2), (760.0, 3)] {
        let output = draw(&mut app, width, vec![]);
        let rects = roles.map(card);
        for row in rects.chunks(columns) {
            assert!(row
                .iter()
                .all(|rect| rect.top() == row[0].top() && rect.right() <= width));
            assert!(row.windows(2).all(|pair| pair[0].right() < pair[1].left()));
        }
        assert!(rects[columns].top() > rects[0].bottom());
        let keyboards: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == egui_phosphor::regular::KEYBOARD =>
                {
                    Some(text.pos + text.galley.mesh_bounds.center().to_vec2())
                }
                _ => None,
            })
            .collect();
        assert_eq!(keyboards.len(), 2);
        let inset = f32::from(design::FLOW_CARD_INSET);
        for role in ["implementer", "direct"] {
            let rect = card(role);
            let marker = keyboards
                .iter()
                .find(|&&point| rect.contains(point))
                .expect(role);
            assert!((rect.right() - marker.x - inset - 9.0).abs() < 1.0);
            assert!((marker.y - rect.top() - inset - 12.0).abs() < 1.0);
        }
    }
    let _ = draw(&mut app, 760.0, click_events(card("direct").center()));
    assert_eq!(app.page(), Page::ProjectActivity);
    assert_eq!(app.settings.project, project);
    assert!(
        app.tabs.is_empty(),
        "the tile opens a picker, not a new session"
    );
}

#[test]
fn agents_dashboard_counts_working_directs_and_opens_the_selected_session() {
    use factory_protocol::project_agents::{DirectAssignment, ProjectAgents};
    let mut app = fixture();
    let [first, second] = [CommandId::new(), CommandId::new()];
    let root = CommandId::new();
    crate::project_agents::set_test_data(
        &mut app,
        ProjectAgents {
            working_directs: Some(vec![
                DirectAssignment {
                    id: first,
                    root: None,
                    reference: Some("YOLO-1".into()),
                    title: None,
                },
                DirectAssignment {
                    id: second,
                    root: Some(root),
                    reference: Some("YOLO-2".into()),
                    title: Some("Fix the build".into()),
                },
            ]),
            ..Default::default()
        },
    );
    app.set_page(Page::ProjectActivity);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| shell_frame(app, egui::vec2(1360., 900.), events);
    let text = |output: egui::FullOutput| frame_text(&output);
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    draw(&mut app, vec![]);
    assert!(text(draw(&mut app, vec![])).contains(&crate::tr!("{} in Arbeit", 2)));
    let card = rect(egui::Id::new(("test-agent-card", "direct")));
    draw(
        &mut app,
        click_events(card.left_center() + egui::vec2(6.0, 0.0)),
    );
    let labels = text(draw(&mut app, vec![]));
    assert!(labels.contains(&format!("YOLO-1 · {}", crate::tr!("Chat"))));
    assert!(labels.iter().any(|label| label == "YOLO-2 · Fix the build"));
    assert!(app.tabs.is_empty());
    assert!(
        app.snapshot.as_ref().unwrap().directs.is_empty(),
        "the Agents snapshot doesn't need the Directs list"
    );
    let row = rect(egui::Id::new(("test-working-direct", second)));
    draw(&mut app, click_events(row.center()));
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(second));
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
}

#[test]
fn legacy_activity_list_filters_the_selected_background_role() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut add = |role: &str| {
        let mut run = snapshot.commands[0].clone();
        run.id = CommandId::new();
        run.state = CommandState::Pending;
        let spec = run.agent_spec.as_mut().unwrap();
        spec.read_only = true;
        spec.role = role.into();
        let id = run.session_root();
        snapshot.commands.push(run);
        id
    };
    let [supervisor, memorizer, reviewer, orchestrator] =
        ["supervisor", "memorizer", "reviewer", "orchestrator"].map(&mut add);
    app.set_page(Page::ProjectActivity);
    let ctx = app.backend.context().clone();
    let mut render = |events| {
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| app.session_list(ui, Page::ProjectActivity));
        })
    };
    let count =
        |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().filter(|s|
        matches!(&s.shape, egui::epaint::Shape::Text(t) if t.galley.job.text == label)).count()
        };
    let _ = render(vec![]);
    let initial = render(vec![]);
    assert_eq!(count(&initial, "Wartet auf Start"), 3);
    let row = |name, root| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((name, root))));
    let card = row("test-session-row", memorizer).unwrap();
    let title = row("test-session-row-title", memorizer).unwrap();
    for root in [supervisor, orchestrator] {
        let other = row("test-session-row", root).unwrap();
        assert_eq!((card.left(), card.right()), (other.left(), other.right()));
    }
    assert!(row("test-session-row", reviewer).is_none());
    assert!(
        card.contains_rect(title)
            && title.left() > card.left() + f32::from(design::FLOW_CARD_INSET)
    );
    let rect = |id| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id)))
            .unwrap()
    };
    let search = rect("test-project-activity-search");
    let filter = rect("test-project-activity-filter");
    assert!(filter.left() >= search.right() && (filter.center().y - search.center().y).abs() < 2.0);
    let _ = render(click_events(filter.center()));
    let _ = render(vec![]);
    let pos = ctx
        .data_mut(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new((
                "test-section-filter-option",
                "Nach Rolle filtern",
                "Memorizer",
            )))
        })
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
    let filtered = render(vec![]);
    assert_eq!(count(&filtered, "Wartet auf Start"), 1);
    assert_eq!(
        count(&filtered, "Supervisor"),
        0,
        "Supervisor must not appear after the popup closes"
    );
    let card = row("test-session-row", memorizer).unwrap();
    let _ = render(click_events(card.left_center() + egui::vec2(6.0, 0.0)));
    assert_eq!(app.tabs[app.active_tab - 1].root, memorizer);
}

#[test]
fn legacy_indexed_activity_list_shows_totals_only_for_its_scope() {
    let mut app = fixture();
    app.set_page(Page::ProjectActivity);
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(factory_protocol::desktop_reads::CAPABILITY.into());
    let mut run = snapshot.commands[0].clone();
    run.state = CommandState::Pending;
    let spec = run.agent_spec.as_mut().unwrap();
    spec.role = "supervisor".into();
    spec.read_only = true;
    snapshot.commands = vec![run.clone()];

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| app.session_list(ui, Page::ProjectActivity));
        })
    };
    let tab = |index: usize| {
        ctx.data(|d| {
            d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new((
                "test-project-activity-bucket-tab",
                index,
            )))
        })
        .unwrap()
    };
    let assert_labels = |output: &egui::FullOutput, labels: [&str; 2]| {
        let text = frame_text(&output);
        for label in labels {
            assert!(
                text.iter().any(|t| t == label),
                "missing tab label: {label}"
            );
        }
    };

    let _ = draw(&mut app, vec![]);
    assert_labels(&draw(&mut app, vec![]), ["Aktiv", "Verlauf"]);
    let query = factory_protocol::desktop_reads::ViewQuery {
        view: "sessions".into(),
        role: "activity".into(),
        project: app.settings.project,
        ..Default::default()
    };
    app.desktop_window = Some((query.clone(), None, None, vec![], None));
    app.activity_counts = Some(factory_protocol::desktop_reads::ActivityCounts {
        active: 32,
        archive: 67,
    });
    assert_labels(&draw(&mut app, vec![]), ["Aktiv (32)", "Verlauf (67)"]);
    assert_eq!((tab(0).1, tab(1).1), (true, false));
    let _ = draw(&mut app, click_events(tab(1).0.center()));
    assert!(app.sessions_closed);

    // The next scoped response contains only the archive page, not the open runs.
    run.state = CommandState::Succeeded;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands = vec![run];
    app.desktop_window = Some((
        factory_protocol::desktop_reads::ViewQuery {
            closed: true,
            ..query
        },
        None,
        None,
        vec![],
        None,
    ));
    assert_labels(&draw(&mut app, vec![]), ["Aktiv (32)", "Verlauf (67)"]);
    assert_eq!((tab(0).1, tab(1).1), (false, true));
    app.query = "anderer Suchtext".into();
    assert_labels(&draw(&mut app, vec![]), ["Aktiv", "Verlauf"]);
    assert_eq!((tab(0).2, tab(1).2), (None, None));
}

#[test]
fn indexed_directs_show_both_server_totals_even_on_an_empty_page() {
    use factory_protocol::desktop_reads::{ActivityCounts, ViewQuery, CAPABILITY};

    let mut app = fixture();
    app.set_page(Page::Sessions);
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    snapshot.directs.clear();
    let query = ViewQuery {
        view: "sessions".into(),
        role: "directs".into(),
        project: app.settings.project,
        ..Default::default()
    };
    let draw = |app: &mut App| {
        let frame = shell_frame(app, egui::vec2(1360.0, 900.0), vec![]);
        frame_text(&frame)
    };
    let assert_labels = |text: Vec<String>, labels: [&str; 2]| {
        for label in labels {
            assert!(
                text.iter().any(|t| t == label),
                "missing Directs tab label: {label}"
            );
        }
    };
    let _ = draw(&mut app);
    assert_labels(draw(&mut app), ["Offen", "Archiviert"]);
    app.desktop_window = Some((query.clone(), None, None, vec![], None));
    app.direct_counts = Some(ActivityCounts {
        active: 32,
        archive: 67,
    });
    assert_labels(draw(&mut app), ["Offen (32)", "Archiviert (67)"]);

    app.sessions_closed = true;
    assert_labels(draw(&mut app), ["Offen (32)", "Archiviert (67)"]);
    app.desktop_window = Some((
        ViewQuery {
            closed: true,
            ..query
        },
        None,
        None,
        vec![],
        None,
    ));
    assert_labels(draw(&mut app), ["Offen (32)", "Archiviert (67)"]);
    app.query = "another search".into();
    assert_labels(draw(&mut app), ["Offen", "Archiviert"]);
}

#[test]
fn return_to_draft_confirmation_stays_compact() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.dialog = Some(Dialog::form(
        crate::tr!("Zurück zum Entwurf"),
        crate::tr!("Session und Worktree werden endgültig verworfen. Prompt, Anhänge und bereits integrierte Ergebnisse bleiben erhalten. Noch nicht gestartete Folge-Intents werden neu zugeordnet."),
        "POST", format!("/v1/tasks/{}/return-to-draft", TicketId::new()), json!({}),
    ));
    let mut output = None;
    for _ in 0..4 {
        output = Some(
            ctx.run(frame_input(egui::vec2(875.0, 1044.0), vec![]), |ctx| {
                app.draw_dialog(ctx)
            }),
        );
    }
    let confirm: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new("test-inbox-draft-confirm")))
        .unwrap();
    let title = output
        .unwrap()
        .shapes
        .into_iter()
        .find_map(|s| match s.shape {
            egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Zurück zum Entwurf") => {
                Some(text.pos)
            }
            _ => None,
        })
        .unwrap();
    assert!(
        confirm.bottom() - title.y < 235.0,
        "confirmation footer is too far from the title"
    );
    assert!(app.settings.pending.is_empty());
}
