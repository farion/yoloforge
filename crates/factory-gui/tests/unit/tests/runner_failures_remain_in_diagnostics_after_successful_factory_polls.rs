#[test]
fn runner_failures_remain_in_diagnostics_after_successful_factory_polls() {
    let mut app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    let error = "Lokaler Test-Runner wurde beendet.\nProtokoll: /private/factory-runner.log\n\nError: Konfiguration ungültig";
    let user_error = "Runner kann nicht gestartet werden: Serverversion inkompatibel.";
    app.local_runners_busy = true;
    app.backend.emit_for_test(crate::backend::Event::LocalRunners(crate::local_runners::Report {
        runners: None,
        outcome: crate::local_runners::Outcome::Failed { diagnostic: error.into(), message: Some(user_error.into()) },
    }));
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(!app.local_runners_busy);
    assert!(app.error.is_none());
    assert_eq!(app.action_errors.len(), 1);
    assert_eq!(app.action_errors[0].1, error);
    assert_eq!(app.notices.last().unwrap().0, user_error);
    assert_eq!(app.notices.last().unwrap().2, crate::app::ToastKind::Error);
    assert!(!app.notices.last().unwrap().0.contains("Konfiguration ungültig"));
    app.settings.page = Page::Diagnostics;
    app.query.clear();
    let ctx = app.backend.context().clone();
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 1000.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx)));
    }
    let mut text = vec![];
    for shape in output.unwrap().shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text.contains("Konfiguration ungültig")), "{text:?}");
    assert!(text.iter().any(|text| text.contains("/private/factory-runner.log")));
}

#[test]
fn local_runner_restore_runs_on_startup_and_after_each_factory_reconnection() {
    use crate::backend::Event;
    use std::time::Instant;

    let mut app = fixture();
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.backend.use_manual_snapshots_for_test();
    app.online = false;
    app.connect("http://127.0.0.1:9".into(), "test-runner-start-".repeat(3)).unwrap();
    assert!(app.restore_local_runners_at.is_some());
    assert!(!app.take_due_local_runner_restore(Instant::now()), "startup waits for the Factory");
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    assert!(app.take_due_local_runner_restore(Instant::now()), "startup restores saved local runners");
    assert!(!app.take_due_local_runner_restore(Instant::now()));

    for _ in 0..2 {
        app.backend.emit_for_test(Event::Snapshot(Err("Factory offline".into())));
        app.receive();
        assert!(!app.take_due_local_runner_restore(Instant::now()));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert!(app.take_due_local_runner_restore(Instant::now()), "reconnection restores runners again");
        assert!(!app.take_due_local_runner_restore(Instant::now()));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert!(!app.take_due_local_runner_restore(Instant::now()), "normal updates must not restart restoration");
    }

    app.local_runners_busy = true;
    app.backend.emit_for_test(Event::Snapshot(Err("Factory offline during restore".into())));
    app.receive();
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(!app.take_due_local_runner_restore(Instant::now()), "never run concurrent process operations");
    app.local_runners_busy = false;
    assert!(app.take_due_local_runner_restore(Instant::now()), "reconnection stays scheduled while busy");
}

