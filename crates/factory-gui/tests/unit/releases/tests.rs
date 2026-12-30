use super::*;
#[test]
fn title_explains_automatic_tag_and_keeps_existing_tags() {
    let mut run = Release {
        id: RequestId::new(), project: ProjectId::new(), runner: RunnerId::new(),
        status: Status::Running, cancel_requested: false, started_unix_ms: 0,
        finished_unix_ms: None, script: String::new(), checkout_commit: None,
        checkout_dirty: None, tag: None, attributes: Values::new(),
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
    let mut app=crate::tests::fixture();
    let project=app.settings.project.unwrap();
    let before=RequestId::new();
    app.releases.overviews.insert(project,Overview {busy:true,..Default::default()});
    app.releases.history_cursors.insert(project,before);
    app.releases.pending.insert(100,Operation::History(project,before));
    assert!(response(&mut app,100,&Ok(json!(Overview::default()))));
    assert!(app.releases.overviews[&project].busy);
    assert!(app.releases.history_pages.contains_key(&project));
    app.releases.history_cursors.remove(&project);
    app.releases.history_pages.remove(&project);
    app.releases.pending.insert(101,Operation::History(project,before));
    assert!(response(&mut app,101,&Ok(json!(Overview::default()))));
    assert!(!app.releases.history_pages.contains_key(&project),"A late page cannot undo Latest releases");
}

#[test]
fn engineer_timeline_excludes_integrations_without_removing_integrator_records() {
    use factory_protocol::project_checks::{Handoff, HandoffReason::*, Run};
    use crate::project_merger_view::{TimelineStep, timeline_steps};
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    let release = |id| Release { id, project, runner, status: Status::Succeeded,
        cancel_requested: false, started_unix_ms: 10, finished_unix_ms: None, script: String::new(),
        checkout_commit: None, checkout_dirty: None, tag: None, attributes: Default::default() };
    let owned = RequestId::new();
    let unrelated = RequestId::new();
    let handoffs = [EngineerRelease, ReleaseFailed, ScriptChanges, ScriptConflict, ValidationRetry, ProductRepair]
        .into_iter().enumerate().map(|(index, reason)| Handoff {
            sequence: index as u64, at_ms: 10, reason, release: Some(owned),
            integration: (reason != EngineerRelease).then_some(1),
        }).collect::<Vec<_>>();
    let validation = Run { id: RequestId::new(), integration: 1, project, commit: "abc".into(),
        state: "failed".into(), runner: Some(runner), started_ms: 10, queued_ms: Some(5),
        finished_ms: Some(20), exit_code: Some(1), log: "test failure".into(),
        engineer: None, next_action: "repair_product".into() };
    app.releases.overviews.insert(project, Overview { next_before:None, runners: vec![], busy: false,
        history: vec![release(owned), release(unrelated)], handoffs: handoffs.clone(),
        validations: vec![validation.clone()] });
    let steps = engineer_steps(&app, project);
    assert_eq!(steps.len(), 2);
    assert!(matches!(&steps[0], TimelineStep::Handoff(event) if event.reason == EngineerRelease));
    assert!(matches!(&steps[1], TimelineStep::Release(run) if run.id == owned));
    let mut tab = App::new_session_tab(project, factory_core::CommandId::new(), "Integrator".into(), None);
    tab.merger_handoffs = handoffs;
    tab.merger_validations = vec![std::sync::Arc::new(validation)];
    let integration = timeline_steps(&tab);
    assert!(integration.iter().any(|step|matches!(step, TimelineStep::Validation(run) if run.log == "test failure")));
    assert!(integration.iter().any(|step|matches!(step, TimelineStep::ValidationHandoff(_))));
    assert_eq!(integration.iter().filter(|step|matches!(step, TimelineStep::Handoff(_))).count(), 6);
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
        request(app, Operation::Overview(project), "GET", start_path(project), Value::Null);
        assert!(app.releases.pending.get(&id) == Some(&Operation::Overview(project)));
        assert!(response(app, id, &result));
    };
    let overview = json!(Overview { next_before:None, runners: vec![], history: vec![], busy: false,
        validations: vec![], handoffs: vec![] });
    let failure = || Err(crate::backend::Failure { message: "HTTP 503".into(), uncertain: false });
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
        app.releases.details.insert((project, id), Detail {
            release: Release {
                id, project, runner, tag: None, status: Status::Running,
                cancel_requested: false, started_unix_ms: 0, finished_unix_ms: None, script: "test-script".into(),
                checkout_commit: None, checkout_dirty: None, attributes: Values::new(),
            },
            log: log.into(),
        });
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(window.0, window.1));
        let (output, console) = (0..2).find_map(|_| {
            let output = ctx.run(egui::RawInput { screen_rect: Some(viewport), ..Default::default() },
                |ctx| show_output(ctx, &mut app, project, id));
            let console = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == egui::Color32::BLACK => Some(r.rect),
                _ => None,
            });
            console.map(|rect| (output, rect))
        }).expect("black console must be painted as soon as the modal is visible");
        assert!(viewport.shrink(design::DIALOG_OUTER_GAP).contains_rect(console));
        assert!((console.center().x - viewport.center().x).abs() <= 1.0);
        assert!(console.width() >= expected_width - 52.0, "{console:?}");
        assert!(console.height() >= viewport.height() - 270.0, "{console:?}");
        let text = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == log => Some(t),
            _ => None,
        }).expect("short log must be visible");
        assert!(console.contains_rect(text.visual_bounding_rect()));
        assert_eq!(text.galley.job.sections[0].format.font_id,
            egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE));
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
            output = Some(ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO, egui::vec2(1360., 900.))),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx)));
        }
        let output = output.unwrap();
        let hint = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text)
                if text.galley.job.text == crate::tr!("Release-Script ändern?") =>
                    Some(text.visual_bounding_rect()),
            _ => None,
        });
        if page == Page::Releases {
            let hint = hint.expect("release script hint must be visible");
            let button = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new("test-header-new-chat"))).unwrap();
            let header = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new("test-page-header"))).unwrap();
            assert!(header.contains_rect(hint));
            assert!(hint.right() < button.left());
            assert!((hint.center().y - button.center().y).abs() <= 2.);
        } else {
            assert!(hint.is_none(), "release script hint must not appear on Overview");
        }
    }
}

