fn fixture() -> App {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    app.settings.page = Page::Synchronization;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.server_capabilities.push(wire::REPAIR_CAPABILITY.into());
    s.questions.clear();
    s.project_sync.insert(project, wire::State { head: Some("a".repeat(40)), revision: 7, ..Default::default() });
    s.runners[0].capabilities.push(wire::REPAIR_CAPABILITY.into());
    s.runners[0].project_sync_status.insert(project, wire::ProjectStatus {
        applied: Some("a".repeat(40)), confirmed: true, ..Default::default()
    });
    app
}

#[test]
fn validation_and_repairs_do_not_change_checkout_navigation_or_factory_reference() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    for phase in ["queued","running","failed","script_error","interrupted","succeeded"] {
        for repair in ["pending","accepted","failed","succeeded",""] {
            let activity=&mut Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integration;
            *activity=wire::IntegrationActivity {waiting:7,working:true,blocked:true,
                check:Some(wire::IntegrationCheck {integration:380,state:phase.into(),exit_code:Some(1),
                    repair_command:Some(CommandId::new()),repair_role:Some("merger".into()),repair_state:Some(repair.into())})};
            assert_eq!(summary(&app),Status::Current,"{phase}/{repair}");
            assert!(matches!(rail_indicator(&app),design::RowIndicator::Status(
                egui_phosphor::regular::CHECK_CIRCLE,color,_) if color==GREEN),"{phase}/{repair}");
            for size in [egui::vec2(820.0,720.0),egui::vec2(1440.0,1000.0)] {
                let output=frame(&mut app,size,vec![]);
                let menu=app.backend.context().data(|d|d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-project-navigation",Page::Synchronization)))).unwrap();
                assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(text)
                    if menu.contains(text.pos) && text.galley.job.text==egui_phosphor::regular::CHECK_CIRCLE
                        && text.fallback_color==GREEN)),"{phase}/{repair}");
                let (tile,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
                    egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
                assert_eq!(color,GREEN,"{phase}/{repair}");
                assert!(!shows(&output,crate::tr!("Git-Projektabgleich läuft")));
                assert!(!shows(&output,crate::tr!("Projektprüfung läuft")));
                assert!(!shows(&output,crate::tr!("Projektprüfung fehlgeschlagen")));
                assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(text)
                    if tile.contains(text.pos) && text.galley.job.text==egui_phosphor::regular::GEAR_SIX)));
            }
        }
    }
    // The Integrator still provides access to validation and its log.
    let button=app.backend.context().data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-header-integrator"))).unwrap();
    frame(&mut app,egui::vec2(820.0,720.0),crate::tests::click_events(button.center()));
    assert!(app.active_tab>0);
    assert!(app.tabs[app.active_tab-1].merger);
    assert_eq!(app.tabs[app.active_tab-1].project,project);
    assert_eq!(app.backend.context().data(|d| d.get_temp::<(ProjectId, u64)>(egui::Id::new("validation-log-project"))),
        Some((project, 380)));
}

#[test]
fn integrator_questions_and_checks_do_not_override_status_view_checkout_receipts() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
    let mut view=wire::StatusView {
        copies:None,
        boot_id:snapshot.boot_id,state:snapshot.project_sync.get(&project).cloned(),
        runners:snapshot.runners.clone(),runner_checkouts:vec![],requires_input:true,comparison:None,
    };
    app.sync_status.scope=scope(&app);
    for (phase,repair) in [("queued",None),("running",None),("failed",Some("accepted")),
        ("failed",Some("pending")),("failed",Some("failed"))] {
        view.state.as_mut().unwrap().integration.check=Some(wire::IntegrationCheck {
            integration:380,state:phase.into(),exit_code:Some(1),
            repair_command:None,repair_role:None,repair_state:repair.map(str::to_owned),
        });
        receive_status(&mut app,project,0,Some(view.clone()));
        assert_eq!(summary(&app),Status::Current,"{phase}/{repair:?}");
        assert_eq!(integrator_status(&app,project),
            Some((crate::tr!("Eingabe erforderlich"),crate::app::PURPLE)));
        view.runners[0].project_sync_status.get_mut(&project).unwrap().syncing=true;
        receive_status(&mut app,project,0,Some(view.clone()));
        assert_eq!(summary(&app),Status::Syncing);
        view.runners[0].project_sync_status.get_mut(&project).unwrap().syncing=false;
        let runner=view.runners[0].id.to_string();
        view.state.as_mut().unwrap().blocked.insert(runner,"Git fetch failed".into());
        receive_status(&mut app,project,0,Some(view.clone()));
        assert_eq!(summary(&app),Status::Retrying);
        view.state.as_mut().unwrap().blocked.clear();
    }
}

