use super::*;
use crate::app::RED;
use std::sync::Arc;

#[test]
fn runner_checkout_and_registration_render_once_with_errors_and_both_actions() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
    let runner = snapshot.runners[0].id;
    let name = snapshot.runners[0].name.clone();
    let mut state = snapshot.project_sync[&project].clone();
    state.blocked.insert(runner.to_string(), "cache repair failed".into());
    let view = wire::StatusView {
        copies:None,
        boot_id: snapshot.boot_id, state: Some(state), runners: snapshot.runners.clone(),
        requires_input: false, comparison: None,
        runner_checkouts: vec![wire::RunnerCheckout {
            project, runner, seen_ms: 0, request: None, error: Some("index.lock already exists".into()),repair_command:None,
            report: wire::TargetReport {
                name: "Old checkout name".into(), path: "/runner/project".into(), commit: Some("b".repeat(40)),
                phase: wire::TargetPhase::Unavailable, auto_submit_at_ms: None,
            },
        }],
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app,project,0,Some(view));
    assert_eq!(rows(&app,project).iter().filter(|row|row.id==runner).count(),1);
    let output = frame(&mut app,egui::vec2(1440.0,1200.0),vec![]);
    let heading = app.backend.context().data(|d|d.get_temp::<egui::Rect>(
        egui::Id::new(("test-sync-heading",crate::tr!("Runner"))))).unwrap();
    assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape,egui::Shape::Text(text)
        if text.pos.y > heading.bottom() && text.galley.job.text==name)).count(),1);
    assert!(shows(&output,"index.lock already exists"));
    assert!(shows(&output,"cache repair failed"));
    assert!(shows(&output,crate::tr!("Übernahme erneut versuchen")));
    assert!(shows(&output,crate::tr!("Factory-Stand übernehmen")));
    assert!(!shows(&output,"Old checkout name"));
}

#[test]
fn local_changes_are_named_even_when_commit_differs_from_factory() {
    assert_eq!(target_label(wire::TargetPhase::LocalChanges,false,true),
        crate::tr!("Lokale Änderungen vorhanden"));
    assert_eq!(local_countdown(301_000,1_000),crate::tr!(
        "Lokale Änderungen – automatische Übernahme in {}, sofern keine weiteren Änderungen erfolgen.", "5:00"));
}

#[test]
fn runner_checkout_states_render_takeover_only_for_pending_local_work() {
    for (phase, pending, connected, error, expected) in [
        (wire::TargetPhase::Current, false, true, None, Status::Current),
        (wire::TargetPhase::LocalChanges, false, true, None, Status::AutoSubmit),
        (wire::TargetPhase::LocalChanges, true, true, None, Status::Queued),
        (wire::TargetPhase::Syncing, true, true, None, Status::Syncing),
        (wire::TargetPhase::Waiting, false, true, None, Status::CheckoutWaiting),
        (wire::TargetPhase::LocalChanges, true, false, None, Status::Offline),
        (wire::TargetPhase::Unavailable, false, true, Some("fatal: index.lock"), Status::Retrying),
        (wire::TargetPhase::Unavailable, false, false, Some("fatal: offline old error"), Status::Offline),
    ] {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
        let runner = snapshot.runners[0].id;
        snapshot.runners[0].connection = if connected { ConnectionState::Online } else { ConnectionState::Unreachable };
        let head = snapshot.project_sync[&project].head.clone();
        let checkout = wire::RunnerCheckout {
            project, runner, seen_ms: 0, request: pending.then(RequestId::new),
            error: error.map(str::to_owned),repair_command:None,
            report: wire::TargetReport { name: "Runner checkout".into(), path: "/runner/project".into(),
                commit: head, phase,
                auto_submit_at_ms: (phase == wire::TargetPhase::LocalChanges)
                    .then(|| crate::overview::now_ms() + 300_000) },
        };
        let available = connected && checkout_takeover_available(&checkout);
        let reason = checkout_wait_reason(&checkout, connected, Some("head"));
        let view = wire::StatusView {
            copies:None,
            boot_id: snapshot.boot_id, state: snapshot.project_sync.get(&project).cloned(),
            runners: snapshot.runners.clone(), runner_checkouts: vec![checkout],
            requires_input: false, comparison: None,
        };
        app.sync_status.scope = scope(&app);
        receive_status(&mut app, project, 0, Some(view));
        let row = rows(&app, project).into_iter().find(|row|row.id == runner).unwrap();
        assert_eq!(row.status, expected, "{phase:?}, pending={pending}");
        let output = frame(&mut app, egui::vec2(1440.0,1200.0), vec![]);
        let (button, enabled) = app.backend.context().data(|d| d.get_temp::<(egui::Rect,bool)>(
            egui::Id::new(("test-runner-checkout-integrate",runner)))).unwrap_or((egui::Rect::NOTHING,false));
        assert_eq!(enabled, available);
        assert_eq!(button == egui::Rect::NOTHING, !available);
        if connected {
            if let Some(reason) = reason { assert_detail_text(&output, reason); }
            if let Some(error) = error { assert_detail_text(&output, error); }
        } else {
            if let Some(error)=error {assert!(!shows(&output,error));}
            assert!(shows(&output,crate::tr!("Offline")));
            assert_eq!(row.status.color(),MUTED);
        }
        if phase == wire::TargetPhase::LocalChanges && connected && !pending {
            assert_eq!(row.status.color(), BLUE);
            assert!(shows(&output,crate::tr!("Jetzt direkt übernehmen")));
            assert!(shows(&output, &local_countdown(crate::overview::now_ms()+300_000,crate::overview::now_ms())));
        }
        assert!(!shows(&output,crate::tr!("Jetzt integrieren")));
    }
}