#[test]
fn runner_start_waits_without_error_and_automatic_restore_retries_for_the_same_factory() {
    use crate::{app::ToastKind, backend::Event, local_runners::{Outcome, Report}};

    let mut app = fixture();
    app.backend.use_manual_snapshots_for_test();
    app.online = false;
    app.connect("http://127.0.0.1:9".into(), "test-runner-start-".repeat(3)).unwrap();
    app.restore_local_runners_at = None;
    app.local_runners_busy = true;
    let started = std::time::Instant::now();
    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None, outcome: Outcome::RetryRestore { server: app.server.clone() },
    }));
    app.receive();
    let retry = app.restore_local_runners_at.unwrap();
    assert!(retry >= started + std::time::Duration::from_secs(5));
    assert!(!app.local_runners_busy);
    assert!(app.notices.is_empty());
    assert!(app.action_errors.is_empty());
    assert!(!app.take_due_local_runner_restore(retry), "Offline restores must wait for a connection");
    app.online = true;
    assert!(!app.take_due_local_runner_restore(started), "A restore must use the retry delay");
    assert!(app.take_due_local_runner_restore(retry));
    assert!(!app.take_due_local_runner_restore(retry), "A scheduled restore must run only once");

    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None, outcome: Outcome::RetryRestore { server: "https://previous.invalid".into() },
    }));
    app.receive();
    assert!(app.restore_local_runners_at.is_none());
    assert!(app.notices.is_empty());

    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None, outcome: Outcome::Waiting("Der Runner wartet auf OpenCode.".into()),
    }));
    app.receive();
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].2, ToastKind::Info);
    assert!(app.action_errors.is_empty());
    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None, outcome: Outcome::ClaudeConsentSaved("Freigabe gespeichert.".into()),
    }));
    app.receive();
    assert!(app.restore_local_runners_at.is_some(), "saving consent automatically schedules activation");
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
    app.backend.emit_for_test(Event::Local(Ok(crate::persistence::LocalConnection {
        runner_ready: false,
        server: "http://127.0.0.1:9".into(),
        token: "isolated-local-factory-test-token-".repeat(2),
        credential_file: std::path::PathBuf::from("fixture-local-token"),
        runner_error: Some(diagnostic.into()),
    })));
    app.receive();
    assert!(app.connection_active(), "A worker failure must not cancel the connection attempt");
    assert!(!app.online, "The connection still needs a successful snapshot");
    assert!(app.dialog.is_none(), "Settings must remain reachable for access repair");

    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(app.online && app.connection_active(), "A healthy Factory remains accessible with an offline Runner");
    assert!(app.error.is_none());
    assert_eq!(app.snapshot.as_ref().unwrap().runners[0].connection, ConnectionState::Unreachable);
    assert!(app.action_errors.iter().any(|(_, error)| error == diagnostic));
    let message = &app.notices.last().unwrap().0;
    assert!(message.contains("Lokale Factory läuft"));
    assert!(!message.contains("401") && !message.contains("Unauthorized"));
}

#[test]
fn startup_only_shows_the_factory_choice_without_a_saved_or_explicit_address() {
    for server in ["", crate::persistence::LOCAL_FACTORY_URL, "https://factory.example"] {
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, server.into(), None, None);
        assert_eq!(matches!(app.dialog, Some(Dialog::Onboarding)), server.is_empty(), "{server}");
        if !server.is_empty() { assert!(matches!(app.dialog, Some(Dialog::Connection { .. }))); }
        assert!(!app.connection_active());
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            assert_eq!(matches!(app.dialog, Some(Dialog::Onboarding)), server.is_empty(), "{server}");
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
            let render = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            for _ in 0..2 {
                let _ = render(&mut app, vec![]);
                let left: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-onboarding-local"))).unwrap();
                let right: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-onboarding-connect"))).unwrap();
                assert!(left.right() < right.left());
                assert_eq!(left.size(), right.size());
                for rect in [left, right] {
                    assert!(rect.left() >= 32.0 && rect.right() <= size.x - 32.0, "{rect:?}");
                    assert!(rect.top() >= 32.0 && rect.bottom() <= size.y - 32.0, "{rect:?}");
                }
            }
            let key = if local { "test-onboarding-local" } else { "test-onboarding-connect" };
            let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(key))).unwrap();
            let pos = rect.center();
            let _ = render(&mut app, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
            ]);
            if local {
                assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
                assert_eq!(ctx.data_mut(|d| d.get_temp::<bool>(egui::Id::new("test-local-factory-started"))), Some(true));
            } else {
                assert!(matches!(app.dialog, Some(Dialog::Connection { .. })));
                let _ = render(&mut app, vec![]);
                let _ = render(&mut app, vec![egui::Event::Key {
                    key: egui::Key::Escape, physical_key: None, pressed: true,
                    repeat: false, modifiers: egui::Modifiers::NONE,
                }]);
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
        if disconnected { app.disconnect(); }
        for index in 0..3 {
            let frame = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
            // egui's first Area sizing pass does not paint its contents.
            if index == 0 { continue; }
            let mut text = vec![];
            for entry in &frame.shapes { shape_text(&entry.shape, &mut text); }
            assert!(text.iter().any(|text| text == "Lokale Factory starten"), "{text:?}");
            assert!(text.iter().any(|text| text == "Mit laufender Factory verbinden"), "{text:?}");
        }
    }
}

