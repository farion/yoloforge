use super::*;
use crate::app::RED;
use std::sync::Arc;

#[test]
fn runner_checkout_and_registration_render_once_with_errors_and_both_actions() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(wire::STATUS_CAPABILITY.into());
    let runner = snapshot.runners[0].id;
    let name = snapshot.runners[0].name.clone();
    let mut state = snapshot.project_sync[&project].clone();
    state
        .blocked
        .insert(runner.to_string(), "cache repair failed".into());
    let view = wire::StatusView {
        copies: None,
        boot_id: snapshot.boot_id,
        state: Some(state),
        runners: snapshot.runners.clone(),
        requires_input: false,
        comparison: None,
        runner_checkouts: vec![wire::RunnerCheckout {
            project,
            runner,
            seen_ms: 0,
            request: None,
            error: Some("index.lock already exists".into()),
            repair_command: None,
            report: wire::TargetReport {
                name: "Old checkout name".into(),
                path: "/runner/project".into(),
                commit: Some("b".repeat(40)),
                phase: wire::TargetPhase::Unavailable,
                auto_submit_at_ms: None,
            },
        }],
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(
        rows(&app, project)
            .iter()
            .filter(|row| row.id == runner)
            .count(),
        1
    );
    let output = frame(&mut app, egui::vec2(1440.0, 1200.0), vec![]);
    let heading = app
        .backend
        .context()
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-heading", crate::tr!("Runner"))))
        })
        .unwrap();
    assert_eq!(
        output
            .shapes
            .iter()
            .filter(|shape| matches!(&shape.shape,egui::Shape::Text(text)
        if text.pos.y > heading.bottom() && text.galley.job.text==name))
            .count(),
        1
    );
    assert!(shows(&output, "index.lock already exists"));
    assert!(shows(&output, "cache repair failed"));
    assert!(shows(&output, crate::tr!("Übernahme erneut versuchen")));
    assert!(shows(&output, crate::tr!("Factory-Stand übernehmen")));
    assert!(!shows(&output, "Old checkout name"));
}

#[test]
fn local_changes_are_named_even_when_commit_differs_from_factory() {
    assert_eq!(
        target_label(wire::TargetPhase::LocalChanges, false, true),
        crate::tr!("Lokale Änderungen vorhanden")
    );
    assert_eq!(local_countdown(301_000,1_000),crate::tr!(
        "Lokale Änderungen – automatische Übernahme in {}, sofern keine weiteren Änderungen erfolgen.", "5:00"));
}

#[test]
fn runner_checkout_states_render_takeover_only_for_pending_local_work() {
    for (phase, pending, connected, error, expected) in [
        (
            wire::TargetPhase::Current,
            false,
            true,
            None,
            Status::Current,
        ),
        (
            wire::TargetPhase::LocalChanges,
            false,
            true,
            None,
            Status::AutoSubmit,
        ),
        (
            wire::TargetPhase::LocalChanges,
            true,
            true,
            None,
            Status::Queued,
        ),
        (
            wire::TargetPhase::Syncing,
            true,
            true,
            None,
            Status::Syncing,
        ),
        (
            wire::TargetPhase::Waiting,
            false,
            true,
            None,
            Status::CheckoutWaiting,
        ),
        (
            wire::TargetPhase::LocalChanges,
            true,
            false,
            None,
            Status::Offline,
        ),
        (
            wire::TargetPhase::Unavailable,
            false,
            true,
            Some("fatal: index.lock"),
            Status::Retrying,
        ),
        (
            wire::TargetPhase::Unavailable,
            false,
            false,
            Some("fatal: offline old error"),
            Status::Offline,
        ),
    ] {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot
            .server_capabilities
            .push(wire::STATUS_CAPABILITY.into());
        let runner = snapshot.runners[0].id;
        snapshot.runners[0].connection = if connected {
            ConnectionState::Online
        } else {
            ConnectionState::Unreachable
        };
        let head = snapshot.project_sync[&project].head.clone();
        let checkout = wire::RunnerCheckout {
            project,
            runner,
            seen_ms: 0,
            request: pending.then(RequestId::new),
            error: error.map(str::to_owned),
            repair_command: None,
            report: wire::TargetReport {
                name: "Runner checkout".into(),
                path: "/runner/project".into(),
                commit: head,
                phase,
                auto_submit_at_ms: (phase == wire::TargetPhase::LocalChanges)
                    .then(|| crate::overview::now_ms() + 300_000),
            },
        };
        let available = connected && checkout_takeover_available(&checkout);
        let reason = checkout_wait_reason(&checkout, connected, Some("head"));
        let view = wire::StatusView {
            copies: None,
            boot_id: snapshot.boot_id,
            state: snapshot.project_sync.get(&project).cloned(),
            runners: snapshot.runners.clone(),
            runner_checkouts: vec![checkout],
            requires_input: false,
            comparison: None,
        };
        app.sync_status.scope = scope(&app);
        receive_status(&mut app, project, 0, Some(view));
        let row = rows(&app, project)
            .into_iter()
            .find(|row| row.id == runner)
            .unwrap();
        assert_eq!(row.status, expected, "{phase:?}, pending={pending}");
        let output = frame(&mut app, egui::vec2(1440.0, 1200.0), vec![]);
        let (button, enabled) = app
            .backend
            .context()
            .data(|d| {
                d.get_temp::<(egui::Rect, bool)>(egui::Id::new((
                    "test-runner-checkout-integrate",
                    runner,
                )))
            })
            .unwrap_or((egui::Rect::NOTHING, false));
        assert_eq!(enabled, available);
        assert_eq!(button == egui::Rect::NOTHING, !available);
        if connected {
            if let Some(reason) = reason {
                assert_detail_text(&output, reason);
            }
            if let Some(error) = error {
                assert_detail_text(&output, error);
            }
        } else {
            if let Some(error) = error {
                assert!(!shows(&output, error));
            }
            assert!(shows(&output, crate::tr!("Offline")));
            assert_eq!(row.status.color(), MUTED);
        }
        if phase == wire::TargetPhase::LocalChanges && connected && !pending {
            assert_eq!(row.status.color(), BLUE);
            assert!(shows(&output, crate::tr!("Jetzt direkt übernehmen")));
            assert!(shows(
                &output,
                &local_countdown(
                    crate::overview::now_ms() + 300_000,
                    crate::overview::now_ms()
                )
            ));
        }
        assert!(!shows(&output, crate::tr!("Jetzt integrieren")));
    }
}