#[test]
fn online_remote_runner_checkout_action_does_not_depend_on_a_local_runner() {
    for size in [egui::vec2(820.0,720.0),egui::vec2(1440.0,1000.0)] {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        let runner=RunnerId::new();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
        let mut remote=snapshot.runners[0].clone();
        remote.id=runner;
        remote.name="Remote Runner".into();
        remote.connection=ConnectionState::Online;
        let view=wire::StatusView {copies:None,boot_id:snapshot.boot_id,state:snapshot.project_sync.get(&project).cloned(),
            runners:vec![remote],requires_input:false,comparison:None,runner_checkouts:vec![wire::RunnerCheckout {
                project,runner,seen_ms:0,request:None,error:None,repair_command:None,
                report:wire::TargetReport {name:"Remote Runner".into(),path:"/runner/project".into(),commit:Some("b".repeat(40)),
                    phase:wire::TargetPhase::LocalChanges,auto_submit_at_ms:Some(crate::overview::now_ms()+300_000)},
            }]};
        app.sync_status.scope=scope(&app);
        receive_status(&mut app,project,0,Some(view));
        frame(&mut app,size,vec![]);
        let (button,enabled)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,bool)>(
            egui::Id::new(("test-runner-checkout-integrate",runner)))).unwrap();
        assert!(enabled);
        let output=frame(&mut app,size,crate::tests::click_events(button.center()));
        let pending=app.settings.pending.last().unwrap().clone();
        assert_eq!(pending.path,format!("/v1/projects/{project}/runner-checkouts/{runner}/integrate"));
        assert_eq!(pending.method,"POST");
        assert!(pending.body.get("request_id").is_some());
        assert_detail_text(&output, crate::tr!("Die Übernahme wird an die Factory übermittelt."));
        assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));
        frame(&mut app,size,crate::tests::click_events(button.center()));
        assert_eq!(app.settings.pending.len(),1,"Repeated clicks must not enqueue duplicate takeovers");

        app.in_flight.remove(&pending.id);
        let output=frame(&mut app,size,vec![]);
        assert_detail_text(&output, crate::tr!("Die gespeicherte Übernahme wartet auf die Verbindung zur Factory."));
        assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));

        // A definite rejection removes the outbox entry; the original action is available again.
        write_response(&mut app,pending.id,Some(project),&Err(Failure {
            message:"request rejected".into(),uncertain:false,
        }));
        app.settings.pending.retain(|write|write.id!=pending.id);
        let output=frame(&mut app,size,vec![]);
        assert!(shows(&output, crate::tr!("Jetzt direkt übernehmen")));
        frame(&mut app,size,crate::tests::click_events(button.center()));
        let pending=app.settings.pending.last().unwrap().clone();
        let old_read=app.sync_status.request;
        let stale=app.sync_status.view.clone().unwrap();
        write_response(&mut app,pending.id,Some(project),&Ok(serde_json::Value::Null));
        app.settings.pending.retain(|write|write.id!=pending.id);
        receive_status(&mut app,project,old_read,Some(stale));
        let output=frame(&mut app,size,vec![]);
        assert_detail_text(&output, crate::tr!("Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners."));
        assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));
        assert!(app.sync_status.view.as_ref().unwrap().runner_checkouts[0].request.is_some());
    }
}

fn assert_detail_text(output: &egui::FullOutput, label: &str) {
    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
        _ => None,
    }).unwrap_or_else(|| panic!("Missing detail text: {label}"));
    assert!(text.galley.job.sections.iter().all(|section|
        section.format.font_id.size == design::LIST_CARD_DETAIL_SIZE), "{label}");
}

#[test]
fn integrator_header_distinguishes_automatic_repair_from_user_input() {
    let mut activity = wire::IntegrationActivity { working: true, blocked: true, ..Default::default() };
    assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Sync-Reparatur läuft"), BLUE));
    activity.check = Some(wire::IntegrationCheck {
        integration: 1096, state: "script_error".into(), exit_code: Some(127),
        repair_command: Some(CommandId::new()), repair_role: Some("merger".into()),
        repair_state: Some("accepted".into()),
    });
    // Repair metadata also identifies ongoing work without the aggregate flags.
    activity.working = false;
    activity.blocked = false;
    assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Sync-Reparatur läuft"), BLUE));
    assert_eq!(integrator_activity_status(&activity, true), (crate::tr!("Eingabe erforderlich"), crate::app::PURPLE));
    activity.check.as_mut().unwrap().state = "running".into();
    assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Synchronisieren"), BLUE));
    activity.check = None;
    activity.blocked = true;
    assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Warte auf Integration"), AMBER));
    activity.blocked = false;
    activity.waiting = 1;
    assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Warte auf Integration"), AMBER));
    activity.waiting = 0;
    assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Bereit"), GREEN));
}

