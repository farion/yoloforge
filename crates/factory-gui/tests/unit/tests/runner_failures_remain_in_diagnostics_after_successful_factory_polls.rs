#[test]
fn runner_failures_remain_in_diagnostics_after_successful_factory_polls() {
    let mut app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    let error = "Lokaler Test-Runner wurde beendet.\nProtokoll: /private/factory-runner.log\n\nError: Konfiguration ungültig";
    let user_error = "Runner kann nicht gestartet werden: Serverversion inkompatibel.";
    app.local_runners_busy = true;
    app.backend
        .emit_for_test(crate::backend::Event::LocalRunners(
            crate::local_runners::Report {
                runners: None,
                outcome: crate::local_runners::Outcome::Failed {
                    diagnostic: error.into(),
                    message: Some(user_error.into()),
                },
            },
        ));
    app.backend
        .emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(!app.local_runners_busy);
    assert!(app.error.is_none());
    assert_eq!(app.action_errors.len(), 1);
    assert_eq!(app.action_errors[0].1, error);
    assert_eq!(app.notices.last().unwrap().0, user_error);
    assert_eq!(app.notices.last().unwrap().2, crate::app::ToastKind::Error);
    assert!(!app
        .notices
        .last()
        .unwrap()
        .0
        .contains("Konfiguration ungültig"));
    app.settings.page = Page::Diagnostics;
    app.query.clear();
    let mut output = None;
    for _ in 0..4 {
        output = Some(shell_frame(&mut app, egui::vec2(1360.0, 1000.0), vec![]));
    }
    let text = frame_text(&output.unwrap());
    assert!(
        text.iter()
            .any(|text| text.contains("Konfiguration ungültig")),
        "{text:?}"
    );
    assert!(text
        .iter()
        .any(|text| text.contains("/private/factory-runner.log")));
}

#[test]
fn local_runner_restore_runs_on_startup_and_after_each_factory_reconnection() {
    use crate::backend::Event;
    use std::time::Instant;

    let mut app = fixture();
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.backend.use_manual_snapshots_for_test();
    app.online = false;
    app.connect("http://127.0.0.1:9".into(), "test-runner-start-".repeat(3))
        .unwrap();
    assert!(app.restore_local_runners_at.is_some());
    assert!(
        !app.take_due_local_runner_restore(Instant::now()),
        "startup waits for the Factory"
    );
    app.backend
        .emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    assert!(
        app.take_due_local_runner_restore(Instant::now()),
        "startup restores saved local runners"
    );
    assert!(!app.take_due_local_runner_restore(Instant::now()));

    for _ in 0..2 {
        app.backend
            .emit_for_test(Event::Snapshot(Err("Factory offline".into())));
        app.receive();
        assert!(!app.take_due_local_runner_restore(Instant::now()));
        app.backend
            .emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert!(
            app.take_due_local_runner_restore(Instant::now()),
            "reconnection restores runners again"
        );
        assert!(!app.take_due_local_runner_restore(Instant::now()));
        app.backend
            .emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert!(
            !app.take_due_local_runner_restore(Instant::now()),
            "normal updates must not restart restoration"
        );
    }

    app.local_runners_busy = true;
    app.backend.emit_for_test(Event::Snapshot(
        Err("Factory offline during restore".into()),
    ));
    app.receive();
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(
        !app.take_due_local_runner_restore(Instant::now()),
        "never run concurrent process operations"
    );
    app.local_runners_busy = false;
    assert!(
        app.take_due_local_runner_restore(Instant::now()),
        "reconnection stays scheduled while busy"
    );
}