#[test]
fn pending_local_checkout_keeps_navigation_status_without_the_top_warning() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    register_test_copy(&mut app,project);
    app.local_copy_status.insert(project,wire::TargetReport {auto_submit_at_ms:None,
        name:"Desktop".into(),path:"/checkout".into(),commit:Some("b".repeat(40)),
        phase:wire::TargetPhase::LocalChanges,
    });
    assert_eq!(summary(&app),Status::LocalChanges);
    for size in [egui::vec2(820.0,720.0),egui::vec2(1440.0,1000.0)] {
        for page in [Page::Tasks,Page::Synchronization] {
            app.set_page(page);
            app.query="kein Treffer".into();
            let output=frame(&mut app,size,vec![]);
            assert!(!shows(&output,crate::tr!("Abnahme bezieht sich auf den Factory-Stand, nicht auf die lokale Kopie.")));
            let menu=app.backend.context().data(|d|d.get_temp::<egui::Rect>(
                egui::Id::new(("test-project-navigation",Page::Synchronization)))).unwrap();
            assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                if t.galley.job.text==crate::tr!("Lokale Kopie nicht synchron") && menu.contains(t.pos))));
            assert!(!shows(&output,crate::tr!("Lokale Kopie nicht synchron")));
            assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                if t.galley.job.text==egui_phosphor::regular::BOX_ARROW_UP && menu.contains(t.pos))));
        }
    }
    app.local_copy_status.get_mut(&project).unwrap().commit=Some("a".repeat(40));
    assert_eq!(summary(&app),Status::LocalChanges);
    app.local_copy_status.get_mut(&project).unwrap().phase=wire::TargetPhase::Current;
    assert_eq!(summary(&app),Status::Current);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap()
        .local_targets=wire::LocalTargetActivity {waiting:1,local_changes:true,..Default::default()};
    assert_eq!(summary(&app),Status::Current,"A stale aggregate is not an additional checkout");
}

fn register_test_copy(app:&mut App,project:ProjectId) {
    app.backend.desktop_id=Some(RequestId::new());
    app.settings.local_copies.push(crate::persistence::LocalCopy {
        server:app.server.clone(),project,path:"/checkout".into(),import_existing:false,
    });
}

fn frame(app: &mut App, size: egui::Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
    app.backend.context().clone().run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx))
}

fn occurrences(output: &egui::FullOutput, label: &str) -> usize {
    let mut text = vec![];
    for shape in &output.shapes {
        crate::tests::shape_text(&shape.shape, &mut text);
    }
    text.iter().filter(|line| *line == label).count()
}

fn shows(output: &egui::FullOutput, label: &str) -> bool {
    occurrences(output, label) > 0
}

fn all_button(app: &App) -> (egui::Rect, bool) {
    app.backend.context().data(|d| d.get_temp(egui::Id::new("test-sync-repair-all"))).unwrap()
}

