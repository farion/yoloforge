use super::*;
#[test]
fn title_explains_automatic_tag_and_keeps_existing_tags() {
    let mut run = Release {
        id: RequestId::new(),
        project: ProjectId::new(),
        runner: RunnerId::new(),
        status: Status::Running,
        cancel_requested: false,
        started_unix_ms: 0,
        finished_unix_ms: None,
        script: String::new(),
        checkout_commit: None,
        checkout_dirty: None,
        tag: None,
        attributes: Values::new(),
    };
    assert_eq!(release_title(&run), "Tag wird noch automatisch gesetzt …");
    for key in ["RESUME_TAG", "RELEASE_TAG", "TAG"] {
        run.attributes.clear();
        run.attributes.insert(key.into(), json!("v1.2.3"));
        assert_eq!(release_title(&run), "v1.2.3");
    }
    run.tag = Some("v2.0.0".into());
    assert_eq!(release_title(&run), "v2.0.0");
    run.tag = None;
    run.attributes.clear();
    for status in [Status::Succeeded, Status::Failed, Status::Cancelled] {
        run.status = status;
        assert_eq!(release_title(&run), "Kein Tag gesetzt");
    }
}

#[test]
fn historical_pages_do_not_replace_live_admission_state_or_resurrect_cancelled_selection() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let before = RequestId::new();
    app.releases.overviews.insert(
        project,
        Overview {
            busy: true,
            ..Default::default()
        },
    );
    app.releases.history_cursors.insert(project, before);
    app.releases
        .pending
        .insert(100, Operation::History(project, before));
    assert!(response(&mut app, 100, &Ok(json!(Overview::default()))));
    assert!(app.releases.overviews[&project].busy);
    assert!(app.releases.history_pages.contains_key(&project));
    app.releases.history_cursors.remove(&project);
    app.releases.history_pages.remove(&project);
    app.releases
        .pending
        .insert(101, Operation::History(project, before));
    assert!(response(&mut app, 101, &Ok(json!(Overview::default()))));
    assert!(
        !app.releases.history_pages.contains_key(&project),
        "A late page cannot undo Latest releases"
    );
}

#[test]
fn engineer_timeline_excludes_integrations_without_removing_integrator_records() {
    use crate::project_merger_view::{timeline_steps, TimelineStep};
    use factory_protocol::project_checks::{Handoff, HandoffReason::*, Run};
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    let release = |id| Release {
        id,
        project,
        runner,
        status: Status::Succeeded,
        cancel_requested: false,
        started_unix_ms: 10,
        finished_unix_ms: None,
        script: String::new(),
        checkout_commit: None,
        checkout_dirty: None,
        tag: None,
        attributes: Default::default(),
    };
    let owned = RequestId::new();
    let unrelated = RequestId::new();
    let handoffs = [
        EngineerRelease,
        ReleaseFailed,
        ScriptChanges,
        ScriptConflict,
        ValidationRetry,
        ProductRepair,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, reason)| Handoff {
        sequence: index as u64,
        at_ms: 10,
        reason,
        release: Some(owned),
        integration: (reason != EngineerRelease).then_some(1),
    })
    .collect::<Vec<_>>();
    let validation = Run {
        id: RequestId::new(),
        integration: 1,
        project,
        commit: "abc".into(),
        state: "failed".into(),
        runner: Some(runner),
        started_ms: 10,
        queued_ms: Some(5),
        finished_ms: Some(20),
        exit_code: Some(1),
        log: "test failure".into(),
        engineer: None,
        next_action: "repair_product".into(),
    };
    app.releases.overviews.insert(
        project,
        Overview {
            next_before: None,
            runners: vec![],
            busy: false,
            history: vec![release(owned), release(unrelated)],
            handoffs: handoffs.clone(),
            validations: vec![validation.clone()],
        },
    );
    let steps = engineer_steps(&app, project);
    assert_eq!(steps.len(), 2);
    assert!(matches!(&steps[0], TimelineStep::Handoff(event) if event.reason == EngineerRelease));
    assert!(matches!(&steps[1], TimelineStep::Release(run) if run.id == owned));
    let mut tab = App::new_session_tab(
        project,
        factory_core::CommandId::new(),
        "Integrator".into(),
        None,
    );
    tab.merger_handoffs = handoffs;
    tab.merger_validations = vec![std::sync::Arc::new(validation)];
    let integration = timeline_steps(&tab);
    assert!(integration
        .iter()
        .any(|step| matches!(step, TimelineStep::Validation(run) if run.log == "test failure")));
    assert!(integration
        .iter()
        .any(|step| matches!(step, TimelineStep::ValidationHandoff(_))));
    assert_eq!(
        integration
            .iter()
            .filter(|step| matches!(step, TimelineStep::Handoff(_)))
            .count(),
        6
    );
    assert!(engineer_steps(&app, ProjectId::new()).is_empty());
}