#[test]
fn sync_skeleton_stops_on_failure_and_preserves_a_matching_background_view() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
    let view=wire::StatusView {copies:None,boot_id:snapshot.boot_id,state:snapshot.project_sync.get(&project).cloned(),
        runners:vec![],runner_checkouts:vec![],requires_input:false,comparison:None};
    app.sync_status.scope=scope(&app);
    receive_status(&mut app,project,0,None);
    assert!(app.sync_status.failed);
    assert!(current_view(&app,project).is_none());
    receive_status(&mut app,project,0,Some(view));
    assert!(!app.sync_status.failed);
    assert!(current_view(&app,project).is_some());
    receive_status(&mut app,project,0,None);
    assert!(app.sync_status.failed);
    assert!(current_view(&app,project).is_some(),"background errors must not replace matching content");
    receive_status(&mut app,ProjectId::new(),0,None);
    assert!(current_view(&app,project).is_some(),"a late response cannot clear the current project");
}

#[test]
fn integrator_header_uses_authoritative_input_requirement() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
    let mut state = snapshot.project_sync.remove(&project).unwrap();
    state.integration.working = true;
    state.integration.blocked = true;
    let mut view = wire::StatusView { copies:None, boot_id: snapshot.boot_id, state: Some(state),
        runners: vec![], runner_checkouts:vec![], requires_input: false, comparison: None };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(integrator_status(&app, project), Some((crate::tr!("Sync-Reparatur läuft"), BLUE)));
    view.requires_input = true;
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(integrator_status(&app, project), Some((crate::tr!("Eingabe erforderlich"), crate::app::PURPLE)));
}

#[test]
fn sync_read_failures_are_inline_preserve_data_and_clear_after_retry() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.extend([wire::TARGETS_CAPABILITY.into(),
        wire::FACTORY_MERGER_CAPABILITY.into(), wire::MAIN_DELIVERY_CAPABILITY.into()]);
    app.sync_details = Details {
        project: Some(project), generation: app.backend.generation, boot: Some(snapshot.boot_id),
        request: 1, loading: true, targets_loading: true, head: Some("a".repeat(40)),
        page: Some(serde_json::from_value(serde_json::json!({"entries": [], "next_before": 42})).unwrap()),
        targets: Some(wire::TargetPage { entries: vec![wire::LocalTarget {error:None,connected:None,auto_submit_at_ms:None,
            desktop: RequestId::new(), name: "My PC".into(), path: r"C:\work\repo".into(),
            commit: None, phase: wire::TargetPhase::Waiting, seen_ms: 0, operating_system: Some("Windows".into()),
        }], next: None, comparison: None }),
        ..Default::default()
    };
    let failure = || Err(Failure { message: "Factory HTTP 500".into(), uncertain: true });
    let targets_failure = || Err(Failure { message: "Invalid target response".into(), uncertain: false });
    receive_integrations(&mut app, project, 1, failure());
    assert_eq!(app.sync_details.poll_delay(Instant::now()), None, "Wait for the other request");
    receive_targets(&mut app, project, 1, targets_failure());
    assert_eq!(app.sync_details.poll_delay(app.sync_details.polled.unwrap()), Some(DETAIL_POLL_INTERVAL));
    assert_eq!(app.sync_details.poll_delay(app.sync_details.polled.unwrap() + DETAIL_POLL_INTERVAL), Some(Duration::ZERO));
    assert_eq!(app.sync_details.page.as_ref().unwrap().next_before, Some(42));
    assert_eq!(app.action_errors.len(), 2);
    assert!(app.action_errors[0].1.ends_with("/integrations: Factory HTTP 500"));
    assert!(app.action_errors[1].1.ends_with("/local-targets: Invalid target response"));

    let size = egui::vec2(1440.0, 900.0);
    frame(&mut app, size, vec![]);
    let output = frame(&mut app, size, vec![]);
    let retry = crate::tr!("Der Abruf wird wiederholt.");
    let integrations_status = format!("{} {retry}", crate::tr!("Integrationsverlauf konnte nicht geladen werden."));
    let targets_status = format!("{} {retry}", crate::tr!("Lokale Kopien konnten nicht geladen werden."));
    assert!(shows(&output, &integrations_status));
    assert!(shows(&output, &targets_status));
    assert!(shows(&output, r"C:\work\repo"));

    app.sync_details.request = 2;
    app.sync_details.loading = true;
    app.sync_details.targets_loading = true;
    receive_targets(&mut app, project, 1, targets_failure());
    assert!(app.sync_details.targets_loading, "A response from the previous request cannot finish the retry");
    receive_integrations(&mut app, project, 2, failure());
    receive_targets(&mut app, project, 2, targets_failure());
    assert_eq!(app.action_errors.len(), 2, "Repeated failures do not spam diagnostics");

    app.sync_details.request = 3;
    app.sync_details.loading = true;
    app.sync_details.targets_loading = true;
    receive_integrations(&mut app, project, 3, Ok(serde_json::from_value(serde_json::json!({"entries": []})).unwrap()));
    receive_targets(&mut app, project, 3, Ok(wire::TargetPage { entries: vec![], next: None, comparison: None }));
    let output = frame(&mut app, size, vec![]);
    assert!(!shows(&output, &integrations_status));
    assert!(!shows(&output, &targets_status));
    assert!(shows(&output, crate::tr!("Im Projektmenü eine lokale Kopie einrichten.")));
}

#[test]
fn comparison_belongs_to_the_current_factory_head_and_copy() {
    let state = wire::State { head: Some("head".into()), ..Default::default() };
    let mut comparison = wire::CommitComparison { head: "head".into(), distances: BTreeMap::from([
        ("copy".into(), wire::CommitDistance { ahead: 0, behind: 3 }),
        ("fork".into(), wire::CommitDistance { ahead: 2, behind: 1 }),
    ]), ..Default::default() };
    assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("{count} Commits zurück", count=3));
    assert_eq!(distance_label(&state, Some("fork"), Some(&comparison)), crate::tr!("Abgezweigt: +{ahead} / −{behind}", ahead=2, behind=1));
    assert_eq!(distance_label(&state, Some("head"), None), crate::tr!("Aktuell"));
    comparison.head = "old".into();
    assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Kein Git-Abstand vorhanden"));
}

