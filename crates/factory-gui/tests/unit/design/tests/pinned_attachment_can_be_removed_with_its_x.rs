#[test]
fn pinned_attachment_can_be_removed_with_its_x() {
    let ctx = egui::Context::default();
    let mut remove = false;
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                remove =
                    attachment_tile(ui, "notizen.txt", "text/plain", None, |ui| ui.label("txt"));
            });
        });
    }
    assert!(!remove);
    let rect = ctx
        .data_mut(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new(("test-attachment-remove", "notizen.txt")))
        })
        .unwrap();
    let _ = ctx.run(
        egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(rect.center()),
                egui::Event::PointerButton {
                    pos: rect.center(),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: rect.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                remove =
                    attachment_tile(ui, "notizen.txt", "text/plain", None, |ui| ui.label("txt"));
            });
        },
    );
    assert!(remove);
}
#[test]
fn peon_prompt_placeholder_is_stable_gray_italic_and_never_becomes_input() {
    let ctx = egui::Context::default();
    let mut prompt = String::new();
    let mut previous = None;
    for _ in 0..4 {
        let mut hint = None;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                hint = Some(peon_prompt_hint(ui));
                task_prompt_with_history(ui, &mut prompt, 3, &[]);
            });
        });
        let hint = hint.unwrap();
        assert!(peon_prompt_hints().contains(&hint));
        if let Some(previous) = previous {
            assert_eq!(hint, previous);
        }
        previous = Some(hint);
        fn find(shape: &egui::epaint::Shape, hint: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == hint => {
                    text.galley.job.sections.iter().all(|section| {
                        section.format.italics
                            && section.format.color == Color32::from_rgb(116, 124, 138)
                    })
                }
                egui::epaint::Shape::Vec(children) => {
                    children.iter().any(|child| find(child, hint))
                }
                _ => false,
            }
        }
        assert!(output.shapes.iter().any(|shape| find(&shape.shape, hint)));
        assert!(prompt.is_empty());
    }
}

#[test]
fn prompt_select_all_copies_and_replaces_the_entire_multiline_text() {
    use egui::text::{CCursor, CCursorRange};
    // Intent drafts, session composers (with history), answers and saved prompts.
    for kind in 0..4 {
        let ctx = egui::Context::default();
        let original = "Erste Zeile\nGrüße 界\nLetzte Zeile";
        let mut text = original.to_owned();
        let mut draw = |events| {
            let output = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = match kind {
                            0 => task_prompt_with_history(ui, &mut text, 3, &[]).0,
                            1 => task_prompt_with_history(ui, &mut text, 3, &["Älterer Prompt"]).0,
                            2 => answer_prompt(ui, &mut text, 3, None).0,
                            _ => task_prompt_read_only(ui, &text, 3),
                        };
                        response.request_focus();
                    });
                },
            );
            (output, text.clone())
        };
        draw(vec![]);
        let id = ctx
            .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
            .unwrap();
        for selection in [
            CCursorRange::one(CCursor::new(17)),
            CCursorRange::two(CCursor::new(3), CCursor::new(17)),
        ] {
            let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
            state.cursor.set_char_range(Some(selection));
            state.store(&ctx, id);
            let (_, value) = draw(vec![egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..Default::default()
                },
            }]);
            assert_eq!(value, original);
            let range = egui::TextEdit::load_state(&ctx, id)
                .unwrap()
                .cursor
                .char_range()
                .unwrap();
            assert_eq!(
                range.primary.index.min(range.secondary.index),
                0,
                "prompt kind {kind}"
            );
            assert_eq!(
                range.primary.index.max(range.secondary.index),
                original.chars().count(),
                "prompt kind {kind}"
            );
            let (output, _) = draw(vec![egui::Event::Copy]);
            assert!(
                output
                    .platform_output
                    .commands
                    .iter()
                    .any(|command| matches!(command,
                egui::OutputCommand::CopyText(value) if value == original)),
                "prompt kind {kind}"
            );
        }
        let (_, value) = draw(vec![egui::Event::Text("Ersetzt".into())]);
        assert_eq!(value, if kind == 3 { original } else { "Ersetzt" });
    }
}