#[test]
fn overview_explicit_read_failure_is_inline_and_clears_after_recovery() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
    snapshot.server_capabilities.push(CAPABILITY.into());
    let project = app.settings.project.unwrap();
    let refresh = |app: &mut App, result| {
        let id = app.next_request;
        request(
            app,
            Operation::Overview(project),
            "GET",
            start_path(project),
            Value::Null,
        );
        assert!(app.releases.pending.get(&id) == Some(&Operation::Overview(project)));
        assert!(response(app, id, &result));
    };
    let overview = json!(Overview {
        next_before: None,
        runners: vec![],
        history: vec![],
        busy: false,
        validations: vec![],
        handoffs: vec![]
    });
    let failure = || {
        Err(crate::backend::Failure {
            message: "HTTP 503".into(),
            uncertain: false,
        })
    };
    let notices = app.notices.len();
    app.settings.page = Page::Tasks;
    refresh(&mut app, Ok(overview.clone()));
    refresh(&mut app, failure());
    assert_eq!(app.notices.len(), notices);
    assert!(app.releases.overviews.contains_key(&project));
    assert!(overview_error(&app, ProjectId::new()).is_none());

    app.settings.page = Page::Releases;
    refresh(&mut app, failure());
    assert_eq!(app.notices.len(), notices);
    assert_eq!(app.action_errors.len(), 1);
    let message = overview_error(&app, project).unwrap();
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
    });
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.job.text == message)));

    refresh(&mut app, Ok(overview));
    assert!(overview_error(&app, project).is_none());
    refresh(&mut app, Ok(json!({"invalid": true})));
    assert!(overview_error(&app, project).is_some());
    assert_eq!(app.notices.len(), notices);
}

#[test]
fn release_output_has_a_large_black_console_even_for_a_short_log() {
    let log = "Compiling release\nDone";
    for (window, expected_width) in [((500.0, 360.0), 436.0), ((1440.0, 900.0), 1100.0)] {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let id = RequestId::new();
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        app.releases.details.insert(
            (project, id),
            Detail {
                release: Release {
                    id,
                    project,
                    runner,
                    tag: None,
                    status: Status::Running,
                    cancel_requested: false,
                    started_unix_ms: 0,
                    finished_unix_ms: None,
                    script: "test-script".into(),
                    checkout_commit: None,
                    checkout_dirty: None,
                    attributes: Values::new(),
                },
                log: log.into(),
            },
        );
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(window.0, window.1));
        let (output, console) = (0..2)
            .find_map(|_| {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(viewport),
                        ..Default::default()
                    },
                    |ctx| show_output(ctx, &mut app, project, id),
                );
                let console = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill == egui::Color32::BLACK => Some(r.rect),
                    _ => None,
                });
                console.map(|rect| (output, rect))
            })
            .expect("black console must be painted as soon as the modal is visible");
        assert!(viewport
            .shrink(design::DIALOG_OUTER_GAP)
            .contains_rect(console));
        assert!((console.center().x - viewport.center().x).abs() <= 1.0);
        assert!(console.width() >= expected_width - 52.0, "{console:?}");
        assert!(console.height() >= viewport.height() - 270.0, "{console:?}");
        let text = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.job.text == log => Some(t),
                _ => None,
            })
            .expect("short log must be visible");
        assert!(console.contains_rect(text.visual_bounding_rect()));
        assert_eq!(
            text.galley.job.sections[0].format.font_id,
            egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE)
        );
    }
}