#[test]
fn project_menu_has_no_agent_links_with_or_without_cached_direct() {
    use factory_protocol::directs::{Direct,DirectState};
    for page in [Page::Tasks,Page::Overview,Page::Synchronization,Page::Releases] {
        for cached in [false,true] {
            let mut app=crate::tests::fixture();
            app.settings.page=page;
            let project=app.settings.project.unwrap();
            let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.push(CAPABILITY.into());
            snapshot.directs.clear();
            let command=&snapshot.commands[0];
            let direct=Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false,id:factory_core::CommandId::new(),project_id:project,
                release_agent:true,reference:None,state:DirectState::Open,created_unix_ms:1,
                stream_id:Some(command.stream_id),selection:None,root_command_id:Some(command.id),
                current_command_id:Some(command.id),preparation_failed:false};
            if cached {snapshot.directs.push(direct.clone());}
            let ctx=app.backend.context().clone();
            let draw=|app:&mut App,events|{
                ctx.run(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.,900.))),
                    events,..Default::default()
                },|ctx|app.draw_shell(ctx))
            };
            for _ in 0..3 {let _=draw(&mut app,vec![]);}
            let (_,menu)=ctx.data(|d|d.get_temp::<(egui::Rect,egui::Rect)>(
                egui::Id::new("test-project-controls"))).unwrap();
            let _=draw(&mut app,crate::tests::click_events(menu.center()));
            for _ in 0..2 {let _=draw(&mut app,vec![]);}
            let output=draw(&mut app,vec![]);
            let mut text=vec![];
            for shape in &output.shapes {
                crate::tests::shape_text(&shape.shape,&mut text);
            }
            for label in [crate::tr!("Integrator öffnen"),crate::tr!("Projekt-Engineer öffnen")] {
                assert!(!text.iter().any(|text|text==label),"{page:?}, cached={cached}: {label}");
            }
            assert_eq!(app.active_tab,0);
            if matches!(page,Page::Overview|Page::Releases) {
                let _=draw(&mut app,crate::tests::click_events(menu.center()));
                let button=ctx.data(|d|d.get_temp::<egui::Rect>(
                     egui::Id::new("test-header-new-chat"))).unwrap();
                let header=ctx.data(|d|d.get_temp::<egui::Rect>(
                    egui::Id::new("test-page-header"))).unwrap();
                assert!(header.contains_rect(button));
                let _=draw(&mut app,crate::tests::click_events(button.center()));
                let request = app.settings.pending.iter().find(|request| request.path == "/v1/directs")
                    .expect("header must create a new Chat, even with a cached Engineer");
                assert_eq!(request.body["project_id"], json!(project));
                assert!(!app.settings.pending.iter().any(|request| request.path.ends_with("/project-engineer")));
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
    command.agent_progress = Some(factory_protocol::directs::startup_progress(command, "session", ""));
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, id: factory_core::CommandId::new(), project_id: project,
        release_agent: true, reference: None, state: DirectState::Open, created_unix_ms: 1,
        stream_id: Some(command.stream_id), selection: None, root_command_id: Some(id),
        current_command_id: Some(id), preparation_failed: false };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let index = app.active_tab - 1;
    app.queued_session_prompts.insert((direct.id, 1), (None, Some(id),
        crate::conversation::SubmittedPrompt::new("Test", std::iter::empty())));
    assert_eq!(app.top_tab_status(index).label.as_deref(), Some(crate::tr!("Erstelle Session")));
    assert!(app.top_tab_status(index).working);
    assert_eq!(app.submitted_session_prompts(index)[&1].1, crate::conversation::PENDING_PROMPT_MARKER);

    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0]
        .agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    assert_eq!(app.top_tab_status(index).label.as_deref(), Some(crate::tr!("Antwort entsteht …")));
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
        let output = ctx.run(egui::RawInput {
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360., 1000.))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let row: egui::Rect = ctx.data_mut(|d| d.get_temp(
            egui::Id::new(("test-project-navigation", Page::Releases)),
        )).unwrap();
        let gear = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::GEAR_SIX
                && row.contains(text.pos) => {
                assert_eq!(text.galley.job.sections[0].format.color, BLUE);
                Some(text.angle)
            }
            _ => None,
        });
        (row, gear)
    };
    let refresh = |app: &mut App, history, busy| {
        let request = app.next_request;
        super::request(app, Operation::Overview(project), "GET", start_path(project), Value::Null);
        assert!(app.releases.pending.get(&request) == Some(&Operation::Overview(project)));
        assert!(response(app, request, &Ok(json!(Overview { next_before:None,runners: vec![], history, busy,validations:vec![],handoffs:vec![] }))));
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
    assert_eq!(app.next_request,request,"Changing sidebar projects must not fetch release history");

    app.set_project(Some(project));
    assert!(draw(&mut app, 1.2).1.is_some());
    release.status = Status::Succeeded;
    refresh(&mut app, vec![release], false);
    assert_eq!(draw(&mut app, 1.4).1, None);
}