#[test]
fn distance_status_describes_only_observed_work_and_concrete_errors() {
    let state = wire::State { head: Some("head".into()), ..Default::default() };
    let mut comparison = wire::CommitComparison { head: "head".into(), ..Default::default() };
    assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Kein Git-Abstand vorhanden"));
    comparison.observations.insert("copy".into(),wire::ObservationStatus::Pending);
    assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Kein Git-Abstand vorhanden"));
    comparison.observations.insert("copy".into(),wire::ObservationStatus::Running);
    assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Berechne Git-Abstand"));
    comparison.observations.insert("copy".into(),wire::ObservationStatus::Failed);
    comparison.errors.insert("copy".into(),"fatal: bad object copy".into());
    assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)),"fatal: bad object copy");
    comparison.head = "old".into();
    assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Kein Git-Abstand vorhanden"));
    assert_eq!(Status::Unknown.color(), MUTED);
    assert_eq!(Status::Retrying.color(), RED);
}

#[test]
fn local_copy_details_remove_only_the_selected_registration_after_confirmation() {
    for language in [crate::i18n::Language::German, crate::i18n::Language::English] {
        for (size, supported, online) in [
            (egui::vec2(820.0,560.0),true,true),
            (egui::vec2(1440.0,900.0),true,true),
            (egui::vec2(820.0,560.0),false,true),
            (egui::vec2(820.0,560.0),true,false),
        ] {
            let mut app=fixture();
            crate::i18n::set_language(language);
            let project=app.settings.project.unwrap();
            let old=RequestId::new();
            let current=RequestId::new();
            let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.push(wire::TARGETS_CAPABILITY.into());
            if supported {snapshot.server_capabilities.push(wire::REMOVE_TARGET_CAPABILITY.into());}
            app.sync_details=Details {project:Some(project),generation:app.backend.generation,
                boot:Some(app.snapshot.as_ref().unwrap().boot_id),
                targets:Some(wire::TargetPage {entries:vec![
                    wire::LocalTarget {error:None,connected:None,auto_submit_at_ms:None,desktop:old,name:"Old desktop".into(),path:"/old/checkout".into(),
                        commit:Some("b".repeat(40)),phase:wire::TargetPhase::Current,seen_ms:0,operating_system:None},
                    wire::LocalTarget {error:None,connected:None,auto_submit_at_ms:None,desktop:current,name:"Current desktop".into(),path:"/current/checkout".into(),
                        commit:Some("a".repeat(40)),phase:wire::TargetPhase::Current,seen_ms:0,operating_system:Some("Linux".into())},
                ],next:None,comparison:None}),..Default::default()};
            for _ in 0..3 {frame(&mut app,size,vec![]);}
            let ctx=app.backend.context().clone();
            let title=format!("Old desktop ({})",crate::tr!("OS nicht gemeldet"));
            let tile=ctx.data(|d| d.get_temp::<(egui::Rect,Color32)>(
                egui::Id::new(("test-sync-tile",title.as_str())))).unwrap().0;
            frame(&mut app,size,crate::tests::click_events(tile.center()));
            let Some(crate::dialogs::Dialog::Form(form))=&app.dialog else {panic!("Copy click must open details")};
            assert!(form.help.contains("/old/checkout"));
            assert_eq!(local_target_removal(&form.method,&form.path),Some((project,old)));
            assert!(app.settings.pending.is_empty(),"Opening details must not delete");
            let modal=egui::Id::new(("factory-form",form.id));
            app.online=online;
            let detail_frame=|app:&mut App,events| {
                app.receive();
                ctx.run(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                    events,..Default::default()
                },|ctx| app.draw_dialog(ctx))
            };
            detail_frame(&mut app,vec![]);
            let (body,_) = ctx.data(|d| d.get_temp::<(egui::Rect,bool)>(
                modal.with("test-confirmation-body"))).unwrap_or_else(||
                    panic!("Missing details body: {language:?} {size:?} supported={supported} online={online} dialog={}",
                        app.dialog.is_some()));
            let confirm=ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new("test-local-target-remove-confirm"))).unwrap();
            assert!(body.bottom()<=confirm.top());
            assert!(confirm.top()-body.bottom()<64.0,"Footer must follow content");
            assert!(confirm.bottom()<size.y-24.0,"Actions must fit the viewport");
            detail_frame(&mut app,vec![]);
            let confirm=ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new("test-local-target-remove-confirm"))).unwrap();
            detail_frame(&mut app,crate::tests::click_events(confirm.center()));
            if !supported || !online {
                assert!(app.settings.pending.is_empty());
                continue;
            }
            assert_eq!(app.settings.pending.len(),1);
            let request=app.settings.pending[0].clone();
            assert_eq!(local_target_removal(&request.method,&request.path),Some((project,old)));
            app.backend.emit_for_test(crate::backend::Event::Request(request.id,Ok(serde_json::Value::Null)));
            detail_frame(&mut app,vec![]);
            let remaining=&app.sync_details.targets.as_ref().unwrap().entries;
            assert_eq!(remaining.iter().map(|t|t.desktop).collect::<Vec<_>>(),vec![current]);
            assert!(app.dialog.is_none());
        }
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn local_target_removal_path_requires_exact_project_and_desktop_ids() {
    let project=ProjectId::new();
    let desktop=RequestId::new();
    let path=format!("/v1/projects/{project}/local-targets/{desktop}");
    assert_eq!(local_target_removal("DELETE",&path),Some((project,desktop)));
    assert!(local_target_removal("GET",&path).is_none());
    for path in [format!("{path}/extra"),format!("/v1/projects/{project}/local-targets"),
        format!("/v1/projects/not-a-project/local-targets/{desktop}"),
        format!("/v1/projects/{project}/local-targets/not-a-desktop")] {
        assert!(local_target_removal("DELETE",&path).is_none());
    }
}

