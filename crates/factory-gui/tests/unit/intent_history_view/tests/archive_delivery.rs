fn archive_delivery_fixture(unified: bool) -> (App, CommandId) {
    let (mut app, _, command) = setup();
    if !unified {
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .server_capabilities
            .retain(|capability| capability != factory_protocol::intent_history::CAPABILITY);
    }
    assert_eq!(enabled(&app, 0), unified);
    assert!(
        app.tabs[0].intent.is_some(),
        "both views belong to an Intent"
    );
    app.tabs[0]
        .archives
        .insert(command, vec![message("retained", 42, "Retained history")]);
    app.tabs[0].cursors.insert(command, 42);
    (app, command)
}

#[test]
fn archive_delivery_errors_follow_the_active_history_view_not_intent_ownership() {
    for unified in [false, true] {
        for mode in [ArchiveRead::Older(Some(42)), ArchiveRead::Newer(42)] {
            let (mut app, command) = archive_delivery_fixture(unified);
            let request = app.next_request;
            app.next_request += 1;
            app.tabs[0].loading.insert(command, (request, mode));
            let notices = app.notices.len();
            let errors = app.action_errors.len();
            app.backend.emit_for_test(crate::backend::Event::Archive(
                command,
                request,
                mode,
                Err("Archive unavailable".into()),
            ));
            app.receive();
            let native_older = !unified && matches!(mode, ArchiveRead::Older(_));
            assert_eq!(app.notices.len(), notices + usize::from(native_older));
            assert_eq!(app.action_errors.len(), errors + usize::from(native_older));
            if native_older {
                assert_eq!(
                    app.notices.last().unwrap().2,
                    crate::app::ToastKind::Warning
                );
                assert_eq!(app.action_errors.last().unwrap().1, "Archive unavailable");
                assert!(!app.tabs[0].archive_errors.contains_key(&command));
            } else {
                assert_eq!(app.tabs[0].archive_errors[&command], "Archive unavailable");
            }
            assert_eq!(app.tabs[0].archives[&command][0].message["id"], "retained");
            assert_eq!(app.tabs[0].cursors[&command], 42);
            assert!(!app.tabs[0].loading.contains_key(&command));
        }
    }
}

#[test]
fn archive_delivery_prepend_marks_only_the_native_view_and_keeps_the_live_cursor() {
    for unified in [false, true] {
        let (mut app, command) = archive_delivery_fixture(unified);
        let mode = ArchiveRead::Older(Some(42));
        let request = app.next_request;
        app.next_request += 1;
        app.tabs[0].loading.insert(command, (request, mode));
        app.tabs[0]
            .archive_errors
            .insert(command, "Previous failure".into());
        app.backend.emit_for_test(crate::backend::Event::Archive(
            command,
            request,
            mode,
            Ok(Box::new(factory_protocol::ArchiveWindow {
                status: None,
                latest_sequence: 50,
                next_after: 50,
                next_before: Some(10),
                more_newer: false,
                positions: Default::default(),
                entries: vec![message("older", 20, "Older history").as_ref().clone()],
            })),
        ));
        app.receive();
        assert_eq!(app.tabs[0].history_prepended, !unified);
        assert_eq!(app.tabs[0].cursors[&command], 42);
        assert_eq!(app.tabs[0].older_cursors[&command], 10);
        assert!(!app.tabs[0].archive_errors.contains_key(&command));
        assert_eq!(app.tabs[0].archives[&command].len(), 2);
        assert_eq!(app.tabs[0].archives[&command][0].message["id"], "retained");
        assert!(app.notices.is_empty());
    }
}