#[test]
fn prompt_ctrl_c_copies_selection_without_clearing_an_unselected_draft() {
    use egui::text::{CCursor, CCursorRange};
    let ctx = egui::Context::default();
    let original = "Keep this draft";
    let mut text = original.to_owned();
    let mut draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, submit) = task_prompt_with_history(ui, &mut text, 3, &[]);
                    response.request_focus();
                    assert!(!submit);
                    assert_eq!(text, original);
                });
            },
        )
    };
    draw(vec![]);
    let id = ctx
        .data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id")))
        .unwrap();
    let copy = || {
        vec![
            egui::Event::Key {
                key: egui::Key::C,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::CTRL,
            },
            egui::Event::Copy,
        ]
    };
    let output = draw(copy());
    assert!(!output.platform_output.commands.iter().any(|c| matches!(c,
        egui::OutputCommand::CopyText(text) if !text.is_empty())));
    let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(4))));
    state.store(&ctx, id);
    let output = draw(copy());
    assert!(output.platform_output.commands.iter().any(|c| matches!(c,
        egui::OutputCommand::CopyText(text) if text == "Keep")));
}

#[test]
fn prompt_arrows_move_between_rows_before_recalling_history_or_restoring_the_draft() {
    let ctx = egui::Context::default();
    let draft = "Entwürfe\nzweite Zeile";
    let mut text = draft.to_owned();
    let mut draw = |key: Option<egui::Key>| {
        let events = key
            .into_iter()
            .map(|key| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: if key == egui::Key::C {
                    egui::Modifiers::CTRL
                } else {
                    egui::Modifiers::NONE
                },
            })
            .collect();
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, submit) =
                        task_prompt_with_history(ui, &mut text, 3, &["old prompt", "new\nprompt"]);
                    response.request_focus();
                    assert!(!submit);
                });
            },
        );
        text.clone()
    };
    draw(None::<egui::Key>);
    assert_eq!(draw(Some(egui::Key::ArrowUp)), draft);
    assert_eq!(draw(Some(egui::Key::ArrowUp)), "new\nprompt");
    assert_eq!(draw(Some(egui::Key::ArrowUp)), "new\nprompt");
    assert_eq!(draw(Some(egui::Key::ArrowUp)), "old prompt");
    assert_eq!(draw(Some(egui::Key::ArrowDown)), "new\nprompt");
    assert_eq!(draw(Some(egui::Key::ArrowUp)), "new\nprompt");
    assert_eq!(draw(Some(egui::Key::ArrowDown)), "new\nprompt");
    assert_eq!(draw(Some(egui::Key::ArrowDown)), draft);
    assert_eq!(draw(Some(egui::Key::C)), draft);
}

#[test]
fn prompt_up_moves_through_soft_wrapped_rows_before_recalling_history() {
    let ctx = egui::Context::default();
    let draft = "word word word word word word";
    let mut text = draft.to_owned();
    let mut draw = |up| {
        let events = if up {
            vec![egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        } else {
            Vec::new()
        };
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(200.0, 400.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, submit) = task_prompt_with_history(ui, &mut text, 3, &["older"]);
                    response.request_focus();
                    assert!(!submit);
                    assert_eq!(response.changed(), text != draft);
                });
            },
        );
        text.clone()
    };
    assert_eq!(draw(false), draft);
    assert_eq!(draw(true), draft);
    assert_eq!(draw(true), "older");
}

