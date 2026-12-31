use super::*;

#[test]
fn follow_up_save_asks_before_archiving_and_cancel_keeps_chat_open() {
    for success in [true, false] {
        for draft in [true, false] {
            let mut app = crate::tests::fixture();
            let direct = CommandId::new();
            app.settings.pending.push(PendingWrite {
                import_existing: false,
                local_copy_path: None,
                id: 41,
                server: app.server.clone(),
                method: "POST".into(),
                path: format!("/v1/directs/{direct}/finish/intent/none/without-changes"),
                body: serde_json::json!({"submission":{"draft":draft}}),
                label: "Test".into(),
            });
            let result = if success {
                Ok(serde_json::json!({}))
            } else {
                Err(Failure {
                    message: "rejected".into(),
                    uncertain: false,
                })
            };
            app.backend.emit_for_test(Event::Request(41, result));
            app.receive();
            assert_eq!(
                app.pending_chat_archive_questions.len(),
                usize::from(success)
            );
            assert!(
                app.settings.pending.is_empty(),
                "Saving never submits an archive request"
            );
            let ctx = app.backend.context().clone();
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
            if success {
                let path = format!("/v1/directs/{direct}/archive");
                assert!(matches!(app.dialog, Some(Dialog::Form(ref form))
                    if form.path == path && form.body["archived"] == true && form.request.is_none()));
                assert!(app.pending_chat_archive_questions.is_empty());
                for _ in 0..3 {
                    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
                }
                let cancel = ctx
                    .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-confirmation-cancel")))
                    .unwrap();
                let _ = ctx.run(
                    egui::RawInput {
                        events: crate::tests::click_events(cancel.center()),
                        ..Default::default()
                    },
                    |ctx| app.draw_dialog(ctx),
                );
                assert!(app.dialog.is_none());
                app.settings =
                    serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
                app.pending_chat_archive_questions
                    .push((app.server.clone(), direct));
                let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
            }
            assert!(app.dialog.is_none());
            assert!(app.settings.pending.is_empty());
            let other = CommandId::new();
            app.pending_chat_archive_questions
                .push((app.server.clone(), other));
            let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
            assert!(matches!(app.dialog, Some(Dialog::Form(ref form))
                if form.path == format!("/v1/directs/{other}/archive")));
        }
    }
}

#[test]
fn closing_archived_chat_preserves_active_neighbor_and_other_archive_questions() {
    let mut app = crate::tests::fixture();
    let project = ProjectId::new();
    let archived = CommandId::new();
    let active = CommandId::new();
    app.open_direct_tab(project, archived, None, "A".into());
    app.open_direct_tab(project, active, None, "B".into());
    let other = ("other-server".to_owned(), archived);
    app.pending_chat_archive_questions = vec![(app.server.clone(), archived), other.clone()];
    assert!(app.close_direct_tab(archived));
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(active));
    assert_eq!(app.pending_chat_archive_questions, vec![other]);
}

#[test]
fn follow_up_archive_question_waits_for_existing_dialog_and_its_own_server() {
    let mut app = crate::tests::fixture();
    let direct = CommandId::new();
    app.pending_chat_archive_questions
        .push(("other-server".into(), direct));
    app.dialog = Some(Dialog::task(app.server.clone(), ProjectId::new(), None));
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
    assert!(matches!(app.dialog, Some(Dialog::Task(_))));
    app.dialog = None;
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
    assert!(
        app.dialog.is_none(),
        "Never archive a chat on a different Factory"
    );
    app.pending_chat_archive_questions[0].0 = app.server.clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_dialog(ctx));
    assert!(matches!(app.dialog, Some(Dialog::Form(_))));
}