#[test]
fn factory_then_local_copy_then_runner_with_ip_and_normal_runner_click() {
    let size = egui::vec2(1250.0, 900.0);
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(wire::TARGETS_CAPABILITY.into());
    snapshot.runners[0].ip = Some("192.0.2.14".parse().unwrap());
    let runner = snapshot.runners[0].id;
    let desktop = RequestId::new();
    app.backend.desktop_id = Some(desktop);
    app.settings.local_copies.push(crate::persistence::LocalCopy { import_existing: false, server: app.server.clone(), project, path: "/my/checkout".into() });
    app.local_copy_status.insert(project, wire::TargetReport {auto_submit_at_ms:None,
        name: "Laptop".into(), path: "/my/checkout".into(), commit: Some("b".repeat(40)), phase: wire::TargetPhase::Syncing,
    });
    app.sync_details = Details {
        project: Some(project), generation: app.backend.generation,
        boot: Some(app.snapshot.as_ref().unwrap().boot_id),
        targets: Some(wire::TargetPage {
            entries: vec![wire::LocalTarget {error:None,connected:None,auto_submit_at_ms:None,
                desktop: RequestId::new(), name: "Other PC".into(), path: "/other/checkout".into(),
                commit: None, phase: wire::TargetPhase::Waiting, seen_ms: 0, operating_system: Some("Linux".into()),
            }], next: None, comparison: None,
        }),
        ..Default::default()
    };
    frame(&mut app, size, vec![]);
    let earlier = frame(&mut app, size, vec![]);
    let output = frame(&mut app, size, vec![]);
    let ctx = app.backend.context().clone();
    let tile = |title: &str| ctx.data(|d| d.get_temp::<(egui::Rect, Color32)>(egui::Id::new(("test-sync-tile", title)))).unwrap();
    let (factory, _) = tile(crate::tr!("Projektstand"));
    let (local, color) = tile(&format!("Laptop ({})", factory_protocol::client_operating_system()));
    let (other, _) = tile("Other PC (Linux)");
    let bounds = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-runner-row", runner)))).unwrap();
    assert_eq!(color, BLUE);
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
        if r.rect == local && r.fill == design::FLOW_TASK_FILL.lerp_to_gamma(BLUE, 0.19).gamma_multiply(0.8))));
    let heading = |title: &str| {
        assert!(shows(&output, title));
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-heading", title)))).unwrap()
    };
    let stack = [heading(crate::tr!("Factory")), factory, heading(crate::tr!("Lokale Kopien")),
        local, other, heading(crate::tr!("Runner")), bounds];
    for (index, pair) in stack.windows(2).enumerate() {
        let gap = pair[1].top() - pair[0].bottom();
        let expected = if index == 1 || index == 4 { design::SYNC_SECTION_GAP } else { design::SYNC_ITEM_GAP };
        assert!((gap - expected).abs() < 1.0, "Expected gap {expected}, got {gap} between {pair:?}");
    }
    assert!(shows(&output, "/my/checkout") && shows(&output, "192.0.2.14"));
    for (area, label, size) in [
        (stack[0], crate::tr!("Factory"), design::SYNC_HEADING_SIZE),
        (stack[2], crate::tr!("Lokale Kopien"), design::SYNC_HEADING_SIZE),
        (stack[5], crate::tr!("Runner"), design::SYNC_HEADING_SIZE),
        (factory, crate::tr!("Projektstand"), design::LIST_CARD_TITLE_SIZE),
        (factory, "aaaaaaaa…", design::LIST_CARD_DETAIL_SIZE),
        (factory, crate::tr!("Referenzstand"), design::LIST_CARD_DETAIL_SIZE),
        (local, "/my/checkout", design::LIST_CARD_DETAIL_SIZE),
        (bounds, "192.0.2.14", design::LIST_CARD_DETAIL_SIZE),
    ] {
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
            if area.contains(text.pos) && text.galley.job.text == label
                && text.galley.job.sections[0].format.font_id.size == size)),
            "{label} must use the shared list-card font size {size}");
    }
    let gear_angle = |output: &egui::FullOutput| output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(text) if local.contains(text.pos)
            && text.galley.job.text == egui_phosphor::regular::GEAR_SIX => Some(text.angle),
        _ => None,
    }).unwrap();
    assert_ne!(gear_angle(&earlier), gear_angle(&output));
    frame(&mut app, size, crate::tests::click_events(bounds.center()));
    assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::RunnerDetails(_))));
    app.dialog=None;
    frame(&mut app,size,vec![]);
    frame(&mut app,size,crate::tests::click_events(local.center()));
    assert!(matches!(app.dialog,Some(crate::dialogs::Dialog::LocalCopy {project:id,..}) if id==project));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn sync_tiles_fill_the_width_with_integrator_only_in_the_header() {
    for (size,target_confirmed) in [egui::vec2(820.0,560.0),egui::vec2(1440.0,900.0)]
        .into_iter().flat_map(|size|[false,true].map(move |confirmed|(size,confirmed))) {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities
            .extend([wire::INTEGRATION_CAPABILITY.into(),wire::TARGETS_CAPABILITY.into(),wire::MAIN_DELIVERY_CAPABILITY.into()]);
        app.sync_details=Details {project:Some(project),generation:app.backend.generation,
            boot:Some(app.snapshot.as_ref().unwrap().boot_id),
            head:Some("a".repeat(40)),page:Some(wire::IntegrationPage {
                entries:vec![wire::Integration {
                    target_confirmed,delivery_reason:(!target_confirmed).then(||
                        "Die Arbeitskopie wird gerade abgeglichen. Der Zielbranch-Abgleich wird automatisch fortgesetzt.".into()),
                    sequence:1,source:"desktop/previous".into(),command:None,oid:"d".repeat(40),
                    status:wire::IntegrationStatus::Integrated,base:None,resolution:None,result:Some("d".repeat(40)),
                    merger_retry_available:false,working:false,blocker:None,
                }],next_before:Some(1),factory_git_path:None,factory_filesystem:Default::default(),runner_storage:Default::default(),
            }),..Default::default()};
        let mut output=frame(&mut app,size,vec![]);
        for _ in 0..2 {output=frame(&mut app,size,vec![]);}
        let ctx=app.backend.context();
        let (tile,color)=ctx.data(|d|d.get_temp::<(egui::Rect,Color32)>(egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
        let button=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-header-integrator"))).unwrap();
        let header=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-page-header"))).unwrap();
        assert!(header.contains_rect(button),"{header:?} must contain {button:?}");
        assert!(button.center().x>header.center().x,"Integrator must be on the right");
        assert!(button.bottom()<tile.top(),"Integrator must stay above the scrollable tiles");
        assert_eq!(button.height(),design::ICON_BUTTON_SIZE);
        assert_eq!(button.width(),design::ICON_BUTTON_SIZE);
        let caption=egui_phosphor::regular::PLUGS_CONNECTED;
        assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Text(text)
            if text.galley.text() == caption
                && button.contains(text.pos))).count(),1);
        assert!(!shows(&output,crate::tr!("Zum Integrator")));
        assert!(!shows(&output,crate::tr!("Integrator")));
        assert_eq!(occurrences(&output, crate::tr!("Integrator öffnen")), 0);
        assert!(!output.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t)
            if t.pos.y < tile.top() && t.pos.x >= tile.left() && t.galley.job.text == summary(&app).label())));
        assert_eq!(color,GREEN,"Personal checkout state must not change Factory status");
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
            if r.rect == tile && r.fill == design::FLOW_TASK_FILL.gamma_multiply(0.8))),
            "Idle Sync tiles must use the shared 80% opacity background");
        assert_eq!(occurrences(&output,crate::tr!("Zielbranch wird abgeglichen")),0);
        let width=ctx.data(|d|d.get_temp::<f32>(egui::Id::new(("test-sync-tile-width",crate::tr!("Projektstand"))))).unwrap();
        assert!((tile.width()-width).abs()<1.0,"Tile must occupy the content width: {tile:?}, {width}");
        assert_eq!(occurrences(&output,&"d".repeat(8)),0,"Local-copy commit history must not be rendered");
        assert_eq!(occurrences(&output,crate::tr!("Ältere Integrationen")),0);
        frame(&mut app,size,crate::tests::click_events(button.center()));
        assert!(app.active_tab>0);
        assert!(app.tabs[app.active_tab-1].merger);
        assert_eq!(app.tabs[app.active_tab-1].project,project);
        app.active_tab=0;
        frame(&mut app,size,vec![]);
        frame(&mut app,size,crate::tests::click_events(button.center()));
        assert_eq!(app.tabs.iter().filter(|tab|tab.merger&&tab.project==project).count(),1);
    }
}