#[test]
fn online_remote_runner_checkout_action_does_not_depend_on_a_local_runner() {
    for size in [egui::vec2(820.0, 720.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let runner = RunnerId::new();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot
            .server_capabilities
            .push(wire::STATUS_CAPABILITY.into());
        let mut remote = snapshot.runners[0].clone();
        remote.id = runner;
        remote.name = "Remote Runner".into();
        remote.connection = ConnectionState::Online;
        let view = wire::StatusView {
            copies: None,
            boot_id: snapshot.boot_id,
            state: snapshot.project_sync.get(&project).cloned(),
            runners: vec![remote],
            requires_input: false,
            comparison: None,
            runner_checkouts: vec![wire::RunnerCheckout {
                project,
                runner,
                seen_ms: 0,
                request: None,
                error: None,
                repair_command: None,
                report: wire::TargetReport {
                    name: "Remote Runner".into(),
                    path: "/runner/project".into(),
                    commit: Some("b".repeat(40)),
                    phase: wire::TargetPhase::LocalChanges,
                    auto_submit_at_ms: Some(crate::overview::now_ms() + 300_000),
                },
            }],
        };
        app.sync_status.scope = scope(&app);
        receive_status(&mut app, project, 0, Some(view));
        frame(&mut app, size, vec![]);
        let (button, enabled) = app
            .backend
            .context()
            .data(|d| {
                d.get_temp::<(egui::Rect, bool)>(egui::Id::new((
                    "test-runner-checkout-integrate",
                    runner,
                )))
            })
            .unwrap();
        assert!(enabled);
        let output = frame(&mut app, size, crate::tests::click_events(button.center()));
        let pending = app.settings.pending.last().unwrap().clone();
        assert_eq!(
            pending.path,
            format!("/v1/projects/{project}/runner-checkouts/{runner}/integrate")
        );
        assert_eq!(pending.method, "POST");
        assert!(pending.body.get("request_id").is_some());
        assert_detail_text(
            &output,
            crate::tr!("Die Übernahme wird an die Factory übermittelt."),
        );
        assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));
        frame(&mut app, size, crate::tests::click_events(button.center()));
        assert_eq!(
            app.settings.pending.len(),
            1,
            "Repeated clicks must not enqueue duplicate takeovers"
        );

        app.in_flight.remove(&pending.id);
        let output = frame(&mut app, size, vec![]);
        assert_detail_text(
            &output,
            crate::tr!("Die gespeicherte Übernahme wartet auf die Verbindung zur Factory."),
        );
        assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));

        // A definite rejection removes the outbox entry; the original action is available again.
        write_response(
            &mut app,
            pending.id,
            Some(project),
            &Err(Failure {
                message: "request rejected".into(),
                uncertain: false,
            }),
        );
        app.settings.pending.retain(|write| write.id != pending.id);
        let output = frame(&mut app, size, vec![]);
        assert!(shows(&output, crate::tr!("Jetzt direkt übernehmen")));
        frame(&mut app, size, crate::tests::click_events(button.center()));
        let pending = app.settings.pending.last().unwrap().clone();
        let old_read = app.sync_status.request;
        let stale = app.sync_status.view.clone().unwrap();
        write_response(
            &mut app,
            pending.id,
            Some(project),
            &Ok(serde_json::Value::Null),
        );
        app.settings.pending.retain(|write| write.id != pending.id);
        receive_status(&mut app, project, old_read, Some(stale));
        let output = frame(&mut app, size, vec![]);
        assert_detail_text(
            &output,
            crate::tr!("Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners."),
        );
        assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));
        assert!(app.sync_status.view.as_ref().unwrap().runner_checkouts[0]
            .request
            .is_some());
    }
}

