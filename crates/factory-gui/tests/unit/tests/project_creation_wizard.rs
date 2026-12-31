#[test]
fn choice_tile_centers_icons_and_wrapped_labels_inside_their_own_bounds() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    for side in [180.0, 252.0] {
        for label in [
            "Neues Projekt",
            "Lokalen Ordner importieren",
            "New project",
            "Import a local folder",
        ] {
            let _ = ctx.run(frame_input(egui::vec2(640.0, 480.0), vec![]), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::design::choice_tile(
                        ui,
                        side,
                        egui_phosphor::regular::FOLDER_SIMPLE,
                        label,
                        None,
                    );
                });
            });
            let (tile, icon, title) = ctx
                .data_mut(|data| {
                    data.get_temp::<(egui::Rect, egui::Rect, egui::Rect)>(egui::Id::new((
                        "test-choice-tile-content",
                        label,
                    )))
                })
                .unwrap();
            assert!(
                tile.shrink(16.0).contains_rect(icon),
                "{label}: {tile:?} {icon:?}"
            );
            assert!(
                tile.shrink(16.0).contains_rect(title),
                "{label}: {tile:?} {title:?}"
            );
            assert!((icon.center().x - tile.center().x).abs() <= 1.0, "{label}");
            assert!((title.center().x - tile.center().x).abs() <= 1.0, "{label}");
            assert!(
                (icon.union(title).center().y - tile.center().y).abs() <= 1.0,
                "{label}"
            );
            assert!((title.top() - icon.bottom() - 16.0).abs() <= 1.0, "{label}");
        }
    }
}

#[test]
fn project_choice_uses_two_square_tiles_without_explanatory_text() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        app.project_editor(None);
        let ctx = app.backend.context().clone();
        for _ in 0..3 {
            let output = ctx.run(frame_input(size, vec![]), |ctx| {
                app.draw_dialog(ctx);
            });
            let new = ctx
                .data_mut(|data| {
                    data.get_temp::<egui::Rect>(egui::Id::new("test-project-kind-new"))
                })
                .unwrap();
            let import = ctx
                .data_mut(|data| {
                    data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-project-kind-import"))
                })
                .unwrap()
                .0;
            assert!((new.width() - new.height()).abs() <= 1.0, "{new:?}");
            assert!(
                (import.width() - import.height()).abs() <= 1.0,
                "{import:?}"
            );
            assert!((new.size() - import.size()).length() <= 1.0);
            assert!((new.top() - import.top()).abs() <= 1.0);
            assert!((import.left() - new.right() - 16.0).abs() <= 1.0);
            for shape in &output.shapes {
                if let egui::epaint::Shape::Text(text) = &shape.shape {
                    assert!(!text.galley.job.text.contains("Wie möchtest"));
                    assert!(!text.galley.job.text.contains("Mit einem leeren"));
                    assert!(!text.galley.job.text.contains("Einen vorhandenen"));
                }
            }
        }
    }
}

#[test]
fn project_import_choice_picks_a_folder_and_skips_the_local_copy_step() {
    let directory = tempfile::tempdir().unwrap();
    let canonical = directory.path().canonicalize().unwrap();
    std::fs::write(directory.path().join("existing.txt"), "keep").unwrap();
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(factory_protocol::project_sync::TARGETS_CAPABILITY.into());
    app.project_editor(None);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(820.0, 650.0), events), |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        })
    };
    for _ in 0..3 {
        let _ = render(&mut app, vec![]);
    }
    let (pick, enabled) = ctx
        .data_mut(|data| {
            data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-project-kind-import"))
        })
        .unwrap();
    assert!(enabled);
    let _ = render(&mut app, click_events(pick.center()));
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else {
        unreachable!()
    };
    assert_eq!(form.body["_create_kind"], "import_pick");
    form.complete_project_import_picker(None);
    let _ = render(&mut app, vec![]);
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else {
        unreachable!()
    };
    assert!(
        form.body["_create_kind"].is_null(),
        "Cancelling must return to the choice"
    );
    form.body["_create_kind"] = json!("import_pick");
    form.complete_project_import_picker(Some(directory.path().to_str().unwrap().into()));
    for _ in 0..3 {
        let _ = render(&mut app, vec![]);
    }
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else {
        unreachable!()
    };
    assert_eq!(form.body["_create_kind"], "import");
    assert!(!form.body["name"].as_str().unwrap().is_empty());
    form.body["name"] = json!("Imported project");
    form.body["key"] = json!("IMP");
    for _ in 0..2 {
        let _ = render(&mut app, vec![]);
    }
    let (forward, enabled) = ctx
        .data_mut(|data| {
            data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-project-create-forward"))
        })
        .unwrap();
    assert!(enabled);
    let _ = render(&mut app, click_events(forward.center()));
    let request = app
        .settings
        .pending
        .iter()
        .find(|request| request.path == "/v1/projects")
        .unwrap()
        .clone();
    assert!(request.import_existing);
    assert_eq!(request.local_copy_path.as_deref(), canonical.to_str());
    assert!(request.body.get("_create_kind").is_none());
    assert!(
        !directory.path().join(".git").exists(),
        "Do not mutate folders before Factory confirmation"
    );
    app.dialog = None;
    app.settings = serde_json::from_slice(&serde_json::to_vec(&app.settings).unwrap()).unwrap();
    let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
    project.id = ProjectId::new();
    app.backend.emit_for_test(crate::backend::Event::Request(
        request.id,
        Ok(json!(project)),
    ));
    app.receive();
    let copy = app
        .settings
        .local_copies
        .iter()
        .find(|copy| copy.project == project.id)
        .unwrap();
    assert!(copy.import_existing);
    assert_eq!(copy.path, canonical.to_str().unwrap());
}