#[test]
fn runner_start_waits_without_error_and_automatic_restore_retries_for_the_same_factory() {
    use crate::{
        app::ToastKind,
        backend::Event,
        local_runners::{Outcome, Report},
    };

    let mut app = fixture();
    app.backend.use_manual_snapshots_for_test();
    app.online = false;
    app.connect("http://127.0.0.1:9".into(), "test-runner-start-".repeat(3))
        .unwrap();
    app.restore_local_runners_at = None;
    app.local_runners_busy = true;
    let started = std::time::Instant::now();
    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None,
        outcome: Outcome::RetryRestore {
            server: app.server.clone(),
        },
    }));
    app.receive();
    let retry = app.restore_local_runners_at.unwrap();
    assert!(retry >= started + std::time::Duration::from_secs(5));
    assert!(!app.local_runners_busy);
    assert!(app.notices.is_empty());
    assert!(app.action_errors.is_empty());
    assert!(
        !app.take_due_local_runner_restore(retry),
        "Offline restores must wait for a connection"
    );
    app.online = true;
    assert!(
        !app.take_due_local_runner_restore(started),
        "A restore must use the retry delay"
    );
    assert!(app.take_due_local_runner_restore(retry));
    assert!(
        !app.take_due_local_runner_restore(retry),
        "A scheduled restore must run only once"
    );

    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None,
        outcome: Outcome::RetryRestore {
            server: "https://previous.invalid".into(),
        },
    }));
    app.receive();
    assert!(app.restore_local_runners_at.is_none());
    assert!(app.notices.is_empty());

    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None,
        outcome: Outcome::Waiting("Der Runner wartet auf OpenCode.".into()),
    }));
    app.receive();
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].2, ToastKind::Info);
    assert!(app.action_errors.is_empty());
    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None,
        outcome: Outcome::ClaudeConsentSaved("Freigabe gespeichert.".into()),
    }));
    app.receive();
    assert!(
        app.restore_local_runners_at.is_some(),
        "saving consent automatically schedules activation"
    );
    assert!(app.take_due_local_runner_restore(std::time::Instant::now()));
    assert!(app.action_errors.is_empty());
}

#[test]
fn healthy_local_factory_stays_accessible_when_its_runner_fails() {
    use crate::backend::Event;

    let mut app = fixture();
    let mut snapshot = app.snapshot.as_deref().unwrap().clone();
    snapshot.runners[0].connection = ConnectionState::Unreachable;
    app.backend.use_manual_snapshots_for_test();
    app.online = false;
    app.dialog = Some(Dialog::LocalFactory);
    let diagnostic = "Factory-Modellzugang nicht verfügbar: HTTP 401 Unauthorized";
    app.backend
        .emit_for_test(Event::Local(Ok(crate::persistence::LocalConnection {
            runner_ready: false,
            server: "http://127.0.0.1:9".into(),
            token: "isolated-local-factory-test-token-".repeat(2),
            credential_file: std::path::PathBuf::from("fixture-local-token"),
            runner_error: Some(diagnostic.into()),
        })));
    app.receive();
    assert!(
        app.connection_active(),
        "A worker failure must not cancel the connection attempt"
    );
    assert!(
        !app.online,
        "The connection still needs a successful snapshot"
    );
    assert!(
        app.dialog.is_none(),
        "Settings must remain reachable for access repair"
    );

    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(
        app.online && app.connection_active(),
        "A healthy Factory remains accessible with an offline Runner"
    );
    assert!(app.error.is_none());
    assert_eq!(
        app.snapshot.as_ref().unwrap().runners[0].connection,
        ConnectionState::Unreachable
    );
    assert!(app
        .action_errors
        .iter()
        .any(|(_, error)| error == diagnostic));
    let message = &app.notices.last().unwrap().0;
    assert!(message.contains("Lokale Factory läuft"));
    assert!(!message.contains("401") && !message.contains("Unauthorized"));
}