#[test]
fn follow_up_link_is_consumed_only_on_success_even_after_its_dialog_closes() {
    for result in [
        Ok(serde_json::json!({})),
        Err(Failure {
            message: "rejected".into(),
            uncertain: false,
        }),
        Err(Failure {
            message: "timeout".into(),
            uncertain: true,
        }),
    ] {
        let mut app = crate::tests::fixture();
        let key = (app.server.clone(), CommandId::new(), "answer".to_owned());
        app.settings.pending_direct_actions.insert(41, key.clone());
        app.settings =
            serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
        app.dialog = None;
        let success = result.is_ok();
        let retry = result.as_ref().is_err_and(|e| e.uncertain);
        app.backend.emit_for_test(Event::Request(41, result));
        app.receive();
        assert_eq!(app.settings.executed_direct_actions.contains(&key), success);
        assert_eq!(app.settings.pending_direct_actions.contains_key(&41), retry);
        if retry {
            app.backend
                .emit_for_test(Event::Request(41, Ok(serde_json::json!({}))));
            app.receive();
            assert!(app.settings.executed_direct_actions.contains(&key));
            assert!(app.settings.pending_direct_actions.is_empty());
        }
    }
}

#[test]
fn automatic_write_recovery_has_no_toast_but_rejection_does() {
    let target = RequestId::new();
    for (method, path) in [
        ("POST", format!("/v1/tasks/{target}/edit")),
        ("POST", format!("/v1/tasks/{target}/return-to-draft")),
        ("POST", format!("/v1/tasks/{target}/action")),
        ("POST", format!("/v1/tasks/{target}/retry")),
        ("POST", format!("/v1/tasks/{target}/accept-solution")),
        ("POST", format!("/v1/tasks/{target}/discussion")),
        ("POST", format!("/v1/tasks/{target}/discussion-prompt")),
        ("POST", format!("/v1/tasks/{target}/implementation-prompt")),
        ("DELETE", format!("/v1/tasks/{target}")),
        ("POST", format!("/v1/commands/{target}/manual")),
        ("POST", format!("/v1/commands/{target}/steer-prompt")),
        ("POST", format!("/v1/commands/{target}/interrupt")),
        ("POST", format!("/v1/commands/{target}/prompt")),
        ("POST", "/v1/directs".into()),
        ("POST", format!("/v1/questions/{target}/answer")),
        ("POST", format!("/v1/projects/{target}/pause")),
        ("DELETE", format!("/v1/projects/{target}")),
        ("PATCH", format!("/v1/projects/{target}")),
    ] {
        let mut app = crate::tests::fixture();
        let body = serde_json::json!({"request_id": RequestId::new()});
        app.settings.pending.push(PendingWrite {
            import_existing: false,
            local_copy_path: None,
            id: 41,
            server: app.server.clone(),
            method: method.into(),
            path: path.clone(),
            body: body.clone(),
            label: "Test".into(),
        });
        for _ in 0..2 {
            app.in_flight.insert(41);
            app.backend.emit_for_test(Event::Request(
                41,
                Err(Failure {
                    message: "timeout".into(),
                    uncertain: true,
                }),
            ));
            app.receive();
            assert!(
                app.notices.is_empty(),
                "{method} {path}: recovery must be silent"
            );
            assert_eq!(app.settings.pending[0].body, body);
            assert!(app.delivery_retry_after.contains_key(&41));
        }
        app.backend.emit_for_test(Event::Request(
            41,
            Err(Failure {
                message: "request rejected".into(),
                uncertain: false,
            }),
        ));
        app.receive();
        assert_eq!(
            app.notices.len(),
            1,
            "{method} {path}: show the actual failure"
        );
        assert_eq!(app.notices[0].2, ToastKind::Error);
        assert!(app.settings.pending.is_empty());
        assert!(!app.delivery_retry_after.contains_key(&41));
    }
}

#[test]
fn remembered_local_choice_restarts_without_services_and_disconnect_stops_restoration() {
    for remembered in [None, Some(true), Some(false)] {
        let mut app = crate::tests::fixture();
        app.server = crate::persistence::LOCAL_FACTORY_URL.into();
        app.dialog = None;
        assert!(
            !app.resume_local_factory(true, remembered),
            "An explicit server overrides saved choices"
        );
        let starts = app.resume_local_factory(false, remembered);
        assert_eq!(starts, remembered != Some(false));
        if starts {
            assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
            assert_eq!(
                app.local_startup.as_ref().unwrap().current,
                crate::local_startup::Step::Environment
            );
            app.disconnect();
            app.settings.apply_remembered_factory(
                crate::persistence::RememberedConnection::Disconnected(()),
            );
            app.server = app.settings.startup_server(String::new());
            assert!(!app.resume_local_factory(false, None));
            assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
        }
    }
}