#[test]
fn personal_header_requires_a_matching_checkout_and_confirmed_factory_commit() {
    use crate::connection_info::SyncBar;
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    app.settings.local_copies.push(crate::persistence::LocalCopy {
        import_existing: false,
        server:format!("{}/", app.server.trim_end_matches('/')),project,path:"/checkout".into(),
    });
    assert_eq!(personal_status(&app, project).0, SyncBar::Technical);
    let head=app.snapshot.as_ref().unwrap().project_sync[&project].head.clone();
    app.header_presence = Some(crate::connection_info::HeaderPresence {
        connected_desktops:None,
        activity: None,
        work: None,
        runners: vec![],
        projects: Some([(project, wire::HeaderProject { head: head.clone(), ..Default::default() })].into()),
    });
    let report=wire::TargetReport {auto_submit_at_ms:None,
        name:"Local".into(),path:"/checkout".into(),commit:head,phase:wire::TargetPhase::Current,
    };
    app.local_copy_status.insert(project,report.clone());
    assert_eq!(personal_status(&app, project).0, SyncBar::Current);
    assert_eq!(personal_status(&app, ProjectId::new()).0, SyncBar::Unknown);
    for (phase,expected) in [(wire::TargetPhase::LocalChanges,SyncBar::Action),
        (wire::TargetPhase::Syncing,SyncBar::Syncing),(wire::TargetPhase::Unavailable,SyncBar::Failed)] {
        app.local_copy_status.get_mut(&project).unwrap().phase=phase;
        assert_eq!(personal_status(&app, project).0,expected);
    }
    app.local_copy_status.insert(project,wire::TargetReport {path:"/stale".into(),..report.clone()});
    assert_eq!(personal_status(&app, project).0, SyncBar::Technical);
    app.local_copy_status.insert(project,wire::TargetReport {commit:Some("f".repeat(40)),..report});
    assert_eq!(personal_status(&app, project).0, SyncBar::Technical);
}

#[test]
fn project_sync_status_requires_receipts_and_prioritizes_live_recovery_over_old_errors() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    assert_eq!(summary(&app), Status::Current);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.insert(ProjectId::new(),
        wire::State { conflict: vec!["b".repeat(40)], ..Default::default() });
    assert_eq!(summary(&app), Status::Current, "Other projects must not change this project's menu status");
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap().confirmed = false;
    assert_eq!(summary(&app), Status::Unknown, "A matching observed tip is not a checkout receipt");
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap().syncing = true;
    assert_eq!(summary(&app), Status::Syncing);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "conflict".into());
    assert_eq!(summary(&app), Status::Syncing);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap().syncing=false;
    assert_eq!(summary(&app), Status::Retrying);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().blocked.clear();
    app.online = false;
    assert_eq!(summary(&app), Status::Offline);
}

#[test]
fn sync_view_precedes_agents_and_repairs_all_in_one_request_without_render_side_effects() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner = s.runners[0].id;
        s.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "Lokaler Git-Konflikt".into());
        let mut other = s.runners[0].clone();
        other.id = RunnerId::new();
        other.name = "Ein deutlich längerer Runnername für dieselbe Listenbreite".into();
        other.connection = ConnectionState::Unreachable;
        other.project_sync_status.clear();
        let other_id = other.id;
        s.runners.push(other);
        for _ in 0..3 { frame(&mut app, size, vec![]); }
        assert!(app.settings.pending.is_empty(), "Rendering must not authorize overwrites");
        let ctx = app.backend.context();
        let nav = |page| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", page)))).unwrap();
        assert!(nav(Page::ProjectActivity).top() > nav(Page::Synchronization).bottom());
        let bounds = |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-runner-row", id)))).unwrap();
        assert!((bounds(runner).width() - bounds(other_id).width()).abs() < 1.0);
        let (button, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-sync-repair-all"))).unwrap();
        assert!(enabled && egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(button));
        let loading = frame(&mut app, size, crate::tests::click_events(button.center()));
        let [write] = app.settings.pending.as_slice() else { panic!("Expected exactly one repair request"); };
        assert_eq!(write.path, format!("/v1/projects/{project}/sync-repair"));
        assert_eq!(write.body["revision"], 7);
        let ids: Vec<RunnerId> = serde_json::from_value(write.body["runners"].clone()).unwrap();
        assert!(ids.contains(&runner) && !ids.contains(&other_id),"Offline runners are not repair targets");
        assert!(shows(&loading, Progress::Submitting.reason()));
        let (blocked_button, enabled) = all_button(&app);
        assert!(!enabled);
        assert_eq!(blocked_button, egui::Rect::NOTHING);
        assert_eq!(occurrences(&frame(&mut app, size, vec![]), Progress::Submitting.reason()), 1,
            "Only the progress message remains; unavailable actions are hidden");
        assert_eq!(app.settings.pending.len(), 1, "Do not duplicate an in-flight bulk repair");
    }
}