#[test]
fn task_prompt_has_opencode_surface_accent_and_monospace_editor() {
    let ctx = egui::Context::default();
    let mut text = "Arbeitsauftrag".to_string();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            task_prompt_with_history(ui, &mut text, 4, &[]);
        });
    });
    fn collect(shape: &egui::epaint::Shape, accent: &mut bool, editor: &mut bool) {
        match shape {
            egui::epaint::Shape::Rect(rect) if rect.fill == crate::app::BLUE => {
                *accent |= (rect.rect.width() - 6.0).abs() < 0.1
            }
            egui::epaint::Shape::Text(text) if text.galley.job.text == "Arbeitsauftrag" => {
                *editor |= text.galley.job.sections.iter().all(|s| {
                    s.format.font_id == egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE)
                })
            }
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, accent, editor);
                }
            }
            _ => {}
        }
    }
    let mut accent = false;
    let mut editor = false;
    for shape in &output.shapes {
        collect(&shape.shape, &mut accent, &mut editor);
    }
    assert!(
        accent && editor,
        "Composer must have a 6pt accent and CLI-sized monospace text"
    );
}

#[test]
fn all_navigation_rows_use_the_same_geometry_even_with_badges() {
    let ctx = egui::Context::default();
    let mut rects = Vec::new();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.set_width(235.0);
            for (label, selected, count) in [
                ("Aufgaben", true, None),
                ("Fragen", false, Some((12, crate::app::RED))),
                ("Orchestrator", false, Some((2, crate::app::GREEN))),
                ("Benachrichtigungen", false, Some((1234, crate::app::AMBER))),
                ("Diagnose", false, None),
            ] {
                rects.push(navigation_row(ui, label, selected, count).rect);
            }
        });
    });
    for rect in &rects {
        assert_eq!(rect.width(), rects[0].width());
        assert_eq!(rect.left(), rects[0].left());
        assert_eq!(rect.height(), LIST_ROW_HEIGHT);
    }
    for (index, color, digits) in [
        (1, crate::app::RED, "12"),
        (2, crate::app::GREEN, "2"),
        (3, crate::app::AMBER, "1234"),
    ] {
        let row = rects[index];
        let pill = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Rect(rect) if rect.fill == pill_fill(color) => Some(rect.rect),
                _ => None,
            })
            .expect("Count has a tinted pill background");
        assert!(row.contains_rect(pill));
        assert_eq!(pill.height(), 22.0);
        assert_eq!(row.right() - pill.right(), 14.0);
        let text = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == digits => Some(text),
                _ => None,
            })
            .expect("Count stays visible in its pill");
        let ink = text.galley.mesh_bounds.translate(text.pos.to_vec2());
        assert!(ink.center().distance(pill.center()) < 1.0);
    }
}

#[test]
fn single_and_multiline_inputs_have_balanced_visible_insets() {
    let ctx = egui::Context::default();
    let mut text = "Beispiel".to_string();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for multiline_input in [false, true] {
                let field = if multiline_input {
                    multiline(&mut text).desired_rows(3)
                } else {
                    singleline(&mut text)
                };
                let output = field.desired_width(240.0).show(ui);
                assert!(output.galley_pos.x - output.response.rect.left() >= 13.0);
                assert!(output.galley_pos.y - output.response.rect.top() >= 11.0);
                assert!(output.response.rect.right() - output.text_clip_rect.right() >= 12.0);
                assert!(output.response.rect.bottom() - output.text_clip_rect.bottom() >= 10.0);
            }
        });
    });
}

#[test]
fn input_placeholders_are_muted_and_italic_without_styling_entered_text() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for mut value in [String::new(), "Eingabe".into()] {
                ui.add(singleline(&mut value).hint_text(input_hint("Platzhalter")));
            }
        });
    });
    let format = |expected: &str| {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) if text.galley.job.text == expected => {
                    Some(&text.galley.job.sections[0].format)
                }
                _ => None,
            })
            .unwrap()
    };
    let hint = format("Platzhalter");
    let input = format("Eingabe");
    assert!(hint.italics && !input.italics);
    assert!(hint.color.r() + 80 < input.color.r());
}