#[test]
fn sync_header_integrator_uses_factory_agent_activity_not_sync_work() {
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap()
        .integration.working = true;
    app.factory_flow.motion = false;
    for state in ["accepted", "finalizing", "waiting_input", "pending", "failed", "completed"] {
        crate::project_agents::set_test_data(&mut app, ProjectAgents {
            sessions: vec![AgentSession { role: "merger".into(), root: CommandId::new(),
                latest: CommandId::new(), state: state.into(), created_unix_ms: 0 }],
            ..Default::default()
        });
        let output = frame(&mut app, egui::vec2(820.0, 560.0), vec![]);
        let ctx = app.backend.context();
        let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-integrator"))).unwrap();
        let colors: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if button.contains(text.pos)
                && text.galley.text() == egui_phosphor::regular::PLUGS_CONNECTED =>
                Some(text.galley.job.sections[0].format.color),
            _ => None,
        }).collect();
        assert_eq!(colors.len(), 1);
        assert_eq!(colors[0] == BLUE, matches!(state, "accepted" | "finalizing"), "{state}");
        assert!(!crate::project_agents::navigation_role_working(&app, ProjectId::new(), "merger"));
        app.online = false;
        assert!(!crate::project_agents::navigation_role_working(&app, project, "merger"));
        app.online = true;
    }
}