#[test]
fn uncertain_delivery_retries_without_another_snapshot() {
    let mut app = crate::tests::fixture();
    let body = serde_json::json!({"request_id": RequestId::new(), "prompt": "keep"});
    app.settings.pending.push(PendingWrite {
        import_existing: false,
        local_copy_path: None,
        id: 41,
        server: app.server.clone(),
        method: "POST".into(),
        path: "/v1/tasks".into(),
        body: body.clone(),
        label: "Intent".into(),
    });
    app.in_flight.insert(41);
    app.backend.emit_for_test(Event::Request(
        41,
        Err(Failure {
            message: "timeout".into(),
            uncertain: true,
        }),
    ));
    app.receive();
    assert!(!app.in_flight.contains(&41));
    assert!(app.delivery_retry_after[&41] > Instant::now());
    app.reconcile_deliveries(Instant::now(), false);
    assert!(!app.in_flight.contains(&41));
    app.delivery_retry_after.insert(41, Instant::now());
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.update(ctx));
    assert!(app.in_flight.contains(&41));
    assert_eq!(app.settings.pending[0].id, 41);
    assert_eq!(app.settings.pending[0].body, body);
}

#[test]
fn model_task_delivery_retries_the_original_nested_request_after_timeout_or_restart() {
    for (restart, size) in [
        (false, egui::vec2(820.0, 560.0)),
        (true, egui::vec2(820.0, 560.0)),
        (false, egui::vec2(1360.0, 900.0)),
        (true, egui::vec2(1360.0, 900.0)),
    ] {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let request_id = RequestId::new();
        let body = serde_json::json!({
            "submission": {
                "task": {
                    "request_id": request_id,
                    "project_id": project,
                    "id": null,
                    "expected_revision": 0,
                    "prompt": "Entwurf nach Windows-Timeout erhalten",
                    "images": []
                },
                "draft": false,
                "files": []
            },
            "implementer": null,
            "local_mcps": []
        });
        let pending = PendingWrite {
            import_existing: false,
            local_copy_path: None,
            id: 41,
            server: app.server.clone(),
            method: "POST".into(),
            path: "/v1/tasks/submit-with-model".into(),
            body: body.clone(),
            label: "Intent".into(),
        };
        app.settings.pending.push(pending);
        if restart {
            // Reload just the durable state; no in-memory failure or timer survives.
            app.settings =
                serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
        } else {
            app.in_flight.insert(41);
            app.backend.emit_for_test(Event::Request(
                41,
                Err(Failure {
                    message: "timeout".into(),
                    uncertain: true,
                }),
            ));
            app.receive();
            assert!(!app.in_flight.contains(&41));
            app.delivery_retry_after.insert(41, Instant::now());
        }
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.update(ctx));
        assert!(app.in_flight.contains(&41), "restart={restart}");
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].id, 41);
        assert_eq!(app.settings.pending[0].body, body);
        assert_eq!(
            app.settings.pending[0].body["submission"]["task"]["request_id"],
            serde_json::json!(request_id)
        );
        let mut dialog = crate::dialogs::Dialog::task(app.server.clone(), project, None);
        let crate::dialogs::Dialog::Task(task) = &mut dialog else {
            unreachable!()
        };
        task.draft.prompt = body["submission"]["task"]["prompt"]
            .as_str()
            .unwrap()
            .into();
        let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
            assert!(!dialog.show(ctx, &mut app));
        });
        let crate::dialogs::Dialog::Task(task) = &dialog else {
            unreachable!()
        };
        assert_eq!(
            task.request,
            Some(41),
            "Reopening must follow the original submission"
        );
        let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
        ticket.id = TicketId::new();
        app.backend
            .emit_for_test(Event::Request(41, Ok(serde_json::json!(ticket))));
        app.receive();
        assert!(
            app.settings.pending.is_empty(),
            "A receipt must release the form lock"
        );
        assert!(!app.in_flight.contains(&41));
        let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
            assert!(
                dialog.show(ctx, &mut app),
                "The confirmed dialog must close"
            );
        });
    }
}