#[test]
fn a_direct_release_action_loads_the_form_without_starting_a_release() {
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = crate::tests::fixture();
    app.online = true;
    let project = app.settings.project.unwrap();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    let direct = Direct { deferred_release_command_id: None, follow_ups: Default::default(), checkout_sync: None, queue_wait: None, decision_pending: false, id: factory_core::CommandId::new(), project_id: project, reference: None,
        state: DirectState::Open, created_unix_ms: 0, release_agent: false, stream_id: None,
        root_command_id: None, current_command_id: None, selection: None, preparation_failed: false };
    snapshot.directs.push(direct.clone());
    let runner = snapshot.runners[0].id;
    app.open_direct(&direct);
    let request = app.next_request;
    let text = "Noch nicht ausgerollt: Factory und Runner benötigen die neue Version.";
    open_context_from_direct(&mut app, &direct, text);
    assert!(app.releases.pending.get(&request) == Some(&Operation::Overview(project)));
    assert!(app.releases.modal.is_none());
    let definition = Definition { script: "test-script".into(), manifest_blob: None,
        manifest: serde_json::from_value(json!({"attributes":[
            {"key":"DEPLOY_FACTORY","label":"Factory rollout","kind":"checkbox","default":false},
            {"key":"DEPLOY_RUNNER","label":"Runner rollout","kind":"checkbox","default":false},
            {"key":"DEPLOY_ANDROID","label":"Android rollout","kind":"checkbox","default":true}
        ]})).unwrap() };
    let overview = Overview { next_before:None,runners: vec![AvailableRunner {
        checks: Default::default(), id: runner, name: "Runner".into(), agent_ready: true,
        checkout: Checkout { project, branch: "main".into(), path: "/checkout".into() },
        configuration: Configuration::Ready(definition.clone()),
    }], history: vec![], busy: false, validations: vec![], handoffs: vec![] };
    assert!(response(&mut app, request, &Ok(json!(overview))));
    assert_eq!(app.releases.modal, Some(project));
    assert_eq!(app.releases.drafts[&project].definition, definition);
    assert_eq!(app.releases.drafts[&project].input["DEPLOY_FACTORY"], true);
    assert_eq!(app.releases.drafts[&project].input["DEPLOY_RUNNER"], true);
    assert_eq!(app.releases.drafts[&project].input["DEPLOY_ANDROID"], false);
    // Prefills are ordinary editable inputs; no request is queued by editing.
    app.releases.drafts.get_mut(&project).unwrap().input.insert("DEPLOY_RUNNER".into(), json!(false));
    assert_eq!(app.releases.drafts[&project].values().unwrap()["DEPLOY_RUNNER"], false);
    app.releases.modal = None;
    let reopen = app.next_request;
    open_context_from_direct(&mut app, &direct, text);
    assert!(response(&mut app, reopen, &Ok(json!(overview))));
    assert_eq!(app.releases.drafts[&project].input["DEPLOY_RUNNER"], false,
        "Reopening an unconfirmed form must retain the user's edits");
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(direct.id));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn new_release_stays_visible_when_runner_is_temporarily_unavailable() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
    snapshot.server_capabilities.push(CAPABILITY.into());
    let project = app.settings.project.unwrap();
    let runner = AvailableRunner {
        checks:Default::default(),
        id: snapshot.runners[0].id,
        name: "Test-Runner".into(),
        agent_ready: true,
        checkout: Checkout {
            project,
            branch: "main".into(),
            path: "/checkout".into(),
        },
        configuration: Configuration::Ready(Definition {
            script: "test-script".into(),
            manifest_blob: None,
            manifest: Manifest::default(),
        }),
    };
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800., 600.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                let header = egui::TopBottomPanel::top("release-header")
                    .show(ctx, |ui| new_release_button(ui, app));
                let button = ctx.data_mut(|d| d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-icon-button", crate::tr!("Neues Release"))),
                )).unwrap();
                assert!(header.response.rect.contains_rect(button));
                egui::CentralPanel::default().show(ctx, |ui| show(ui, app));
            },
        )
    };
    let button_label_rect = |output: egui::FullOutput| {
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Neues Release"))),
            "The release list must not contain a second, text-labelled create button");
        output
            .shapes
            .into_iter()
            .find_map(|shape| match shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::PLUS => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
            .expect("New release button must stay visible")
    };

    let initial_rect = button_label_rect(draw(&mut app, vec![]));
    app.releases.overviews.insert(
        project,
        Overview {
            next_before:None,
            validations:vec![],
            handoffs:vec![],
            runners: vec![runner.clone()],
            history: vec![],
            busy: true,
        },
    );
    assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
    app.releases.overviews.get_mut(&project).unwrap().runners.clear();
    assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
    let pos = initial_rect.center();
    crate::tests::assert_hover_tooltip(
        &ctx,
        pos,
        crate::tr!("Das Projekt ist pausiert. Projekt fortsetzen, um ein Release zu starten."),
        |events| draw(&mut app, events),
    );
    draw(&mut app, crate::tests::click_events(pos));
    assert_eq!(app.releases.modal, None);

    let overview = app.releases.overviews.get_mut(&project).unwrap();
    overview.busy = false;
    assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
    draw(&mut app, crate::tests::click_events(pos));
    assert_eq!(app.releases.modal, None);

    app.releases.overviews.get_mut(&project).unwrap().runners.push(runner);
    assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
    draw(&mut app, crate::tests::click_events(pos));
    assert_eq!(app.releases.modal, Some(project));
}