#[test]
fn general_integrator_and_stale_history_never_animate_confirmed_sync() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.project_sync.get_mut(&project).unwrap().local_targets=wire::LocalTargetActivity::default();
    let activity=&mut snapshot.project_sync.get_mut(&project).unwrap().integrator;
    *activity=wire::IntegrationActivity {waiting:1,working:true,blocked:false,..Default::default()};
    app.sync_details=Details {project:Some(project),generation:app.backend.generation,
        boot:Some(app.snapshot.as_ref().unwrap().boot_id),head:Some("a".repeat(40)),
        page:Some(wire::IntegrationPage {
            entries:vec![wire::Integration {
                sequence:1,source:"intent".into(),command:None,oid:"a".repeat(40),
                status:wire::IntegrationStatus::Proposed,base:None,resolution:None,result:None,
                merger_retry_available:false,working:true,blocker:None,delivery_reason:None,target_confirmed:false,
            }],next_before:None,factory_git_path:None,factory_filesystem:Default::default(),runner_storage:Default::default(),
        }),..Default::default()};
    assert_eq!(integrator_status(&app,project),Some((crate::tr!("Integrator arbeitet"),BLUE)));
    let size=egui::vec2(1000.0,800.0);
    for working in [true,false] {
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integrator.working=working;
        assert_eq!(summary(&app),Status::Current);
        let output=frame(&mut app,size,vec![]);
        let (tile,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
            egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
        assert_eq!(color,GREEN);
        assert!(!shows(&output,crate::tr!("Git-Projektabgleich läuft")));
        assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(text)
            if tile.contains(text.pos) && text.galley.job.text==egui_phosphor::regular::GEAR_SIX)));
    }
    // Candidate adoption is Integrator work, not checkout synchronization.
    let state=Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
    state.integration.waiting=1;
    assert_eq!(summary(&app),Status::Current);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integration.working=true;
    assert_eq!(summary(&app),Status::Current);
    frame(&mut app,size,vec![]);
    let (_,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
        egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
    assert_eq!(color,GREEN);
}

#[test]
fn merger_activity_does_not_drive_navigation_but_local_blockers_do() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let state=Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
    state.integration=wire::IntegrationActivity {waiting:1,working:true,blocked:false,..Default::default()};
    assert_eq!(summary(&app),Status::Current);
    let state=Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
    state.integration.working=false;
    assert_eq!(summary(&app),Status::Current);
    let state=Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
    state.integration=Default::default();
    state.local_targets=wire::LocalTargetActivity {waiting:1,blocked:true,..Default::default()};
    assert_eq!(summary(&app),Status::Current);
    assert!(app.sync_details.page.is_none(),"Navigation does not fetch integration history");
}

#[test]
fn merger_input_and_pause_do_not_hide_actual_transfers_or_sync_errors() {
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
    snapshot.projects.iter_mut().find(|p|p.id==project).unwrap().paused=true;
    let mut state=snapshot.project_sync.remove(&project).unwrap();
    state.integration=wire::IntegrationActivity {waiting:1,working:true,blocked:true,..Default::default()};
    let mut view=wire::StatusView {copies:None,boot_id:snapshot.boot_id,state:Some(state),
        runners:snapshot.runners.clone(),runner_checkouts:vec![],requires_input:true,comparison:None};
    app.sync_status.scope=scope(&app);
    receive_status(&mut app,project,0,Some(view.clone()));
    assert_eq!(summary(&app),Status::Current);
    view.runners[0].project_sync_status.get_mut(&project).unwrap().syncing=true;
    receive_status(&mut app,project,0,Some(view.clone()));
    assert_eq!(summary(&app),Status::Syncing);
    view.runners[0].project_sync_status.get_mut(&project).unwrap().syncing=false;
    view.state.as_mut().unwrap().blocked.insert(view.runners[0].id.to_string(),"Git fetch failed".into());
    receive_status(&mut app,project,0,Some(view.clone()));
    assert_eq!(summary(&app),Status::Retrying);
    view.state.as_mut().unwrap().blocked.clear();
    view.state.as_mut().unwrap().local_targets.working=true;
    receive_status(&mut app,project,0,Some(view.clone()));
    assert_eq!(summary(&app),Status::Current);
    view.state.as_mut().unwrap().local_targets.working=false;
    view.state.as_mut().unwrap().local_targets.blocked=true;
    receive_status(&mut app,project,0,Some(view.clone()));
    assert_eq!(summary(&app),Status::Current);
    view.state.as_mut().unwrap().local_targets.blocked=false;
    view.state.as_mut().unwrap().head=Some("b".repeat(40));
    receive_status(&mut app,project,0,Some(view));
    assert_eq!(summary(&app),Status::Unknown,"New Factory heads still require new runner receipts");
}