#[test]
fn reconnect_reconciles_the_same_journal_entry_and_never_another_factory() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.server = "https://bound.example".into();
    let body = serde_json::json!({"request_id": RequestId::new(), "prompt": "keep"});
    for (id, server) in [
        (41, app.server.clone()),
        (42, "https://other.example".into()),
    ] {
        app.settings.pending.push(PendingWrite {
            import_existing: false,
            local_copy_path: None,
            id,
            server,
            method: "POST".into(),
            path: "/v1/tasks".into(),
            body: body.clone(),
            label: "Intent".into(),
        });
    }
    app.online = false;
    app.reconcile_deliveries(Instant::now(), true);
    assert!(app.in_flight.is_empty());
    app.backend
        .emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    assert_eq!(app.in_flight, BTreeSet::from([41]));
    app.backend.emit_for_test(Event::Request(
        41,
        Err(Failure {
            message: "network".into(),
            uncertain: true,
        }),
    ));
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(
        app.in_flight.is_empty(),
        "normal snapshots respect the retry delay"
    );
    app.reconcile_deliveries(Instant::now(), true);
    assert_eq!(app.in_flight, BTreeSet::from([41]));
    assert_eq!(app.settings.pending[0].body, body);
    app.backend
        .emit_for_test(Event::Request(41, Ok(serde_json::json!({}))));
    app.receive();
    assert_eq!(
        app.settings
            .pending
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>(),
        vec![42]
    );
}

#[test]
fn only_a_confirmed_snapshot_replaces_the_saved_factory_and_token_reference() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.settings.server = "https://old.example".into();
    app.settings.credential_file = Some("old.token".into());
    app.server = "https://remote.example".into();
    app.online = false;
    app.backend.connect(&app.server, &"x".repeat(32)).unwrap();
    app.pending_credential = Some(ConnectionCredential::Existing("remote.token".into()));

    app.backend
        .emit_for_test(Event::Snapshot(Err("not connected".into())));
    app.receive();
    assert_eq!(app.settings.server, "https://old.example");
    assert_eq!(
        app.settings.credential_file.as_deref(),
        Some(std::path::Path::new("old.token"))
    );
    assert!(
        app.connection_active(),
        "initial network failures must keep automatic reconnects active"
    );
    assert!(app.pending_credential.is_some());

    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert_eq!(app.settings.server, app.server);
    assert_eq!(
        app.settings.credential_file.as_deref(),
        Some(std::path::Path::new("remote.token"))
    );
    app.disconnect();
    assert_eq!(app.settings.server, "https://remote.example");
    assert!(app.settings.credential_file.is_some());
}

#[test]
fn rejected_startup_credentials_stop_retries_without_replacing_saved_credentials() {
    let mut app = crate::tests::fixture();
    app.online = false;
    app.backend.use_manual_snapshots_for_test();
    app.connect_with_credential(
        "https://remote.example".into(),
        "x".repeat(32),
        Some("rejected.token".into()),
    )
    .unwrap();
    assert!(app.connecting);
    app.backend
        .emit_for_test(Event::SnapshotAuthRejected("HTTP 401".into()));
    app.receive();
    assert!(!app.connection_active());
    assert!(app.pending_credential.is_none());
    assert!(!app.connecting);
    assert_eq!(app.error.as_deref(), Some("HTTP 401"));
    assert!(
        matches!(&app.dialog, Some(Dialog::Connection { server, .. }) if server == "https://remote.example")
    );
    assert!(app.notices.iter().any(|toast| toast.2 == ToastKind::Action
        && toast.0 == crate::tr!("Die Factory hat den Zugang abgelehnt. Bitte im Verbindungsdialog einen gültigen Zugangstoken eingeben.")));
    assert!(app
        .gui_log
        .iter()
        .any(|(_, level, line)| *level == Severity::Error && line.contains("HTTP 401")));
}