#[test]
fn release_dialog_lists_online_runners_without_configuration_filters() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
    snapshot.server_capabilities.push(CAPABILITY.into());
    let project = app.settings.project.unwrap();
    let definition = Definition { script: "current".into(), manifest_blob: None,
        manifest: Manifest { runner_selection: true, ..Default::default() } };
    let configurations = [
        Configuration::Ready(definition.clone()), Configuration::Missing, Configuration::Invalid,
        Configuration::Ready(Definition { script: "older".into(), ..definition.clone() }),
    ];
    let runners = configurations.into_iter().enumerate().map(|(index, configuration)| AvailableRunner {
        id: factory_core::RunnerId::new(), name: format!("Online {index}"),
        configuration, checks: Default::default(), agent_ready: false,
        checkout: Checkout { project, branch: String::new(), path: PROJECT_CHECKOUT.into() },
    }).collect::<Vec<_>>();
    app.releases.overviews.insert(project, Overview { runners: runners.clone(),
        next_before: None, history: vec![], busy: false, validations: vec![], handoffs: vec![] });
    app.releases.drafts.insert(project, Draft::new(definition));
    app.releases.modal = Some(project);
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 800.))),
        events, ..Default::default()
    }, |ctx| show_dialog(ctx, app));
    for _ in 0..3 { draw(&mut app, vec![]); }
    let (_, button) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(
        egui::Id::new("test-release-runner"))).unwrap();
    draw(&mut app, crate::tests::click_events(button.center()));
    for _ in 0..3 { draw(&mut app, vec![]); }
    let output = draw(&mut app, vec![]);
    for runner in runners {
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == runner.name)),
            "Online Runner must remain selectable: {}", runner.name);
    }
}