#[test]
fn onboarding_cannot_be_dismissed_and_disconnected_header_opens_the_tiles() {
    let mut app = fixture();
    app.online = false;
    app.dialog = None;
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0))),
        events, ..Default::default()
    }, |ctx| {
        app.draw_shell(ctx);
        app.draw_dialog(ctx);
    });
    for _ in 0..2 { let _ = render(&mut app, vec![]); }
    let header: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-header-connect"))).unwrap();
    let _ = render(&mut app, click_events(header.center()));
    assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
    for _ in 0..2 { let _ = render(&mut app, vec![]); }
    assert!(ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect"))).is_none());
    for events in [
        vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true,
            repeat: false, modifiers: egui::Modifiers::NONE,
        }],
        click_events(egui::pos2(5.0, 5.0)),
    ] {
        let _ = render(&mut app, events);
        assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
        let _ = render(&mut app, vec![]);
        assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
    }
}

#[test]
fn local_factory_progress_follows_worker_events_and_waits_for_the_snapshot() {
    use crate::{backend::Event, local_startup::Step};
    let mut app = fixture();
    app.online = false;
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.backend.use_manual_snapshots_for_test();
    app.start_local_factory();
    assert_eq!(app.local_startup.as_ref().unwrap().current, Step::Environment);
    for step in [Step::Server, Step::Access, Step::Runner] {
        app.backend.emit_for_test(Event::LocalProgress(step));
        app.receive();
        assert_eq!(app.local_startup.as_ref().unwrap().current, step);
        assert!(app.local_startup.as_ref().unwrap().connected_at.is_none());
    }
    app.backend.emit_for_test(Event::Local(Ok(crate::persistence::LocalConnection {
        server: crate::persistence::LOCAL_FACTORY_URL.into(),
        token: "x".repeat(32),
        credential_file: "local-test.token".into(),
        runner_ready: true,
        runner_error: None,
    })));
    app.receive();
    assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
    assert_eq!(app.local_startup.as_ref().unwrap().current, Step::Connection);
    assert!(app.local_startup.as_ref().unwrap().connected_at.is_none());
    assert!(!app.online);
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(app.online);
    assert!(app.local_startup.as_ref().unwrap().connected_at.is_some());
}

#[test]
fn local_factory_progress_renders_real_checks_failure_and_retry_without_services() {
    use crate::{backend::Event, local_startup::Step};
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 900.0)] {
        let mut app = fixture();
        app.online = false;
        app.start_local_factory();
        app.backend.emit_for_test(Event::LocalProgress(Step::Access));
        app.backend.emit_for_test(Event::Local(Err("HTTP 401: local access rejected".into())));
        app.receive();
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        for _ in 0..3 { let _ = render(&mut app, vec![]); }
        let output = render(&mut app, vec![]);
        let mut text = vec![];
        for entry in output.shapes { shape_text(&entry.shape, &mut text); }
        for expected in ["HTTP 401: local access rejected", "Erneut versuchen"] {
            assert!(text.iter().any(|text| text == expected), "{expected}: {text:?}");
        }
        if size.y >= 700.0 {
            for expected in ["Lokale Umgebung vorbereitet", "Factory gestartet"] {
                assert!(text.iter().any(|text| text == expected), "{expected}: {text:?}");
            }
        }
        assert!(!text.iter().any(|text| text == "Lokaler Runner bereit" || text == "Mit Factory verbunden"));
        let modal = ctx.memory(|m| m.area_rect(egui::Id::new("factory-dialog"))).unwrap();
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).shrink(30.0).contains_rect(modal), "{modal:?}");
        let retry: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-local-startup-retry"))).unwrap();
        assert!(modal.contains_rect(retry));
        let _ = render(&mut app, click_events(retry.center()));
        let progress = app.local_startup.as_ref().unwrap();
        assert_eq!(progress.current, Step::Environment);
        assert!(progress.error.is_none());
        assert!(progress.runner_warning.is_none());
    }
}