#[test]
fn offline_runner_waits_for_runner_initiated_connection_without_connect_action() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
        for pending in [false, true] {
            let mut app = fixture();
            let project = app.settings.project.unwrap();
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            let runner = snapshot.runners[0].id;
            snapshot.runners[0].connection = ConnectionState::Unreachable;
            if pending {
                snapshot.project_sync.get_mut(&project).unwrap().repairs
                    .insert(runner.to_string(), RequestId::new());
            }
            for _ in 0..3 {
                let output = frame(&mut app, size, vec![]);
                assert!(shows(&output, Status::Offline.runner_label()));
                assert!(!shows(&output, "Runner verbinden"));
                assert!(!shows(&output, "Connect runner"));
            }
            assert_eq!(app.page(), Page::Synchronization);
            assert!(app.settings.pending.is_empty(), "Waiting for a runner must not send requests");
        }
    }
}

#[test]
fn single_runner_action_is_scoped_and_sync_view_requires_factory_connection() {
    let size = egui::vec2(1100.0, 760.0);
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = s.runners[0].id;
    s.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "Sync blocked".into());
    for _ in 0..3 { frame(&mut app, size, vec![]); }
    let (button, enabled) = app.backend.context().data(|d| d.get_temp::<(egui::Rect, bool)>(
        egui::Id::new(("test-sync-repair-runner", runner)))).unwrap();
    assert!(enabled);
    let loading = frame(&mut app, size, crate::tests::click_events(button.center()));
    assert_eq!(app.settings.pending[0].body["runners"], serde_json::json!([runner]));
    assert!(shows(&loading, Progress::Submitting.reason()));
    let (_, enabled) = app.backend.context().data(|d| d.get_temp::<(egui::Rect, bool)>(
        egui::Id::new(("test-sync-repair-runner", runner)))).unwrap();
    assert!(!enabled && !all_button(&app).1);
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Err("network gone".into())));
    app.receive();
    assert!(!app.online);
    assert_eq!(app.page(), Page::Tasks);
    frame(&mut app, size, vec![]);
    assert!(app.snapshot.as_ref().unwrap().project_sync.contains_key(&project));

    app.online = true;
    for _ in 0..3 { frame(&mut app, size, vec![]); }
    let nav: egui::Rect = app.backend.context().data(|d| d.get_temp(
        egui::Id::new(("test-project-navigation", Page::Synchronization)))).unwrap();
    frame(&mut app, size, crate::tests::click_events(nav.center()));
    assert_eq!(app.page(), Page::Synchronization);
}

#[test]
fn loading_follows_the_receipt_and_runner_activity_without_waiting_for_offline_runners() {
    use crate::backend::Event;
    let size = egui::vec2(1100.0, 760.0);
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = snapshot.runners[0].id;
    let mut other = snapshot.runners[0].clone();
    other.id = RunnerId::new();
    other.connection = ConnectionState::Unreachable;
    let offline = other.id;
    snapshot.runners.push(other);
    let stale = snapshot.clone();

    request(&mut app, project, 7, vec![runner, offline], None);
    let write = &app.settings.pending[0];
    let id = write.id;
    let job: RequestId = serde_json::from_value(write.body["request_id"].clone()).unwrap();
    let mut queued = stale.project_sync[&project].clone();
    queued.revision += 1;
    queued.repairs = [(runner.to_string(), job), (offline.to_string(), job)].into();
    app.backend.emit_for_test(Event::Request(id, Ok(serde_json::json!(&queued))));
    app.backend.emit_for_test(Event::Snapshot(Ok(stale)));
    app.receive();
    assert!(app.settings.pending.is_empty());
    let output = frame(&mut app, size, vec![]);
    assert!(shows(&output, &crate::tr!("Runner: {running} in Arbeit · {waiting} warten auf Start", running = 0, waiting = 1)));
    assert!(!all_button(&app).1);

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0].project_sync_status.get_mut(&project).unwrap().syncing = true;
    let output = frame(&mut app, size, vec![]);
    assert!(shows(&output, &crate::tr!("Runner: {running} in Arbeit · {waiting} warten auf Start", running = 1, waiting = 0)));
    assert!(!all_button(&app).1);

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0].project_sync_status.get_mut(&project).unwrap().syncing = false;
    let state = snapshot.project_sync.get_mut(&project).unwrap();
    state.revision += 1;
    state.blocked.insert(runner.to_string(), "Check the runner's file permissions".into());
    let output = frame(&mut app, size, vec![]);
    assert!(!shows(&output, Progress::Runners { running: 1, waiting: 0 }.reason()));
    assert!(shows(&output, crate::tr!("Reparatur bleibt eingereiht und wird automatisch erneut versucht.")));

    let state = Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
    state.revision += 1;
    state.repairs.remove(&runner.to_string());
    state.blocked.clear();
    let output = frame(&mut app, size, vec![]);
    assert_eq!(summary(&app), Status::Current);
    assert!(!shows(&output, crate::tr!("Reparatur gespeichert. Der Runner führt sie nach der Wiederverbindung aus.")));

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut unrelated = snapshot.runners[0].clone();
    unrelated.id = RunnerId::new();
    unrelated.project_sync_status.clear();
    snapshot.runners.push(unrelated);
    frame(&mut app, size, vec![]);
    assert!(all_button(&app).1, "A repair queued for an offline runner must not lock other repairs");
}