fn assert_detail_text(output: &egui::FullOutput, label: &str) {
    let text = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing detail text: {label}"));
    assert!(
        text.galley
            .job
            .sections
            .iter()
            .all(|section| section.format.font_id.size == design::LIST_CARD_DETAIL_SIZE),
        "{label}"
    );
}

#[test]
fn integrator_header_distinguishes_automatic_repair_from_user_input() {
    let mut activity = wire::IntegrationActivity {
        working: true,
        blocked: true,
        ..Default::default()
    };
    assert_eq!(
        integrator_activity_status(&activity, false),
        (crate::tr!("Sync-Reparatur läuft"), BLUE)
    );
    activity.check = Some(wire::IntegrationCheck {
        integration: 1096,
        state: "script_error".into(),
        exit_code: Some(127),
        repair_command: Some(CommandId::new()),
        repair_role: Some("merger".into()),
        repair_state: Some("accepted".into()),
    });
    // Repair metadata also identifies ongoing work without the aggregate flags.
    activity.working = false;
    activity.blocked = false;
    assert_eq!(
        integrator_activity_status(&activity, false),
        (crate::tr!("Sync-Reparatur läuft"), BLUE)
    );
    assert_eq!(
        integrator_activity_status(&activity, true),
        (crate::tr!("Eingabe erforderlich"), crate::app::PURPLE)
    );
    activity.check.as_mut().unwrap().state = "running".into();
    assert_eq!(
        integrator_activity_status(&activity, false),
        (crate::tr!("Synchronisieren"), BLUE)
    );
    activity.check = None;
    activity.blocked = true;
    assert_eq!(
        integrator_activity_status(&activity, false),
        (crate::tr!("Warte auf Integration"), AMBER)
    );
    activity.blocked = false;
    activity.waiting = 1;
    assert_eq!(
        integrator_activity_status(&activity, false),
        (crate::tr!("Warte auf Integration"), AMBER)
    );
    activity.waiting = 0;
    assert_eq!(
        integrator_activity_status(&activity, false),
        (crate::tr!("Bereit"), GREEN)
    );
}

#[test]
fn sync_skeleton_stops_on_failure_and_preserves_a_matching_background_view() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(wire::STATUS_CAPABILITY.into());
    let view = wire::StatusView {
        copies: None,
        boot_id: snapshot.boot_id,
        state: snapshot.project_sync.get(&project).cloned(),
        runners: vec![],
        runner_checkouts: vec![],
        requires_input: false,
        comparison: None,
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, None);
    assert!(app.sync_status.failed);
    assert!(current_view(&app, project).is_none());
    receive_status(&mut app, project, 0, Some(view));
    assert!(!app.sync_status.failed);
    assert!(current_view(&app, project).is_some());
    receive_status(&mut app, project, 0, None);
    assert!(app.sync_status.failed);
    assert!(
        current_view(&app, project).is_some(),
        "background errors must not replace matching content"
    );
    receive_status(&mut app, ProjectId::new(), 0, None);
    assert!(
        current_view(&app, project).is_some(),
        "a late response cannot clear the current project"
    );
}

#[test]
fn integrator_header_uses_authoritative_input_requirement() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(wire::STATUS_CAPABILITY.into());
    let mut state = snapshot.project_sync.remove(&project).unwrap();
    state.integration.working = true;
    state.integration.blocked = true;
    let mut view = wire::StatusView {
        copies: None,
        boot_id: snapshot.boot_id,
        state: Some(state),
        runners: vec![],
        runner_checkouts: vec![],
        requires_input: false,
        comparison: None,
    };
    app.sync_status.scope = scope(&app);
    receive_status(&mut app, project, 0, Some(view.clone()));
    assert_eq!(
        integrator_status(&app, project),
        Some((crate::tr!("Sync-Reparatur läuft"), BLUE))
    );
    view.requires_input = true;
    receive_status(&mut app, project, 0, Some(view));
    assert_eq!(
        integrator_status(&app, project),
        Some((crate::tr!("Eingabe erforderlich"), crate::app::PURPLE))
    );
}