#[test]
fn local_factory_success_closes_automatically_but_runner_failures_require_acknowledgement() {
    use crate::local_startup::{Progress, Step};
    for warning in [None, Some("Runtime path must be owned by this user and private: local".to_owned())] {
        let mut app = fixture();
        app.local_startup = Some(Progress {
            current: Step::Connection,
            connected_at: Some(std::time::Instant::now() - std::time::Duration::from_secs(60)),
            runner_warning: warning.clone(),
            ..Default::default()
        });
        app.dialog = Some(Dialog::LocalFactory);
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        let mut output = egui::FullOutput::default();
        for _ in 0..4 {
            output = render(&mut app, vec![]);
            if warning.is_none() {
                assert!(app.dialog.is_none());
            } else {
                assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
            }
        }
        if warning.is_none() { continue; }
        if let Some(warning) = warning {
            let mut text = vec![];
            for entry in output.shapes { shape_text(&entry.shape, &mut text); }
            assert!(text.iter().any(|text| text == &warning), "{text:?}");
            assert!(text.iter().any(|text| text == "Lokaler Runner noch nicht bereit"));
            assert!(!text.iter().any(|text| text == "Lokaler Runner bereit"));
        }
        let _ = render(&mut app, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
        let _ = render(&mut app, click_events(egui::pos2(5.0, 5.0)));
        assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
        let open: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-local-startup-open"))).unwrap();
        let _ = render(&mut app, click_events(open.center()));
        assert!(app.dialog.is_none());
    }
}

#[test]
fn local_factory_result_footer_stays_close_to_the_list_on_every_frame() {
    use crate::local_startup::{Progress, Step};
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
        let mut app = fixture();
        app.local_startup = Some(Progress {
            current: Step::Connection,
            connected_at: Some(std::time::Instant::now()),
            runner_warning: Some("Runner failed to start".into()),
            ..Default::default()
        });
        app.dialog = Some(Dialog::LocalFactory);
        let ctx = app.backend.context().clone();
        for _ in 0..4 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            let modal = ctx.memory(|memory| memory.area_rect(egui::Id::new("factory-dialog"))).unwrap();
            let (body, open) = ctx.data_mut(|data| (
                data.get_temp::<egui::Rect>(egui::Id::new("test-local-startup-body")).unwrap(),
                data.get_temp::<egui::Rect>(egui::Id::new("test-local-startup-open")).unwrap(),
            ));
            assert!(modal.contains_rect(open), "{modal:?}: {open:?}");
            let gap = open.top() - body.bottom();
            assert!((12.0..=40.0).contains(&gap), "List/button gap {gap}: {body:?}, {open:?}");
            assert!(modal.bottom() - open.bottom() <= 32.0, "{modal:?}: {open:?}");
            // The compact artwork header adds at most 72 pt.
            assert!(modal.height() <= 572.0, "{modal:?}");
        }
    }
}

#[test]
fn factory_dialogs_keep_the_selected_tile_artwork_in_the_header() {
    use crate::local_startup::{Progress, Step};
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
        for local in [true, false] {
            let mut app = fixture();
            if local {
                app.local_startup = Some(Progress {
                    current: Step::Connection,
                    connected_at: Some(std::time::Instant::now()),
                    ..Default::default()
                });
                app.dialog = Some(Dialog::LocalFactory);
            } else {
                app.online = false;
                app.dialog = Some(Dialog::connection("https://factory.example".into()));
            }
            let ctx = app.backend.context().clone();
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| {
                    app.draw_shell(ctx);
                    app.draw_dialog(ctx);
                });
                let (shown_local, artwork) = ctx.data_mut(|data| data.get_temp::<(bool, egui::Rect)>(
                    egui::Id::new("test-factory-dialog-artwork"))).unwrap();
                assert_eq!(shown_local, local);
                let modal = ctx.memory(|memory| memory.area_rect(egui::Id::new("factory-dialog"))).unwrap();
                assert!(modal.contains_rect(artwork), "{modal:?}: {artwork:?}");
                assert!(artwork.width() <= 128.0 && artwork.height() <= 72.0);
                if local {
                    let body: egui::Rect = ctx.data_mut(|data| data.get_temp(
                        egui::Id::new("test-local-startup-body"))).unwrap();
                    assert!(artwork.bottom() < body.top());
                }
            }
        }
    }
}