#[test]
fn uncertain_delivery_keeps_loading_but_a_definitive_error_unlocks_the_view() {
    use crate::backend::Event;
    let size = egui::vec2(1100.0, 760.0);
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = snapshot.runners[0].id;
    snapshot.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "Conflict".into());
    request(&mut app, project, 7, vec![runner], None);
    let id = app.settings.pending[0].id;
    app.backend.emit_for_test(Event::Request(id, Err(Failure { message: "timeout".into(), uncertain: true })));
    app.receive();
    let output = frame(&mut app, size, vec![]);
    assert!(shows(&output, Progress::Reconciling.reason()));
    assert!(!all_button(&app).1);

    app.backend.emit_for_test(Event::Request(id, Err(Failure { message: "HTTP 409".into(), uncertain: false })));
    app.receive();
    assert!(app.notices.iter().any(|toast| toast.2 == ToastKind::Error));
    let output = frame(&mut app, size, vec![]);
    assert!(!shows(&output, "HTTP 409"));
    assert!(all_button(&app).1);
}

#[test]
fn old_runners_hide_unavailable_repairs_without_sending_unsafe_fallbacks() {
    let size = egui::vec2(1100.0, 760.0);
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = s.runners[0].id;
    s.runners[0].capabilities.clear();
    s.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "conflict".into());
    for _ in 0..3 { frame(&mut app, size, vec![]); }
    let ctx = app.backend.context().clone();
    let (button, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(
        egui::Id::new(("test-sync-repair-runner", runner)))).unwrap();
    assert!(!enabled);
    assert_eq!(button,egui::Rect::NOTHING);
    let output=frame(&mut app,size,vec![]);
    assert!(!shows(&output,crate::tr!("Factory-Stand übernehmen")));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn sync_menu_stays_green_in_intents_and_sync_with_offline_runner_history() {
    assert_eq!(Status::Offline.runner_label(),crate::tr!("Offline"));
    assert_eq!(Status::Offline.color(), MUTED);
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let offline = RunnerId::new();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
    let mut state = snapshot.project_sync.remove(&project).unwrap();
    state.blocked.insert(offline.to_string(), "Earlier Git attempt".into());
    state.observed.insert(format!("{offline}/cache"),"b".repeat(40));
    state.repairs.insert(offline.to_string(), RequestId::new());
    let mut view = wire::StatusView { copies:None, boot_id: snapshot.boot_id, state: Some(state), runners: snapshot.runners.clone(), runner_checkouts:vec![], requires_input: false, comparison: None };
    for runner in &mut snapshot.runners { runner.project_sync_status.clear(); }
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert!(rows(&app, project).iter().any(|r|
        r.id == offline && r.pending && r.status == Status::Offline));
    assert_eq!(rows(&app,project).iter().find(|r|r.id==offline).unwrap().applied,Some("b".repeat(40)));

    for (page, filter) in [(Page::Tasks, 0), (Page::Tasks, 2), (Page::Synchronization, 0)] {
        app.set_page(page);
        app.task_filter = filter;
        let output = frame(&mut app, egui::vec2(1440.0, 1000.0), vec![]);
        if page == Page::Synchronization {
            assert!(shows(&output,crate::tr!("Offline")));
            assert!(!shows(&output,"Earlier Git attempt"));
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.job.text == egui_phosphor::regular::CLOUD_SLASH
                    && t.fallback_color == MUTED)));
        }
        let menu = app.backend.context().data(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("test-project-navigation", Page::Synchronization)))).unwrap();
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.job.text == egui_phosphor::regular::CHECK_CIRCLE && t.fallback_color == GREEN
                && menu.contains(t.pos))), "{page:?}, filter {filter}");
    }

    view.runners[0].project_sync_status.get_mut(&project).unwrap().confirmed = false;
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Unknown, "Online runners need a current receipt");
    view.requires_input = true;
    view.state.as_mut().unwrap().integration.working = true;
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Unknown, "Merger input must not override checkout status");
    view.requires_input = false;
    view.state.as_mut().unwrap().integration.working = false;
    view.runners.clear();
    view.state.as_mut().unwrap().head = None;
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(summary(&app), Status::Unknown, "A missing Factory head is not green");
}