#[test]
fn sync_read_failures_are_inline_preserve_data_and_clear_after_retry() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.extend([
        wire::TARGETS_CAPABILITY.into(),
        wire::FACTORY_MERGER_CAPABILITY.into(),
        wire::MAIN_DELIVERY_CAPABILITY.into(),
    ]);
    app.sync_details = Details {
        project: Some(project),
        generation: app.backend.generation,
        boot: Some(snapshot.boot_id),
        request: 1,
        loading: true,
        targets_loading: true,
        head: Some("a".repeat(40)),
        page: Some(
            serde_json::from_value(serde_json::json!({"entries": [], "next_before": 42})).unwrap(),
        ),
        targets: Some(wire::TargetPage {
            entries: vec![wire::LocalTarget {
                error: None,
                connected: None,
                auto_submit_at_ms: None,
                desktop: RequestId::new(),
                name: "My PC".into(),
                path: r"C:\work\repo".into(),
                commit: None,
                phase: wire::TargetPhase::Waiting,
                seen_ms: 0,
                operating_system: Some("Windows".into()),
            }],
            next: None,
            comparison: None,
        }),
        ..Default::default()
    };
    let failure = || {
        Err(Failure {
            message: "Factory HTTP 500".into(),
            uncertain: true,
        })
    };
    let targets_failure = || {
        Err(Failure {
            message: "Invalid target response".into(),
            uncertain: false,
        })
    };
    receive_integrations(&mut app, project, 1, failure());
    assert_eq!(
        app.sync_details.poll_delay(Instant::now()),
        None,
        "Wait for the other request"
    );
    receive_targets(&mut app, project, 1, targets_failure());
    assert_eq!(
        app.sync_details
            .poll_delay(app.sync_details.polled.unwrap()),
        Some(DETAIL_POLL_INTERVAL)
    );
    assert_eq!(
        app.sync_details
            .poll_delay(app.sync_details.polled.unwrap() + DETAIL_POLL_INTERVAL),
        Some(Duration::ZERO)
    );
    assert_eq!(
        app.sync_details.page.as_ref().unwrap().next_before,
        Some(42)
    );
    assert_eq!(app.action_errors.len(), 2);
    assert!(app.action_errors[0]
        .1
        .ends_with("/integrations: Factory HTTP 500"));
    assert!(app.action_errors[1]
        .1
        .ends_with("/local-targets: Invalid target response"));

    let size = egui::vec2(1440.0, 900.0);
    frame(&mut app, size, vec![]);
    let output = frame(&mut app, size, vec![]);
    let retry = crate::tr!("Der Abruf wird wiederholt.");
    let integrations_status = format!(
        "{} {retry}",
        crate::tr!("Integrationsverlauf konnte nicht geladen werden.")
    );
    let targets_status = format!(
        "{} {retry}",
        crate::tr!("Lokale Kopien konnten nicht geladen werden.")
    );
    assert!(shows(&output, &integrations_status));
    assert!(shows(&output, &targets_status));
    assert!(shows(&output, r"C:\work\repo"));

    app.sync_details.request = 2;
    app.sync_details.loading = true;
    app.sync_details.targets_loading = true;
    receive_targets(&mut app, project, 1, targets_failure());
    assert!(
        app.sync_details.targets_loading,
        "A response from the previous request cannot finish the retry"
    );
    receive_integrations(&mut app, project, 2, failure());
    receive_targets(&mut app, project, 2, targets_failure());
    assert_eq!(
        app.action_errors.len(),
        2,
        "Repeated failures do not spam diagnostics"
    );

    app.sync_details.request = 3;
    app.sync_details.loading = true;
    app.sync_details.targets_loading = true;
    receive_integrations(
        &mut app,
        project,
        3,
        Ok(serde_json::from_value(serde_json::json!({"entries": []})).unwrap()),
    );
    receive_targets(
        &mut app,
        project,
        3,
        Ok(wire::TargetPage {
            entries: vec![],
            next: None,
            comparison: None,
        }),
    );
    let output = frame(&mut app, size, vec![]);
    assert!(!shows(&output, &integrations_status));
    assert!(!shows(&output, &targets_status));
    assert!(shows(
        &output,
        crate::tr!("Im Projektmenü eine lokale Kopie einrichten.")
    ));
}