#[test]
fn local_copy_waiting_is_not_an_error_and_recovery_clears_only_its_own_toast() {
    use crate::{app::ToastKind, backend::Event};
    use factory_protocol::project_sync::{TargetPhase, TargetReport};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let other = ProjectId::new();
    let report = |phase| TargetReport {auto_submit_at_ms:None,
        name: "Desktop".into(), path: "/local/copy".into(),
        commit: (phase == TargetPhase::Current).then(|| "a".repeat(40)), phase,
    };
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Waiting)));
    app.receive();
    assert!(app.notices.is_empty());
    app.notice_error("Unrelated error");
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Unavailable)));
    app.backend.emit_for_test(Event::LocalTarget(other, report(TargetPhase::Unavailable)));
    app.receive();
    assert_eq!(app.notices.iter().filter(|toast| toast.2 == ToastKind::Error).count(), 3);
    // Retry updates must not repeat the same failure on every background pass.
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Syncing)));
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Unavailable)));
    app.receive();
    assert_eq!(app.notices.len(), 3);
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Current)));
    app.receive();
    assert_eq!(app.notices.len(), 2);
    assert!(app.notices.iter().any(|toast| toast.0 == "Unrelated error"));
    app.backend.emit_for_test(Event::LocalTarget(other, report(TargetPhase::Current)));
    app.receive();
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].0, "Unrelated error");
    // A later new failure is reported again after recovery.
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Unavailable)));
    app.receive();
    assert_eq!(app.notices.len(), 2);
}

#[test]
fn local_copy_failure_shows_the_concrete_blocker_without_a_second_generic_toast() {
    use crate::{app::ToastKind,backend::Event};
    use factory_protocol::project_sync::{TargetPhase,TargetReport};
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    app.backend.emit_for_test(Event::LocalSyncFailure(project,"Native Dateisystemüberwachung: permission denied".into()));
    app.backend.emit_for_test(Event::LocalTarget(project,TargetReport {auto_submit_at_ms:None,
        name:"Desktop".into(),path:"/checkout".into(),commit:None,phase:TargetPhase::Unavailable,
    }));
    app.receive();
    assert_eq!(app.notices.len(),1);
    assert_eq!(app.notices[0].0,"Native Dateisystemüberwachung: permission denied");
    assert_eq!(app.notices[0].2,ToastKind::Error);
    app.backend.emit_for_test(Event::LocalTarget(project,TargetReport {auto_submit_at_ms:None,
        name:"Desktop".into(),path:"/checkout".into(),commit:Some("a".repeat(40)),phase:TargetPhase::Current,
    }));
    app.receive();
    assert!(app.notices.is_empty());
}

#[test]
fn connection_overview_disconnects_directly_and_keeps_cached_data() {
    let mut app = fixture();
    app.online = true;
    let cached = app.snapshot.clone().unwrap();
    let settings = serde_json::to_value(&app.settings).unwrap();
    let generation = app.backend.generation;
    assert!(app.connect("http://127.0.0.1:1".into(), String::new()).is_err());
    assert_eq!(app.backend.generation, generation);
    // This response was queued before the explicit disconnect.
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok((*cached).clone())));

    let mut dialog = Dialog::ConnectionInfo;
    let ctx = app.backend.context().clone();
    let mut render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
        events,
        ..Default::default()
    }, |ctx| { dialog.show(ctx, app); });
    let _ = render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    let mut text = vec![];
    for shape in frame.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == "Trennen"));
    assert!(!text.iter().any(|text| text == "Verbinden…" || text == "Lokale Factory" || text == "Zugangstoken"));
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-connection-disconnect"))).unwrap();
    let pos = button.center();
    let _ = render(&mut app, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    app.receive();
    assert!(!app.online);
    assert!(!app.connection_active());
    assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
    assert_eq!(app.backend.generation, generation + 1);
    assert!(Arc::ptr_eq(app.snapshot.as_ref().unwrap(), &cached));
    assert_eq!(serde_json::to_value(&app.settings).unwrap(), settings);
    assert_eq!(app.notices.last().unwrap().0, "Verbindung zur Factory getrennt.");
    let _ = render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    let mut text = vec![];
    for shape in frame.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == "Lokale Factory starten"));
    assert!(text.iter().any(|text| text == "Mit laufender Factory verbinden"));
    assert!(!text.iter().any(|text| text == "Trennen"));
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-onboarding-connect"))).unwrap();
    let pos = button.center();
    let _ = render(&mut app, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    assert!(matches!(app.dialog, Some(Dialog::Connection { .. })));
    let mut connect = app.dialog.take().unwrap();
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
        ..Default::default()
    };
    let _ = ctx.run(input(), |ctx| { connect.show(ctx, &mut app); });
    let frame = ctx.run(input(), |ctx| { connect.show(ctx, &mut app); });
    let mut text = vec![];
    for shape in frame.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == "Serveradresse (HTTPS oder Loopback)"));
    assert!(text.iter().any(|text| text == "Zugangstoken"));
    assert!(text.iter().any(|text| text == "Verbinden"));
    assert!(!text.iter().any(|text| text.contains("Einladung") || text == "Lokale Factory" || text == "Trennen"));
}