#[test]
fn menu_uses_check_clock_warning_and_upload_for_the_actual_project_status() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let ctx = app.backend.context().clone();
    let draw = |app: &App, time| {
        let output = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert_eq!(navigation(ui, app, false).rect.height(), design::LIST_ROW_HEIGHT);
            });
        });
        assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.job.text == summary(app).label())));
        output
    };
    let contains = |output: &egui::FullOutput, icon: &str, color| output.shapes.iter().any(|s|
        matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == icon && t.fallback_color == color));
    assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CHECK_CIRCLE, GREEN));
    let warning = egui_phosphor::regular::WARNING_CIRCLE;
    register_test_copy(&mut app,project);
    app.local_copy_status.insert(project, wire::TargetReport {auto_submit_at_ms:None,
        name: "Desktop".into(), path: "/checkout".into(), commit: Some("b".repeat(40)),
        phase: wire::TargetPhase::LocalChanges,
    });
    assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::BOX_ARROW_UP, AMBER));
    app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Unavailable;
    assert!(contains(&draw(&app, 0.0), warning, RED));
    app.local_copy_status.remove(&project);
    app.settings.local_copies.clear();

    let targets = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets;
    *targets = wire::LocalTargetActivity {waiting: 1, ..Default::default()};
    assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CHECK_CIRCLE, GREEN));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets = Default::default();
    assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CHECK_CIRCLE, GREEN));

    let targets = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets;
    *targets = wire::LocalTargetActivity {waiting: 1, local_changes: true, ..Default::default()};
    assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CHECK_CIRCLE, GREEN));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets.blocked = true;
    assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CHECK_CIRCLE, GREEN));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets = Default::default();

    let evidence = Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap();
    evidence.confirmed = false;
    evidence.syncing = true;
    let first = draw(&app, 0.0);
    assert!(contains(&first, egui_phosphor::regular::GEAR_SIX, BLUE));
    assert!(!contains(&first, egui_phosphor::regular::CLOCK, crate::app::PURPLE));
    let angle = |output: &egui::FullOutput| output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::GEAR_SIX => Some(t.angle),
        _ => None,
    });
    app.factory_flow.motion = true;
    let earlier = angle(&draw(&app, 0.2)).unwrap();
    assert!(angle(&draw(&app, 0.4)).unwrap() > earlier);
    app.factory_flow.motion = false;
    assert_eq!(angle(&draw(&app, 0.5)), Some(0.0));
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "conflict".into());
    assert_eq!(summary(&app),Status::Syncing,"Live automatic work takes priority over an old retry diagnostic");
    assert!(!contains(&draw(&app, 0.6), egui_phosphor::regular::WARNING, RED));
}

