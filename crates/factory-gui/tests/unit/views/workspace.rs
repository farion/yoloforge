use super::*;

#[test]
fn workspace_requires_an_existing_absolute_directory_not_a_file_or_relative_path() {
    let temp = tempfile::tempdir().unwrap();
    assert!(local_directory(temp.path()));
    assert!(!local_directory(&temp.path().join("missing")));
    let file = temp.path().join("file");
    std::fs::write(&file, b"file").unwrap();
    assert!(!local_directory(&file));
    assert!(!local_directory(Path::new(".")));
    assert!(!local_directory(Path::new("")));
}

#[cfg(windows)]
#[test]
fn workspace_native_windows_paths_survive_context_transport_and_require_real_directories() {
    use factory_protocol::desktop_reads::SessionContext;

    let temp = tempfile::tempdir().unwrap();
    let directory = temp.path().join("Arbeitsordner mit Leerzeichen ü");
    std::fs::create_dir(&directory).unwrap();
    let canonical = directory.canonicalize().unwrap();
    let verbatim = canonical.to_str().unwrap();
    assert!(verbatim.starts_with(r"\\?\"));
    let plain = verbatim.strip_prefix(r"\\?\").unwrap();
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap().clone();
    let command = snapshot.commands[0].clone();
    app.view_intent_run(snapshot.tickets[0].id, Some(command.id));

    // Both the canonical Runner path and the Git-compatible Chat path are sent
    // unchanged through the existing context, without consulting the Runner.
    for sent in [
        verbatim.to_owned(),
        plain.to_owned(),
        plain.replace('\\', "/"),
    ] {
        let context = SessionContext {
            workspaces: std::collections::BTreeMap::from([(command.id, sent.clone())]),
            streams: snapshot.streams.clone(),
            commands: snapshot.commands.clone(),
            questions: vec![],
            next_before: None,
        };
        let wire = serde_json::to_vec(&context).unwrap();
        let context = serde_json::from_slice(&wire).unwrap();
        app.backend
            .emit_for_test(crate::backend::Event::SessionContext(
                command.session_root(),
                None,
                Ok(context),
            ));
        app.receive();
        let received = Path::new(path(&app, 0).unwrap());
        assert_eq!(received, Path::new(&sent));
        assert!(local_directory(received), "{sent}");
        assert!(!local_directory(&received.join("missing")));
    }
    std::fs::remove_dir(&directory).unwrap();
    assert!(!local_directory(Path::new(path(&app, 0).unwrap())));
    assert!(!local_directory(&canonical));
}

#[test]
fn workspace_launcher_passes_special_characters_as_data_and_sets_cwd() {
    let path = std::env::temp_dir().join("worker's space ; $(touch unwanted) & % ! ü");
    for terminal in [false, true] {
        let command = launch_command(&path, terminal);
        assert_eq!(command.get_current_dir(), Some(path.as_path()));
        let args = command.get_args().collect::<Vec<_>>();
        #[cfg(target_os = "linux")]
        {
            assert_eq!(
                command.get_program(),
                if terminal {
                    "xdg-terminal-exec"
                } else {
                    "xdg-open"
                }
            );
            if terminal {
                assert_eq!(
                    args,
                    vec![std::ffi::OsStr::new(&format!("--dir={}", path.display()))]
                );
            } else {
                assert_eq!(args, vec![path.as_os_str()]);
            }
        }
        #[cfg(target_os = "macos")]
        assert_eq!(args.last().copied(), Some(path.as_os_str()));
        #[cfg(target_os = "windows")]
        if terminal {
            assert_eq!(args, vec![std::ffi::OsStr::new("/K")]);
        } else {
            assert_eq!(command.get_program(), "rundll32.exe");
            assert_eq!(args.last().copied(), Some(path.as_os_str()));
        }
    }
}

#[test]
fn workspace_missing_button_is_disabled_and_never_launches() {
    let ctx = egui::Context::default();
    let mut enabled = true;
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(button(ui, None).is_none());
            enabled = ui
                .data(|data| {
                    data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-workspace-button"))
                })
                .unwrap()
                .1;
        });
    });
    assert!(!enabled);
}

#[test]
fn workspace_disappearing_before_launch_returns_error_without_starting_applications() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().to_owned();
    temp.close().unwrap();
    assert!(launch(&path, false).is_err());
    assert!(launch(&path, true).is_err());
}

#[test]
fn workspace_click_opens_files_and_control_click_selects_terminal() {
    for (enabled, ctrl, checking, expected) in [
        (true, false, false, Some(false)),
        (true, true, false, Some(true)),
        (false, true, false, None),
        (false, false, true, None),
    ] {
        let ctx = egui::Context::default();
        let mut rect = egui::Rect::NOTHING;
        let mut selected = None;
        let mut frame = |events, modifiers| {
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    modifiers,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = control(ui, Some(Path::new("/worker")), enabled, checking);
                        rect = response.rect;
                        if let Some(action) = requested_terminal(ui, &response) {
                            selected = Some(action);
                        }
                    });
                },
            );
            rect
        };
        let modifiers = egui::Modifiers {
            ctrl,
            ..Default::default()
        };
        let position = frame(vec![], modifiers).center();
        for pressed in [true, false] {
            frame(
                vec![
                    egui::Event::PointerMoved(position),
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers,
                    },
                ],
                modifiers,
            );
        }
        assert_eq!(selected, expected);
    }
}

#[test]
fn workspace_context_uses_selected_execution_not_project_or_another_run() {
    use factory_protocol::desktop_reads::SessionContext;
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.as_ref().unwrap().clone();
    let command = snapshot.commands[0].clone();
    app.view_intent_run(snapshot.tickets[0].id, Some(command.id));
    let folder = tempfile::tempdir().unwrap();
    let directory = folder.path().to_str().unwrap().to_owned();
    app.backend
        .emit_for_test(crate::backend::Event::SessionContext(
            command.session_root(),
            None,
            Ok(SessionContext {
                workspaces: std::collections::BTreeMap::from([(command.id, directory.clone())]),
                streams: snapshot.streams.clone(),
                commands: snapshot.commands.clone(),
                questions: vec![],
                next_before: None,
            }),
        ));
    app.receive();
    assert_eq!(path(&app, 0), Some(directory.as_str()));
    let other = factory_core::CommandId::new();
    app.tabs[0].selected_execution = Some(other);
    assert_eq!(
        path(&app, 0),
        None,
        "Never substitute a different run's directory"
    );
    app.session_workspaces.insert(other, "/other-worker".into());
    assert_eq!(path(&app, 0), Some("/other-worker"));
    app.fixture_snapshot_mut()
        .execution_workspaces
        .insert(other, "/current-worker".into());
    assert_eq!(
        path(&app, 0),
        Some("/current-worker"),
        "Live view metadata must supersede the initial context"
    );
}