#[test]
fn gui_log_tracks_factory_connection_lifecycle_without_repeating_normal_snapshots() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.online = false;
    app.backend.use_manual_snapshots_for_test();
    let token = "sensitive-test-token-not-for-the-log";
    app.connect_with_credential(
        "https://factory.example".into(),
        token.into(),
        Some("test.token".into()),
    )
    .unwrap();
    app.backend
        .emit_for_test(Event::Snapshot(Err("timeout".into())));
    app.backend
        .emit_for_test(Event::Snapshot(Err("timeout".into())));
    app.backend
        .emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.backend
        .emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.backend
        .emit_for_test(Event::Snapshot(Err("network down".into())));
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    app.disconnect();
    let entries: Vec<_> = app
        .gui_log
        .iter()
        .map(|(_, level, line)| (*level, line.as_str()))
        .collect();
    let relevant: Vec<_> = entries
        .iter()
        .copied()
        .filter(|(_, line)| line.contains("Factory"))
        .collect();
    assert_eq!(
        relevant,
        [
            (Severity::Info, "Connecting to the Factory…"),
            (
                Severity::Error,
                "Factory connection attempt failed: timeout"
            ),
            (Severity::Info, "Factory connection established."),
            (Severity::Warn, "Factory connection lost: network down"),
            (Severity::Info, "Connecting to the Factory…"),
            (
                Severity::Info,
                crate::tr!("Wieder mit der Factory verbunden.")
            ),
            (
                Severity::Info,
                crate::tr!("Verbindung zur Factory getrennt.")
            ),
        ]
    );
    assert!(entries.iter().all(|(_, line)| !line.contains(token)));
}

#[test]
fn toast_text_and_severity_remain_in_gui_log_after_toasts_are_removed() {
    let mut app = crate::tests::fixture();
    let project = app.snapshot.as_ref().unwrap().projects[0].id;
    let cases = [
        (ToastKind::Info, Severity::Info, "info"),
        (ToastKind::Success, Severity::Info, "success"),
        (ToastKind::Warning, Severity::Warn, "warning"),
        (ToastKind::Action, Severity::Warn, "action"),
        (ToastKind::Error, Severity::Error, "error"),
    ];
    for (kind, _, text) in cases {
        app.project_notice(kind, Some(project), text);
    }
    for (_, _, text) in cases {
        assert!(app.notices.iter().any(|toast| toast.0 == text));
    }
    app.notices.clear();
    for (_, severity, text) in cases {
        assert!(app
            .gui_log
            .iter()
            .any(|(time, level, line)| *time > 0 && *level == severity && line == text));
    }
}

#[test]
fn newly_entered_token_survives_restart_without_being_written_to_settings() {
    let mut app = crate::tests::fixture();
    app.server = "https://remote.example".into();
    let token = "a-fake-token-from-the-dialog-or-environment";
    app.pending_credential = Some(ConnectionCredential::New(token.into()));
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("remote.token");
    assert!(app
        .remember_confirmed_connection(
            |server, secret| {
                assert_eq!(server, "https://remote.example");
                crate::persistence::write_new(&path, secret.as_bytes())?;
                Ok(path.clone())
            },
            |_| Ok(())
        )
        .unwrap());
    let json = serde_json::to_string(&app.settings).unwrap();
    assert!(!json.contains(token));
    let restored: Settings = serde_json::from_str(&json).unwrap();
    let server = restored.startup_server(String::new());
    assert_eq!(server, "https://remote.example");
    assert_eq!(
        restored.startup_server("http://127.0.0.1:7432".into()),
        "http://127.0.0.1:7432"
    );
    assert_eq!(
        std::fs::read_to_string(restored.credential_for(&server).unwrap()).unwrap(),
        token
    );
    assert!(restored.credential_for("https://other.example").is_none());
}