#[test]
fn sync_conflict_remains_an_error_while_unrelated_integration_work_runs() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
    let mut state = snapshot.project_sync.remove(&project).unwrap();
    state.conflict.push("b".repeat(40));
    state.integration.blocked = true;
    let mut view = wire::StatusView {
        copies:None,
        boot_id: snapshot.boot_id, state: Some(state), runners: snapshot.runners.clone(),
        runner_checkouts:vec![], requires_input: false, comparison: None,
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(summary(&app), Status::Retrying);
    for (phase, repair) in [("running", None), ("failed", Some("accepted"))] {
        view.state.as_mut().unwrap().integration.check = Some(wire::IntegrationCheck {
            integration: 1143, state: phase.into(), exit_code: None,
            repair_command: None, repair_role: None, repair_state: repair.map(str::to_owned),
        });
        receive_status(&mut app, project, 0, Some(view.clone()));
        assert_eq!(summary(&app), Status::Retrying);
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| { navigation(ui, &app, false); });
        });
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.job.text == egui_phosphor::regular::WARNING_CIRCLE && t.fallback_color == RED)));
    }
    view.requires_input = true;
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(summary(&app), Status::Retrying);
}

#[test]
fn user_blockers_take_priority_but_automatic_retries_do_not_hide_sync() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    register_test_copy(&mut app,project);
    app.local_copy_status.insert(project, wire::TargetReport {auto_submit_at_ms:None,
        name: "Desktop".into(), path: "/checkout".into(), commit: Some("b".repeat(40)),
        phase: wire::TargetPhase::LocalChanges,
    });
    assert_eq!(summary(&app), Status::LocalChanges);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integration.waiting = 1;
    assert_eq!(summary(&app), Status::LocalChanges);
    let state = Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
    state.integration.working = true;
    assert_eq!(summary(&app), Status::LocalChanges);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integration.blocked = true;
    assert_eq!(summary(&app), Status::LocalChanges);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets.blocked = true;
    assert_eq!(summary(&app), Status::LocalChanges, "Aggregates must not override the visible copy");
    assert_eq!(Status::Retrying.color(), RED);
    assert_eq!(Status::Syncing.color(), BLUE);
    assert_eq!(Status::LocalChanges.icon(), egui_phosphor::regular::BOX_ARROW_UP);
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.project_sync.get_mut(&project).unwrap().local_targets.blocked = false;
    snapshot.project_sync.get_mut(&project).unwrap().integration = Default::default();
    snapshot.runners[0].project_sync_status.get_mut(&project).unwrap().confirmed = false;
    assert_eq!(summary(&app), Status::LocalChanges, "A pending upload is more informative than a missing runner receipt");
    app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Current;
    assert_eq!(summary(&app), Status::Unknown);
}

#[test]
fn waiting_integration_is_not_sync_work_but_runner_errors_are_red() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.extend([
        wire::INTEGRATION_CAPABILITY.into(),wire::FACTORY_MERGER_CAPABILITY.into(),wire::MAIN_DELIVERY_CAPABILITY.into()]);
    snapshot.project_sync.get_mut(&project).unwrap().integration=
        wire::IntegrationActivity {waiting:1,working:false,blocked:true,..Default::default()};
    let output=frame(&mut app,egui::vec2(1100.0,760.0),vec![]);
    let (_,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
        egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
    assert_eq!(color,GREEN);
    assert!(!shows(&output,crate::tr!("Wartet auf Integration")));
    assert_eq!(Status::Retrying.color(),RED);
    assert_eq!(Status::Queued.color(),BLUE);
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner=snapshot.runners[0].id;
    snapshot.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(),"Earlier Git attempt".into());
    assert_eq!(rows(&app,project)[0].status,Status::Retrying);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection=ConnectionState::Unreachable;
    assert_eq!(rows(&app,project)[0].status,Status::Offline);
}

#[test]
fn queued_repair_does_not_claim_running_sync_work() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner=snapshot.runners[0].id;
    snapshot.project_sync.get_mut(&project).unwrap().repairs.insert(runner.to_string(),RequestId::new());
    assert_eq!(summary(&app),Status::Queued);
    assert!(!progress(&app,project,&rows(&app,project)).unwrap().working());
    assert!(!Progress::Reconciling.working());
    assert_eq!(Progress::Runners {running:0,waiting:1}.reason(),crate::tr!("Warte auf Runner-Start für Sync-Reparatur."));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap().syncing=true;
    assert_eq!(summary(&app),Status::Syncing);
    assert!(progress(&app,project,&rows(&app,project)).unwrap().working());
}