#[test]
fn startup_only_shows_the_factory_choice_without_a_saved_or_explicit_address() {
    for server in [
        "",
        crate::persistence::LOCAL_FACTORY_URL,
        "https://factory.example",
    ] {
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, server.into(), None, None);
        assert_eq!(
            matches!(app.dialog, Some(Dialog::Onboarding)),
            server.is_empty(),
            "{server}"
        );
        if !server.is_empty() {
            assert!(matches!(app.dialog, Some(Dialog::Connection { .. })));
        }
        assert!(!app.connection_active());
        for _ in 0..3 {
            let _ = ctx.run(frame_input(egui::vec2(900.0, 700.0), vec![]), |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            assert_eq!(
                matches!(app.dialog, Some(Dialog::Onboarding)),
                server.is_empty(),
                "{server}"
            );
        }
    }
}

#[test]
fn onboarding_tiles_fit_and_open_the_selected_flow() {
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 900.0)] {
        for local in [false, true] {
            let mut app = fixture();
            app.online = false;
            app.dialog = Some(Dialog::Onboarding);
            let ctx = app.backend.context().clone();
            let render = |app: &mut App, events| {
                ctx.run(frame_input(size, events), |ctx| {
                    app.draw_shell(ctx);
                    app.draw_dialog(ctx);
                })
            };
            for _ in 0..2 {
                let _ = render(&mut app, vec![]);
                let left: egui::Rect = ctx
                    .data_mut(|d| d.get_temp(egui::Id::new("test-onboarding-local")))
                    .unwrap();
                let right: egui::Rect = ctx
                    .data_mut(|d| d.get_temp(egui::Id::new("test-onboarding-connect")))
                    .unwrap();
                assert!(left.right() < right.left());
                assert_eq!(left.size(), right.size());
                for rect in [left, right] {
                    assert!(
                        rect.left() >= 32.0 && rect.right() <= size.x - 32.0,
                        "{rect:?}"
                    );
                    assert!(
                        rect.top() >= 32.0 && rect.bottom() <= size.y - 32.0,
                        "{rect:?}"
                    );
                }
            }
            let key = if local {
                "test-onboarding-local"
            } else {
                "test-onboarding-connect"
            };
            let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(key))).unwrap();
            let pos = rect.center();
            let _ = render(
                &mut app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            if local {
                assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
                assert_eq!(
                    ctx.data_mut(
                        |d| d.get_temp::<bool>(egui::Id::new("test-local-factory-started"))
                    ),
                    Some(true)
                );
            } else {
                assert!(matches!(app.dialog, Some(Dialog::Connection { .. })));
                let _ = render(&mut app, vec![]);
                let _ = render(
                    &mut app,
                    vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
                assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
            }
        }
    }
}

#[test]
fn onboarding_survives_offline_shell_after_startup_and_disconnect() {
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, String::new(), None, None);
    for disconnected in [false, true] {
        if disconnected {
            app.disconnect();
        }
        for index in 0..3 {
            let frame = ctx.run(frame_input(egui::vec2(900.0, 700.0), vec![]), |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
            // egui's first Area sizing pass does not paint its contents.
            if index == 0 {
                continue;
            }
            let text = frame_text(&frame);
            assert!(
                text.iter().any(|text| text == "Lokale Factory starten"),
                "{text:?}"
            );
            assert!(
                text.iter()
                    .any(|text| text == "Mit laufender Factory verbinden"),
                "{text:?}"
            );
        }
    }
}

#[test]
fn onboarding_cannot_be_dismissed_and_disconnected_header_opens_the_tiles() {
    let mut app = fixture();
    app.online = false;
    app.dialog = None;
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1000.0, 800.0), events), |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        })
    };
    for _ in 0..2 {
        let _ = render(&mut app, vec![]);
    }
    let header: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new("test-header-connect")))
        .unwrap();
    let _ = render(&mut app, click_events(header.center()));
    assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
    for _ in 0..2 {
        let _ = render(&mut app, vec![]);
    }
    assert!(ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect")))
        .is_none());
    for events in [
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        click_events(egui::pos2(5.0, 5.0)),
    ] {
        let _ = render(&mut app, events);
        assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
        let _ = render(&mut app, vec![]);
        assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
    }
}
