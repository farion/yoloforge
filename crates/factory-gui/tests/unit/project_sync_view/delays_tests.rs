use super::*;
use serde_json::json;

fn render(draw: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
    let ctx = egui::Context::default();
    let mut draw = draw;
    ctx.run(
        crate::tests::frame_input(egui::vec2(1000.0, 900.0), vec![]),
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(ui));
        },
    )
}

fn view(source: &str, command: CommandId) -> wire::StatusView {
    serde_json::from_value(json!({
        "boot_id": BootId::new(),
        "state": null,
        "runners": [],
        "delays": [
            {
                "source": source, "integration": 41, "command": command,
                "blocker": "Runner Linux resolves src/app.rs from submission 40",
                "retry_at_ms": 1500
            },
            {
                "source": "other-device", "integration": 99, "command": null,
                "blocker": "unrelated checkout is busy", "retry_at_ms": null
            }
        ]
    }))
    .unwrap()
}

#[test]
fn target_delay_uses_only_its_submission_and_actual_causing_job() {
    let command = CommandId::new();
    let view = view("desktop/device", command);
    let output = render(|ui| target(ui, Some(&view), "desktop/device", true));
    let text = crate::tests::frame_text(&output).join("\n");
    assert!(text.contains("41"));
    assert!(text.contains("Runner Linux resolves src/app.rs from submission 40"));
    assert!(text.contains(&command.to_string()));
    assert!(!text.contains("unrelated checkout"));
    assert_eq!(
        status(Some(&view), "desktop/device", Status::Current),
        Status::IntegrationWaiting
    );
    assert_eq!(
        status(Some(&view), "desktop/device", Status::Syncing),
        Status::Syncing
    );
    assert_eq!(
        status(Some(&view), "desktop/device", Status::Offline),
        Status::Offline
    );
    assert_eq!(
        status(Some(&view), "another-source", Status::Current),
        Status::Current
    );
    let offline = render(|ui| target(ui, Some(&view), "desktop/device", false));
    assert!(!crate::tests::frame_text(&offline)
        .join("\n")
        .contains("resolves"));
}

#[test]
fn retry_countdown_uses_backend_deadline_and_does_not_invent_new_deadlines() {
    let view = view("desktop/device", CommandId::new());
    let delay = &view.delays[0];
    let output = render(|ui| show(ui, delay, 200));
    assert!(crate::tests::frame_text(&output).contains(&crate::tr!("Neuer Versuch in {} s.", 2)));
    let output = render(|ui| show(ui, delay, 1500));
    assert!(crate::tests::frame_text(&output)
        .contains(&crate::tr!("Warte auf nächsten automatischen Versuch.").to_owned()));
}

#[test]
fn delays_remain_visible_with_cli_off_and_disappear_after_resolution() {
    let (mut app, project) = crate::tests::project_fixture();
    app.settings.page = crate::model::Page::Synchronization;
    let desktop = RequestId::new();
    let snapshot = app.fixture_snapshot_mut();
    snapshot.server_capabilities.extend([
        wire::STATUS_CAPABILITY.into(),
        wire::TARGETS_CAPABILITY.into(),
    ]);
    let mut view = view(&format!("desktop/{desktop}"), CommandId::new());
    view.boot_id = snapshot.boot_id;
    view.state = Some(wire::State {
        head: Some("a".repeat(40)),
        ..Default::default()
    });
    view.copies = Some(
        serde_json::from_value(json!({
            "entries": [{
                "desktop": desktop, "name": "Desktop", "path": "/checkout",
                "commit": "b".repeat(40), "phase": "waiting", "seen_ms": 1,
                "connected": true
            }], "next": null
        }))
        .unwrap(),
    );
    app.sync_status.scope = scope(&app);
    app.sync_status.view = Some(view);
    assert!(!app.settings.sync_live_cli);
    assert_eq!(
        super::super::navigation::summary(&app),
        Status::IntegrationWaiting
    );
    let output = render(|ui| super::super::panel::show(ui, &mut app));
    assert!(crate::tests::frame_text(&output)
        .join("\n")
        .contains("Runner Linux resolves src/app.rs from submission 40"));
    app.sync_status.view.as_mut().unwrap().delays.clear();
    let output = render(|ui| super::super::panel::show(ui, &mut app));
    assert!(!crate::tests::frame_text(&output)
        .join("\n")
        .contains("resolves"));
    assert_eq!(app.settings.project, Some(project));
}

#[test]
fn explicit_offline_target_overrides_transport_presence_and_active_phase() {
    let (mut app, _) = crate::tests::project_fixture();
    let desktop = RequestId::new();
    let target: wire::LocalTarget = serde_json::from_value(json!({
        "desktop": desktop, "name": "Desktop", "path": "/checkout",
        "commit": null, "phase": "syncing", "seen_ms": 1, "connected": false
    }))
    .unwrap();
    app.backend.desktop_id = Some(desktop);
    assert!(!target_connected(&app, &target));
    assert_eq!(
        target_status(&target, &wire::State::default(), false),
        Status::Offline
    );
}