#[test]
fn release_script_hint_is_left_of_new_chat_only_on_releases() {
    for page in [Page::Releases, Page::Overview] {
        let mut app = crate::tests::fixture();
        app.settings.page = page;
        let ctx = app.backend.context().clone();
        let mut output = None;
        for _ in 0..3 {
            output = Some(crate::tests::shell_frame(
                &mut app,
                egui::vec2(1360., 900.),
                vec![],
            ));
        }
        let output = output.unwrap();
        let hint = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == crate::tr!("Release-Script ändern?") =>
            {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        });
        if page == Page::Releases {
            let hint = hint.expect("release script hint must be visible");
            let button = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-new-chat")))
                .unwrap();
            let header = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-page-header")))
                .unwrap();
            assert!(header.contains_rect(hint));
            assert!(hint.right() < button.left());
            assert!((hint.center().y - button.center().y).abs() <= 2.);
        } else {
            assert!(
                hint.is_none(),
                "release script hint must not appear on Overview"
            );
        }
    }
}

#[test]
fn project_menu_has_no_agent_links_with_or_without_cached_direct() {
    use factory_protocol::directs::{Direct, DirectState};
    for page in [
        Page::Tasks,
        Page::Overview,
        Page::Synchronization,
        Page::Releases,
    ] {
        for cached in [false, true] {
            let mut app = crate::tests::fixture();
            app.settings.page = page;
            let project = app.settings.project.unwrap();
            let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.push(CAPABILITY.into());
            snapshot.directs.clear();
            let command = &snapshot.commands[0];
            let direct = Direct {
                deferred_release_command_id: None,
                follow_ups: Default::default(),
                checkout_sync: None,
                queue_wait: None,
                decision_pending: false,
                id: factory_core::CommandId::new(),
                project_id: project,
                release_agent: true,
                reference: None,
                state: DirectState::Open,
                created_unix_ms: 1,
                stream_id: Some(command.stream_id),
                selection: None,
                root_command_id: Some(command.id),
                current_command_id: Some(command.id),
                preparation_failed: false,
            };
            if cached {
                snapshot.directs.push(direct.clone());
            }
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| {
                crate::tests::shell_frame(app, egui::vec2(1360., 900.), events)
            };
            for _ in 0..3 {
                let _ = draw(&mut app, vec![]);
            }
            let (_, menu) = ctx
                .data(|d| {
                    d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))
                })
                .unwrap();
            let _ = draw(&mut app, crate::tests::click_events(menu.center()));
            for _ in 0..2 {
                let _ = draw(&mut app, vec![]);
            }
            let output = draw(&mut app, vec![]);
            let text = crate::tests::frame_text(&output);
            for label in [
                crate::tr!("Integrator öffnen"),
                crate::tr!("Projekt-Engineer öffnen"),
            ] {
                assert!(
                    !text.iter().any(|text| text == label),
                    "{page:?}, cached={cached}: {label}"
                );
            }
            assert_eq!(app.active_tab, 0);
            if matches!(page, Page::Overview | Page::Releases) {
                let _ = draw(&mut app, crate::tests::click_events(menu.center()));
                let button = ctx
                    .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-new-chat")))
                    .unwrap();
                let header = ctx
                    .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-page-header")))
                    .unwrap();
                assert!(header.contains_rect(button));
                let _ = draw(&mut app, crate::tests::click_events(button.center()));
                let request = app
                    .settings
                    .pending
                    .iter()
                    .find(|request| request.path == "/v1/directs")
                    .expect("header must create a new Chat, even with a cached Engineer");
                assert_eq!(request.body["project_id"], json!(project));
                assert!(!app
                    .settings
                    .pending
                    .iter()
                    .any(|request| request.path.ends_with("/project-engineer")));
                assert!(app.tabs.is_empty());
            }
        }
    }
}