#[test]
fn project_creation_wizard_sends_only_after_both_steps_and_retains_the_local_copy_receipt() {
    for with_copy in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let copy_path = directory.path().join("my-project");
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap())
            .server_capabilities
            .push(factory_protocol::project_sync::TARGETS_CAPABILITY.into());
        app.project_editor(None);
        let Dialog::Form(form) = app.dialog.as_mut().unwrap() else {
            unreachable!()
        };
        form.body["_create_kind"] = json!("new");
        form.body["name"] = json!("My project");
        form.body["key"] = json!("mine");
        form.body["runner_mapping"] = json!(ProjectRunnerMapping::Runner(RunnerId::new()));
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| {
            ctx.run(frame_input(egui::vec2(820.0, 650.0), events), |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            })
        };
        for _ in 0..3 {
            let _ = render(&mut app, vec![]);
        }
        let forward = || {
            ctx.data_mut(|data| {
                data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-project-create-forward"))
            })
            .unwrap()
        };
        assert!(forward().1);
        let _ = render(&mut app, click_events(forward().0.center()));
        assert!(
            app.settings.pending.is_empty(),
            "Next must not create anything"
        );
        for _ in 0..2 {
            let _ = render(&mut app, vec![]);
        }
        let back: egui::Rect = ctx
            .data_mut(|data| {
                data.get_temp::<Option<egui::Rect>>(egui::Id::new("test-project-create-back"))
            })
            .unwrap()
            .unwrap();
        let _ = render(&mut app, click_events(back.center()));
        let Dialog::Form(form) = app.dialog.as_ref().unwrap() else {
            unreachable!()
        };
        assert_eq!(form.body["name"], "My project");
        assert_eq!(form.body["key"], "mine");
        for _ in 0..2 {
            let _ = render(&mut app, vec![]);
        }
        let _ = render(&mut app, click_events(forward().0.center()));
        for _ in 0..2 {
            let _ = render(&mut app, vec![]);
        }
        if with_copy {
            let checkbox: egui::Rect = ctx
                .data_mut(|data| data.get_temp(egui::Id::new("test-project-create-copy")))
                .unwrap();
            let _ = render(&mut app, click_events(checkbox.center()));
            let _ = render(&mut app, vec![]);
            assert!(!forward().1, "A selected local copy requires a path");
            let Dialog::Form(form) = app.dialog.as_mut().unwrap() else {
                unreachable!()
            };
            form.body["_create_copy_path"] = json!(copy_path);
            for _ in 0..2 {
                let _ = render(&mut app, vec![]);
            }
        }
        assert!(forward().1);
        let _ = render(&mut app, click_events(forward().0.center()));
        let request = app
            .settings
            .pending
            .iter()
            .find(|request| request.path == "/v1/projects")
            .unwrap()
            .clone();
        let body: CreateProject = serde_json::from_value(request.body.clone()).unwrap();
        assert_eq!(body.key.as_deref(), Some("MINE"));
        assert!(request.body.get("runner_mapping").is_none());
        assert_eq!(
            request.local_copy_path.as_deref(),
            with_copy.then(|| copy_path.to_str().unwrap())
        );
        assert!(
            !copy_path.exists(),
            "Creating the project must not touch the checkout before confirmation"
        );
        // Simulate closing the wizard and reloading the durable outbox before admission completes.
        app.dialog = None;
        app.settings = serde_json::from_slice(&serde_json::to_vec(&app.settings).unwrap()).unwrap();
        let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
        project.id = ProjectId::new();
        project.name = body.name;
        project.key = "MINE".into();
        app.backend.emit_for_test(crate::backend::Event::Request(
            request.id,
            Ok(json!(project)),
        ));
        app.receive();
        let copies: Vec<_> = app
            .settings
            .local_copies
            .iter()
            .filter(|copy| copy.project == project.id)
            .collect();
        assert_eq!(copies.len(), usize::from(with_copy));
        if with_copy {
            assert_eq!(copies[0].path, copy_path.to_str().unwrap());
        }
        assert!(app
            .settings
            .pending
            .iter()
            .all(|pending| pending.id != request.id));
    }
}

