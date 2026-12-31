use super::*;

#[test]
fn values_text_is_left_aligned_and_centered_with_aligned_add_button() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    for width in [360.0, 900.0] {
        let mut rows = vec![];
        let mut add = egui::Rect::NOTHING;
        let mut delete = egui::Rect::NOTHING;
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(width, 400.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    values_section_header(ui, "Werte", |ui| {
                        add = design::icon_button(
                            ui,
                            egui_phosphor::regular::PLUS,
                            crate::tr!("Hinzufügen"),
                            None,
                        )
                        .rect;
                    });
                    for heading in [true, false] {
                        values_row(
                            ui,
                            if heading {
                                ["Key", "Wert", "Info"]
                            } else {
                                ["HOST", "22", "SSH"]
                            },
                            heading,
                            false,
                            false,
                            |ui| {
                                if !heading {
                                    design::icon_button(
                                        ui,
                                        egui_phosphor::regular::PENCIL_SIMPLE,
                                        crate::tr!("Bearbeiten"),
                                        None,
                                    );
                                    delete = design::icon_button(
                                        ui,
                                        egui_phosphor::regular::TRASH,
                                        crate::tr!("Löschen"),
                                        None,
                                    )
                                    .rect;
                                }
                            },
                        );
                        rows.push(
                            ctx.data(|data| {
                                data.get_temp::<egui::Rect>(egui::Id::new(if heading {
                                    "test-values-header"
                                } else {
                                    "test-values-row"
                                }))
                            })
                            .unwrap(),
                        );
                    }
                });
            },
        );
        assert!((add.right() - delete.right()).abs() < 0.1);
        let text_width = rows[0].width()
            - 2.0 * design::ICON_BUTTON_SIZE
            - ctx.style().spacing.item_spacing.x
            - 5.0 * VALUES_TABLE_PADDING;
        let offsets = [
            0.0,
            text_width * 0.30 + VALUES_TABLE_PADDING,
            text_width * 0.57 + 2.0 * VALUES_TABLE_PADDING,
        ];
        for (row, labels) in rows
            .iter()
            .zip([["Key", "Wert", "Info"], ["HOST", "22", "SSH"]])
        {
            for (index, label) in labels.into_iter().enumerate() {
                let text = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing label: {label}"));
                assert!(
                    (text.pos.x - row.left() - VALUES_TABLE_PADDING - offsets[index]).abs() < 0.1,
                    "{label}"
                );
                assert!(
                    (text.pos.y + text.galley.rect.center().y - row.center().y).abs() < 0.1,
                    "{label}"
                );
            }
        }
    }
}

#[test]
fn values_table_uses_full_width_and_single_centered_action_row() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    for width in [360.0, 900.0] {
        let mut rows = vec![];
        let mut buttons = vec![];
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(width, 400.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let available = ui.available_width();
                    for heading in [true, false] {
                        values_row(
                            ui,
                            [
                                "A_VERY_LONG_KEY_THAT_MUST_BE_TRUNCATED",
                                "long value ".repeat(30).as_str(),
                                "first line\nsecond line",
                            ],
                            heading,
                            false,
                            false,
                            |ui| {
                                if !heading {
                                    buttons.push(
                                        design::icon_button(
                                            ui,
                                            egui_phosphor::regular::PENCIL_SIMPLE,
                                            crate::tr!("Bearbeiten"),
                                            None,
                                        )
                                        .rect,
                                    );
                                    buttons.push(
                                        design::icon_button(
                                            ui,
                                            egui_phosphor::regular::TRASH,
                                            crate::tr!("Löschen"),
                                            None,
                                        )
                                        .rect,
                                    );
                                }
                            },
                        );
                        let rect = ctx
                            .data(|data| {
                                data.get_temp::<egui::Rect>(egui::Id::new(if heading {
                                    "test-values-header"
                                } else {
                                    "test-values-row"
                                }))
                            })
                            .unwrap();
                        assert!((rect.width() - available).abs() < 0.1);
                        assert_eq!(rect.height(), design::LIST_ROW_HEIGHT);
                        rows.push(rect);
                    }
                });
            },
        );
        assert_eq!(rows[0].x_range(), rows[1].x_range());
        assert!(buttons[0].right() < buttons[1].left());
        for button in buttons {
            assert!(rows[1].contains_rect(button));
            assert!((button.center().y - rows[1].center().y).abs() < 0.1);
        }
        let text = crate::tests::frame_text(&output);
        assert!(text.iter().all(|text| !text.contains('\n')), "{text:?}");
        fn check_galleys(shape: &egui::Shape, truncated: &mut bool) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        check_galleys(shape, truncated);
                    }
                }
                egui::Shape::Text(text) => {
                    assert_eq!(text.galley.rows.len(), 1);
                    *truncated |= text
                        .galley
                        .rows
                        .iter()
                        .any(|row| row.glyphs.iter().any(|glyph| glyph.chr == '…'));
                }
                _ => {}
            }
        }
        let mut truncated = false;
        for shape in &output.shapes {
            check_galleys(&shape.shape, &mut truncated);
        }
        assert!(truncated);
    }
}