#[test]
fn connection_changes_stay_quiet_and_preserve_cached_data() {
    use crate::backend::Event;
    use std::time::{Duration, Instant};

    let mut app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    let runner_id = snapshot.runners[0].id;
    let command = snapshot.commands[0].id;
    app.instances.push(OpenCodeInstance {
        id: "cached-instance".into(),
        runner_id,
        commands: vec![command],
        observed_unix_ms: 1,
    });
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    assert!(app.online);
    assert!(app.notices.is_empty(), "A normal startup should be quiet");

    for error in ["Serverfehler eins", "Serverfehler zwei"] {
        app.backend.emit_for_test(Event::Snapshot(Err(error.into())));
        app.receive();
    }
    assert!(!app.online);
    assert!(app.snapshot.is_some());
    assert_eq!(app.instances.len(), 1);
    assert!(app.notices.is_empty(), "Automatic reconnects do not need a toast");
    assert_eq!(app.error.as_deref(), Some("Serverfehler zwei"));

    let ctx = app.backend.context().clone();
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 750.0))),
        ..Default::default()
    };
    app.client_error = Some("Client-Diagnosedetail".into());
    app.instance_error = Some("Instanz-Diagnosedetail".into());
    for page in [Page::Overview, Page::Infrastructure, Page::Sessions] {
        app.settings.page = page;
        let frame = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        for shape in frame.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|s| s == "Nicht verbunden"));
        assert!(!text.iter().any(|s| s.contains("Serverfehler")
            || s.contains("Diagnosedetail")
            || s.contains("letzter Stand")
            || s.contains("Offline —")
            || s.contains("Präsenz nicht verfügbar")), "{page:?}: {text:?}");
    }

    for _ in 0..2 {
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
    }
    assert!(app.online);
    assert!(app.notices.is_empty(), "Automatic recovery stays quiet");
    assert!(app.error.is_none());

    app.updated = Some(Instant::now() - Duration::from_secs(11));
    let _ = ctx.run(input(), |ctx| app.update(ctx));
    assert!(app.online, "A slow snapshot must not force the GUI offline");
    app.backend.emit_for_test(Event::Snapshot(Err("Verbindungsversuch fehlgeschlagen".into())));
    app.receive();
    assert!(!app.online);
    assert!(app.notices.is_empty(), "Connection status belongs in the header, not a toast");
}

#[test]
fn task_history_dialog_opens_the_associated_opencode_tab() {
    let mut app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let root = snapshot.commands[0].session_root();
    let execution = snapshot.commands[0].id;
    let ticket = snapshot.tickets[0].id;
    app.view_task(ticket);
    let mut dialog = app.dialog.take().unwrap();
    let Dialog::Task(task) = &dialog else { panic!("expected task dialog"); };
    let button_id = egui::Id::new(("test-task-dialog-opencode", task.id));
    let ctx = app.backend.context().clone();
    let mut closed = false;
    let mut render = |events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))),
        events,
        ..Default::default()
    }, |ctx| { closed = dialog.show(ctx, &mut app); });
    let _ = render(vec![]);
    let _ = render(vec![]);
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(button_id)).unwrap();
    let pos = button.center();
    let _ = render(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    assert!(closed);
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(execution));
}