#[test]
fn project_creation_copy_choice_changes_height_without_separating_the_actions() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(factory_protocol::project_sync::TARGETS_CAPABILITY.into());
    app.project_editor(None);
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else {
        unreachable!()
    };
    form.body["_create_kind"] = json!("new");
    form.body["name"] = json!("My project");
    form.body["_create_step"] = json!(1);
    let modal_id = egui::Id::new(("factory-form", form.id));
    let ctx = app.backend.context().clone();
    let mut heights = vec![];
    for selected in [false, true, false] {
        let Dialog::Form(form) = app.dialog.as_mut().unwrap() else {
            unreachable!()
        };
        form.body["_create_copy"] = json!(selected);
        for _ in 0..3 {
            let _ = ctx.run(frame_input(egui::vec2(1280.0, 900.0), vec![]), |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            let modal = ctx.memory(|memory| memory.area_rect(modal_id)).unwrap();
            let (button, _) = ctx
                .data_mut(|data| {
                    data.get_temp::<(egui::Rect, bool)>(egui::Id::new(
                        "test-project-create-forward",
                    ))
                })
                .unwrap();
            assert!(modal.contains_rect(button));
            assert!(
                modal.bottom() - button.bottom() <= 32.0,
                "{modal:?}: {button:?}"
            );
        }
        heights.push(
            ctx.memory(|memory| memory.area_rect(modal_id))
                .unwrap()
                .height(),
        );
    }
    assert!(heights[1] > heights[0] + 30.0, "{heights:?}");
    assert!((heights[0] - heights[2]).abs() < 2.0, "{heights:?}");
}

#[test]
fn project_create_and_edit_render_basic_fields_and_automatic_runner_default() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    for (project, scale) in [(None, 2.0), (app.project().cloned(), 1.0)] {
        app.project_editor(project.as_ref());
        let mut dialog = app.dialog.take().unwrap();
        if project.is_none() {
            let Dialog::Form(form) = &mut dialog else {
                unreachable!()
            };
            form.body["_create_kind"] = json!("new");
        }
        let Dialog::Form(form) = &dialog else {
            unreachable!()
        };
        let modal_id = egui::Id::new(("factory-form", form.id));
        let mut output = None;
        for _ in 0..4 {
            let mut input = frame_input(egui::vec2(820.0, 560.0), vec![]);
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            output = Some(ctx.run(input, |ctx| {
                dialog.show(ctx, &mut app);
            }));
        }
        let output = output.unwrap();
        let dialog_rect = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let title = if project.is_none() {
            "Neues Projekt"
        } else {
            "Allgemein"
        };
        assert_dialog_header_ink_alignment(&output, dialog_rect, title);
        let text = frame_text(&output);
        for label in [
            "Name",
            "Projektkürzel",
            if project.is_none() {
                "Weiter"
            } else {
                "Speichern"
            },
        ] {
            assert!(text.iter().any(|text| text == label), "{text:?}");
        }
        for hidden in [
            "Projektquelle",
            "Factory-verwaltet",
            "Lokaler Ordner",
            "Pfad auf dem Runner",
            "Git-Repository",
            "Basisbranch",
            "Harness",
            "Request-ID",
            "Provider",
            "Toolchain",
            "Die Runner-Zuordnung erfolgt automatisch.",
        ] {
            assert!(!text.iter().any(|text| text.contains(hidden)), "{text:?}");
        }
        let [name, key] = ctx
            .data_mut(|d| {
                d.get_temp::<[egui::Rect; 2]>(egui::Id::new("test-project-basic-field-rects"))
            })
            .unwrap();
        assert!((name.right() - key.right()).abs() <= 1.0);
        assert!(!text.iter().any(|text| text == "Runner-Zuordnung"));
        assert_eq!(
            text.iter()
                .any(|text| text == "Das Repository wird von der Factory verwaltet."),
            project.is_some()
        );
    }
}