#[test]
fn engineer_animates_while_starting_and_marks_the_prompt_on_receipt() {
    use factory_core::{AgentPhase, CommandKind, CommandState};
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = crate::tests::fixture();
    app.online = true;
    let project = app.settings.project.unwrap();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    command.kind = CommandKind::RunAgent;
    command.state = CommandState::Accepted;
    let id = command.id;
    command.agent_progress = Some(factory_protocol::directs::startup_progress(
        command, "session", "",
    ));
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: factory_core::CommandId::new(),
        project_id: project,
        release_agent: true,
        reference: None,
        state: DirectState::Open,
        created_unix_ms: 1,
        stream_id: Some(command.stream_id),
        selection: None,
        root_command_id: Some(id),
        current_command_id: Some(id),
        preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let index = app.active_tab - 1;
    app.queued_session_prompts.insert(
        (direct.id, 1),
        (
            None,
            Some(id),
            crate::conversation::SubmittedPrompt::new("Test", std::iter::empty()),
        ),
    );
    assert_eq!(
        app.top_tab_status(index).label.as_deref(),
        Some(crate::tr!("Erstelle Session"))
    );
    assert!(app.top_tab_status(index).working);
    assert_eq!(
        app.submitted_session_prompts(index)[&1].1,
        crate::conversation::PENDING_PROMPT_MARKER
    );

    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0]
        .agent_progress
        .as_mut()
        .unwrap()
        .phase = AgentPhase::Running;
    assert_eq!(
        app.top_tab_status(index).label.as_deref(),
        Some(crate::tr!("Antwort entsteht …"))
    );
    assert!(app.top_tab_status(index).working);
    assert_eq!(app.submitted_session_prompts(index)[&1].1, crate::app::BLUE);
}

#[test]
fn release_navigation_gear_tracks_the_selected_project_from_other_pages() {
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Tasks;
    let project = app.settings.project.unwrap();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
    snapshot.server_capabilities.push(CAPABILITY.into());
    let mut other_project = snapshot.projects[0].clone();
    other_project.id = ProjectId::new();
    let other = other_project.id;
    snapshot.projects.push(other_project);
    let mut release = Release {
        tag: None,
        id: RequestId::new(),
        project,
        runner: snapshot.runners[0].id,
        status: Status::Running,
        cancel_requested: false,
        started_unix_ms: 0,
        finished_unix_ms: None,
        script: "test-script".into(),
        checkout_commit: None,
        checkout_dirty: None,
        attributes: Values::new(),
    };
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, time| {
        let output = ctx.run(
            egui::RawInput {
                time: Some(time),
                ..crate::tests::frame_input(egui::vec2(1360., 1000.), vec![])
            },
            |ctx| app.draw_shell(ctx),
        );
        let row: egui::Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-project-navigation", Page::Releases))))
            .unwrap();
        let gear = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == egui_phosphor::regular::GEAR_SIX
                    && row.contains(text.pos) =>
            {
                assert_eq!(text.galley.job.sections[0].format.color, BLUE);
                Some(text.angle)
            }
            _ => None,
        });
        (row, gear)
    };
    let refresh = |app: &mut App, history, busy| {
        let request = app.next_request;
        super::request(
            app,
            Operation::Overview(project),
            "GET",
            start_path(project),
            Value::Null,
        );
        assert!(app.releases.pending.get(&request) == Some(&Operation::Overview(project)));
        assert!(response(
            app,
            request,
            &Ok(json!(Overview {
                next_before: None,
                runners: vec![],
                history,
                busy,
                validations: vec![],
                handoffs: vec![]
            }))
        ));
    };

    let _ = draw(&mut app, 0.0);
    refresh(&mut app, vec![], true);
    let (idle_row, idle) = draw(&mut app, 0.1);
    assert_eq!(idle, None); // Paused projects and non-release work can also be busy.

    refresh(&mut app, vec![release.clone()], true);
    let (running_row, first_angle) = draw(&mut app, 0.2);
    let (_, second_angle) = draw(&mut app, 0.4);
    assert_eq!(running_row, idle_row);
    assert!(second_angle.unwrap() > first_angle.unwrap());

    app.factory_flow.motion = false;
    assert_eq!(draw(&mut app, 0.6).1, Some(0.0));
    app.factory_flow.motion = true;
    app.online = false;
    assert_eq!(draw(&mut app, 0.8).1, None);
    app.online = true;
    app.set_project(Some(other));
    assert_eq!(draw(&mut app, 1.0).1, None);
    let request = app.next_request;
    poll(&mut app);
    assert_eq!(
        app.next_request, request,
        "Changing sidebar projects must not fetch release history"
    );

    app.set_project(Some(project));
    assert!(draw(&mut app, 1.2).1.is_some());
    release.status = Status::Succeeded;
    refresh(&mut app, vec![release], false);
    assert_eq!(draw(&mut app, 1.4).1, None);
}

include!("release_actions_and_dialogs.rs");