#[test]
fn local_copy_is_one_target_with_one_submit_action_in_small_and_large_windows() {
    for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,900.0)] {
        let mut app=fixture();let project=app.settings.project.unwrap();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.extend([wire::INTEGRATION_CAPABILITY.into(),wire::TARGETS_CAPABILITY.into(),wire::FACTORY_MERGER_CAPABILITY.into(),wire::MAIN_DELIVERY_CAPABILITY.into()]);
        let desktop=app.backend.desktop_id.unwrap_or_else(RequestId::new);
        app.backend.desktop_id=Some(desktop);
        app.settings.local_copies.push(crate::persistence::LocalCopy {
            import_existing: false,
            server:app.server.clone(),project,path:"/local/project".into(),
        });
        app.local_copy_status.insert(project,wire::TargetReport {auto_submit_at_ms:None,
            name:"Desktop".into(),path:"/local/project".into(),commit:Some("b".repeat(40)),phase:wire::TargetPhase::LocalChanges,
        });
        app.sync_details=Details {project:Some(project),generation:app.backend.generation,
            boot:Some(app.snapshot.as_ref().unwrap().boot_id),
            head:Some("a".repeat(40)),..Default::default()};
        let mut output=frame(&mut app,size,vec![]);
        for _ in 0..2 {output=frame(&mut app,size,vec![]);}
        assert_eq!(occurrences(&output,crate::tr!("Lokale Änderungen einreichen")),1);
        assert!(shows(&output,egui_phosphor::regular::BOX_ARROW_UP));
        assert_eq!(occurrences(&output,crate::tr!("Commit einreichen")),0);
        assert!(!shows(&output,crate::tr!("Abnahme bezieht sich auf den Factory-Stand, nicht auf die lokale Kopie.")));
        let (button,enabled)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,bool)>(
            egui::Id::new("test-submit-local-copy"))).unwrap();
        assert!(enabled);
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO,size).contains_rect(button));
        let due = crate::overview::now_ms() + 272_000;
        app.local_copy_status.get_mut(&project).unwrap().auto_submit_at_ms = Some(due);
        let output=frame(&mut app,size,vec![]);
        assert!(shows(&output,crate::tr!("Jetzt direkt übernehmen")));
        assert!(shows(&output,egui_phosphor::regular::BOX_ARROW_UP),
            "Automatic takeover countdown must not hide uploadable local changes");
        assert!(shows(&output,&local_countdown(due, due - 272_000)));
        assert_eq!(personal_status(&app,project).0,crate::connection_info::SyncBar::AutoSubmit);
        assert_eq!(summary(&app).color(), BLUE);
        app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Syncing;
        let output=frame(&mut app,size,vec![]);
        assert!(!shows(&output,crate::tr!("Lokale Änderungen einreichen")),
            "Do not show unavailable actions during automatic sync");
        let (rect,enabled)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,bool)>(
            egui::Id::new("test-submit-local-copy"))).unwrap();
        assert!(!enabled);
        assert_eq!(rect,egui::Rect::NOTHING);
        // Upload completion is not a new local edit. Repeated Factory
        // observations must keep the integration wait instead of offering
        // another submission, including between subsequent transfers.
        app.local_copy_status.get_mut(&project).unwrap().auto_submit_at_ms=None;
        for phase in [wire::TargetPhase::Waiting,wire::TargetPhase::Waiting,
            wire::TargetPhase::Syncing,wire::TargetPhase::Waiting] {
            app.local_copy_status.get_mut(&project).unwrap().phase=phase;
            let output=frame(&mut app,size,vec![]);
            if phase==wire::TargetPhase::Waiting {
                assert!(shows(&output,egui_phosphor::regular::CLOCK));
                assert!(!shows(&output,egui_phosphor::regular::BOX_ARROW_UP));
            }
            assert!(shows(&output,if phase==wire::TargetPhase::Waiting {
                crate::tr!("Warte auf Bestätigung des Commits durch die Factory.")
            } else {crate::tr!("Synchronisieren")}));
            assert!(!shows(&output,crate::tr!("Lokale Änderungen einreichen")));
            assert!(!shows(&output,crate::tr!("Jetzt direkt übernehmen")));
            let (rect,enabled)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,bool)>(
                egui::Id::new("test-submit-local-copy"))).unwrap();
            assert_eq!((rect,enabled),(egui::Rect::NOTHING,false));
            let title=format!("Desktop ({})",factory_protocol::client_operating_system());
            let (_,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
                egui::Id::new(("test-sync-tile",title.as_str())))).unwrap();
            assert_eq!(color,BLUE);
            assert_eq!(summary(&app).color(), color);
            if phase == wire::TargetPhase::Waiting {
                assert!(matches!(rail_indicator(&app), design::RowIndicator::Status(icon, tint, _)
                    if icon == egui_phosphor::regular::CLOCK && tint == color));
            }
        }
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().head=Some("b".repeat(40));
        app.local_copy_status.get_mut(&project).unwrap().phase=wire::TargetPhase::Current;
        let output=frame(&mut app,size,vec![]);
        assert!(!shows(&output,crate::tr!("Warte auf Integration")));
        assert!(!shows(&output,crate::tr!("Lokale Änderungen einreichen")));
        // Only a genuinely new edit makes the submission action available.
        app.local_copy_status.get_mut(&project).unwrap().phase=wire::TargetPhase::LocalChanges;
        let output=frame(&mut app,size,vec![]);
        assert!(shows(&output,crate::tr!("Lokale Änderungen einreichen")));
    }
}

#[test]
fn reintegration_is_the_same_intent_state_in_list_and_overview_even_if_source_runner_is_offline() {
    let mut app=fixture();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    // The reviewed source is historical, not a live execution waiting for
    // its offline Runner. Integration is queued independently of it.
    snapshot.commands[0].state=CommandState::Succeeded;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
    let mut ticket=snapshot.tickets[0].clone();
    ticket.routing_note=INTEGRATION_WAITING_NOTE.into();
    ticket.status = TicketState::IntegrationQueued;
    for runner in &mut snapshot.runners {runner.connection=ConnectionState::Unreachable;}
    assert_eq!(crate::model::task_display_status(snapshot,&ticket),crate::tr!("Wartet auf Integration"));
    assert_eq!(crate::overview::intent_status_label(snapshot,&ticket),crate::tr!("Wartet auf Integration"));
}