#[test]
fn agent_grants_show_current_names_and_preserve_wire_roles() {
    let app = crate::tests::fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    command.agent_spec.as_mut().unwrap().role = "direct".into();
    assert_eq!(crate::model::intent_run_role(&command), crate::tr!("Chat"));
    let ctx = app.backend.context().clone();
    let roles = factory_protocol::settings_values::AGENTS;
    let catalog = Catalog {
        entries: vec![],
        projects: vec![],
        workflows: vec![],
        agents: roles.iter().map(|role| (*role).to_owned()).collect(),
    };
    let mut form = Form::new(Kind::Value);
    form.input.grants.agents = catalog.agents.iter().cloned().collect();
    let original = form.input.grants.clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| form.show(ui, &catalog, false));
    });
    let text = crate::tests::frame_text(&output);
    for name in [
        "Implementer",
        "Reviewer",
        "Integrator",
        "Chat",
        "Supervisor",
        "Orchestrator",
        "Memorizer",
    ] {
        assert_eq!(
            text.iter().filter(|label| label.as_str() == name).count(),
            1,
            "{name}: {text:?}"
        );
    }
    for role in roles {
        assert!(
            !text.iter().any(|label| label == role),
            "raw role displayed: {role}"
        );
    }
    assert_eq!(form.input.grants, original);
    assert_eq!(
        serde_json::from_value::<Save>(json!(form.input))
            .unwrap()
            .grants,
        original
    );
    assert_eq!(agent_name("future-role"), "future-role");
    let choices = agent_choices(&catalog.agents);
    assert_eq!(
        choices
            .iter()
            .find(|(name, _)| *name == "Orchestrator")
            .unwrap()
            .1,
        ["orchestrator", "orchestrator-question"]
    );
    assert_eq!(
        choices
            .iter()
            .find(|(name, _)| *name == "Memorizer")
            .unwrap()
            .1,
        ["orchestrator-memory", "memorizer"]
    );
}

#[test]
fn values_write_failure_keeps_the_form_and_success_accepts_a_fresh_list() {
    let mut app = crate::tests::fixture();
    let project = app.project().unwrap().id;
    let mut view = View::test_catalog(project);
    let mut edit = Form::new(Kind::Secret);
    edit.input.key = "TOKEN".into();
    edit.input.description = "Test secret".into();
    assert!(edit.validation_error().is_some());
    edit.input.value = Some("fixture-secret".into());
    assert!(edit.validation_error().is_none());
    view.dialog = Some(Dialog::Edit(edit));

    let ctx = app.backend.context().clone();
    let mut reply = |view: &mut View, read, result| {
        let (send, receive) = tokio::sync::oneshot::channel();
        view.error = None;
        view.pending = Some((read, receive));
        send.send(result).unwrap();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let bottom = ui.max_rect().bottom();
                view.show(ui, &mut app, Some(project), bottom);
            });
        });
    };

    reply(
        &mut view,
        false,
        Err(Failure {
            message: "Key already exists".into(),
            uncertain: false,
        }),
    );
    let Some(Dialog::Edit(edit)) = &view.dialog else {
        panic!("Draft was closed")
    };
    assert_eq!(edit.input.value.as_deref(), Some("fixture-secret"));
    assert_eq!(view.error.as_deref(), Some("Key already exists"));

    reply(&mut view, false, Ok(json!({})));
    assert!(!view.dialog_open());
    let fresh = json!({
        "entries": [{"key": "TOKEN", "kind": "secret", "description": "Test secret",
            "grants": {}, "shadows_factory": false}],
        "projects": [], "agents": [], "workflows": []
    });
    reply(&mut view, true, Ok(fresh));
    let entry = &view.catalog.unwrap().entries[0];
    let edit = Form::edit(entry);
    assert_eq!(edit.old.as_deref(), Some("TOKEN"));
    assert!(edit.input.value.is_none());
    assert!(edit.validation_error().is_none());
}