#[test]
fn release_runner_dropdown_uses_viewport_space_and_selects_without_scrolling() {
    for scale in [1.0, 1.5, 2.0] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        ctx.set_pixels_per_point(scale);
        ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
        let definition = Definition {
            script: "test-script".into(), manifest_blob: None,
            manifest: Manifest { runner_selection: true, ..Default::default() },
        };
        let project = ProjectId::new();
        let runners = (0..30).map(|index| AvailableRunner {
            checks: Default::default(), id: factory_core::RunnerId::new(),
            name: format!("Runner {index:02}"), agent_ready: true,
            checkout: Checkout { project, branch: "main".into(), path: "/checkout".into() },
            configuration: Configuration::Ready(definition.clone()),
        }).collect::<Vec<_>>();
        let mut draft = Draft::new(definition);
        // Reuse the popup across resizing and option changes, including overflow.
        for (height, count) in [(620., 2), (900., 6), (420., 30), (900., 6), (620., 2)] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., height));
            let draw = |draft: &mut Draft, events| ctx.run(egui::RawInput {
                screen_rect: Some(screen), events, ..Default::default()
            }, |ctx| {
                compact_dialog(ctx, "runner-fixture", "Neues Release", "Release starten", |ui| {
                    ui.label("Script-Version: test-script");
                    fields(ui, draft, &runners[..count]);
                    None
                });
            });
            for _ in 0..3 { draw(&mut draft, vec![]); }
            let (id, button) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(
                egui::Id::new("test-release-runner"))).unwrap();
            draw(&mut draft, crate::tests::click_events(button.center()));
            for _ in 0..3 { draw(&mut draft, vec![]); }
            let output = draw(&mut draft, vec![]);
            let (scrolling, _) = ctx.data(|d| d.get_temp::<(bool, egui::Rect)>(
                egui::Id::new(("test-row-dropdown", id)))).unwrap();
            assert_eq!(scrolling, count == 30, "height={height}, count={count}, scale={scale}");
            let popup = ctx.memory(|m| m.area_rect(id.with("popup"))).unwrap();
            assert!(screen.contains_rect(popup), "{screen:?} {popup:?}");
            if scrolling {
                egui::Popup::close_id(&ctx, id.with("popup"));
            } else {
                let mut last = None;
                let mut visible = 0;
                for shape in output.shapes {
                    if let egui::Shape::Text(text) = shape.shape {
                        if runners[..count].iter().any(|r| r.name == text.galley.job.text) {
                            let rect = text.galley.rect.translate(text.pos.to_vec2());
                            if popup.contains_rect(rect) {
                                assert!(shape.clip_rect.contains_rect(rect), "{rect:?}");
                                last = Some(rect);
                                visible += 1;
                            }
                        }
                    }
                }
                assert_eq!(visible, count, "Every runner must fit without scrolling");
                let last = last.expect("Runner rows must be visible");
                // The row owns its tooltip: show the name once in the row
                // and exactly once more in the tooltip, never twice there.
                // A selected runner also appears in the closed selector.
                let mut hovered = draw(&mut draft, vec![egui::Event::PointerMoved(last.center())]);
                for _ in 0..8 {
                    hovered = draw(&mut draft, vec![]);
                }
                fn count_text(shape: &egui::Shape, expected: &str) -> usize {
                    match shape {
                        egui::Shape::Text(text) => usize::from(text.galley.job.text == expected),
                        egui::Shape::Vec(shapes) => shapes.iter().map(|s| count_text(s, expected)).sum(),
                        _ => 0,
                    }
                }
                let name = &runners[count - 1].name;
                assert_eq!(hovered.shapes.iter().map(|s| count_text(&s.shape, name)).sum::<usize>(),
                    2 + usize::from(draft.runner == Some(runners[count - 1].id)),
                    "Runner row must have exactly one tooltip: {name}, scale={scale}");
                draw(&mut draft, crate::tests::click_events(last.center()));
                assert_eq!(draft.runner, Some(runners[count - 1].id));
                assert!(!egui::Popup::is_id_open(&ctx, id.with("popup")));
            }
        }
    }
}

#[test]
fn confirmation_is_compact_in_small_and_large_windows_on_first_frame() {
    for size in [egui::vec2(420., 310.), egui::vec2(1440., 900.)] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ctx| {
                compact_dialog(ctx, "fixture", "Neues Release", "Release starten", |ui| {
                    ui.label(
                        "Das Release-Script wird sofort ausgeführt. Möchtest du fortfahren?",
                    );
                    None
                });
            },
        );
        let (rect, gap) = ctx.data_mut(|d| {
            (
                d.get_temp::<egui::Rect>(egui::Id::new("test-release-dialog-rect"))
                    .unwrap(),
                d.get_temp::<f32>(egui::Id::new("test-release-dialog-gap"))
                    .unwrap(),
            )
        });
        assert!(
            rect.width() <= size.x - 60.0 && rect.width() <= 490.0,
            "{rect:?}"
        );
        assert!(rect.height() < 210.0, "{rect:?}");
        assert!((10.0..45.0).contains(&gap), "{gap}");
    }
}
