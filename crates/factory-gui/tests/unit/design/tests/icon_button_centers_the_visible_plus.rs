#[test]
fn icon_button_centers_the_visible_plus() {
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let icon = egui_phosphor::regular::PLUS;
    let rect = std::cell::Cell::new(egui::Rect::NOTHING);
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            rect.set(super::icon_button(ui, icon, "New chat", None).rect);
        });
    });
    let glyph = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == icon => Some(text),
            _ => None,
        })
        .expect("visible plus glyph");
    let ink = glyph.galley.mesh_bounds.translate(glyph.pos.to_vec2());
    assert!(ink.center().distance(rect.get().center()) < 0.01);
}

#[test]
fn content_header_keeps_optional_close_and_explains_inherited_blockers() {
    for (with_close, probe_close) in [(true, true), (true, false), (false, false)] {
        let ctx = egui::Context::default();
        let reason = super::saving(true).unwrap();
        let target = std::cell::Cell::new(egui::Rect::NOTHING);
        let draw = |events| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(640.0, 480.0), events),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        super::action_scope(ui, Some(reason), |ui| {
                            let (close, [switch], _) = super::content_header(
                                ui,
                                "OpenCode",
                                [(egui_phosphor::regular::BROWSERS, "Switch view")],
                                None,
                                None,
                                true,
                                with_close,
                            );
                            assert_eq!(close.is_some(), with_close);
                            assert!(!switch.enabled());
                            assert!(close.as_ref().is_none_or(|button| !button.enabled()));
                            target.set(if probe_close {
                                close.unwrap().rect
                            } else {
                                switch.rect
                            });
                        });
                    });
                },
            )
        };
        let _ = draw(vec![]);
        crate::tests::assert_hover_tooltip(&ctx, target.get().center(), reason, draw);
    }
}

#[test]
fn disabled_buttons_explain_local_and_inherited_blockers_without_activating() {
    use crate::i18n::{set_language, Language};
    use egui::{Event, PointerButton};

    fn contains_text(shape: &egui::epaint::Shape, expected: &str) -> bool {
        match shape {
            egui::epaint::Shape::Text(text) => text.galley.job.text == expected,
            egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| contains_text(s, expected)),
            _ => false,
        }
    }

    for (language, offline, saving) in [
        (
            Language::German,
            "Keine Verbindung zum Server.",
            "Änderungen werden gerade gespeichert.",
        ),
        (
            Language::English,
            "No connection to the server.",
            "Changes are being saved.",
        ),
    ] {
        set_language(language);
        for (local, inherited, expected) in [
            (true, false, offline),
            (true, true, saving),
            (false, false, "Test action"),
        ] {
            let ctx = egui::Context::default();
            ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
            let mut activated = false;
            let mut draw = |ctx: &egui::Context| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    super::action_scope(ui, super::saving(inherited), |ui| {
                        let button = super::icon_button(
                            ui,
                            egui_phosphor::regular::CHECK,
                            "Test action",
                            super::offline(!local),
                        );
                        assert_eq!(button.enabled(), !local && !inherited);
                        activated |= button.clicked();
                    });
                });
            };
            // Lay out the control, then hover and finally click it.
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(0.0),
                    ..Default::default()
                },
                &mut draw,
            );
            let pointer = ctx
                .data(|d| {
                    d.get_temp::<egui::Rect>(egui::Id::new(("test-icon-button", "Test action")))
                        .unwrap()
                })
                .center();
            let mut shapes = vec![];
            for frame in 1..8 {
                shapes = ctx
                    .run(
                        egui::RawInput {
                            time: Some(f64::from(frame)),
                            events: vec![Event::PointerMoved(pointer)],
                            ..Default::default()
                        },
                        &mut draw,
                    )
                    .shapes;
            }
            let has_text = |text| shapes.iter().any(|s| contains_text(&s.shape, text));
            assert!(has_text(expected), "missing tooltip: {expected}");
            assert_eq!(has_text("Test action"), !local && !inherited);
            for (time, pressed) in [(8.0, true), (8.05, false)] {
                let _ = ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        events: vec![Event::PointerButton {
                            pos: pointer,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        }],
                        ..Default::default()
                    },
                    &mut draw,
                );
            }
            assert_eq!(activated, !local && !inherited);
        }
    }
}

#[test]
fn list_entry_type_icon_precedes_the_reference_or_title() {
    use egui_phosphor::regular::{BRAIN, EYE, QUESTION, TARGET, TERMINAL_WINDOW};
    let ctx = egui::Context::default();
    for (kind, icon, reference) in [
        (super::ListEntryKind::Intent, TARGET, "YOLO-25"),
        (super::ListEntryKind::Question, QUESTION, "YOLO-25"),
        (super::ListEntryKind::Session, TERMINAL_WINDOW, ""),
        (super::ListEntryKind::Memorizer, BRAIN, ""),
        (super::ListEntryKind::Supervisor, EYE, ""),
    ] {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                super::ticket_title(
                    ui,
                    kind,
                    reference,
                    "Beispiel",
                    egui::FontId::proportional(16.0),
                    300.0,
                );
            });
        });
        let position = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos.x),
                    _ => None,
                })
                .unwrap()
        };
        assert!(position(icon) < position("Beispiel"));
        if !reference.is_empty() {
            assert!(position(icon) < position(reference));
            assert!(position(reference) < position("Beispiel"));
        }
    }
}

#[test]
fn settings_footer_leaves_clearance_below_the_content_divider() {
    let ctx = egui::Context::default();
    let mut geometry = None;
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let bottom = ui.cursor().top() + 320.0;
            ui.allocate_space(egui::vec2(
                ui.available_width(),
                super::settings_body_height(ui, bottom),
            ));
            let divider = ui.cursor().top();
            super::settings_footer(ui, bottom, |ui| {
                let button = super::settings_save_button(ui, None);
                geometry = Some((divider, button.rect, bottom));
            });
        });
    });
    let (divider, button, bottom) = geometry.unwrap();
    assert!(button.top() - divider >= super::SETTINGS_FOOTER_TOP_GAP);
    assert!(button.bottom() <= bottom);
}

#[test]
fn primary_buttons_hover_blue_while_other_controls_keep_neutral_hover() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let draw = |events| {
        let mut rects = vec![];
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(820.0, 560.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    rects.push(ui.button("Anzeigen").rect);
                    rects.push(
                        super::accent_button(
                            ui,
                            egui::Button::new("Einreihen"),
                            None,
                            super::primary_action_fill(),
                        )
                        .rect,
                    );
                    rects.push(ui.add_enabled(false, egui::Button::new("Deaktiviert")).rect);
                    rects.push(
                        egui::ComboBox::from_id_salt("cursor-dropdown")
                            .selected_text("Auswahl")
                            .show_ui(ui, |ui| {
                                ui.label("Option");
                            })
                            .response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .rect,
                    );
                    rects.push(
                        super::accent_button(
                            ui,
                            egui::Button::new("Löschen"),
                            None,
                            crate::app::RED.gamma_multiply(0.7),
                        )
                        .rect,
                    );
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Links");
                        ui.separator();
                        ui.label("Rechts");
                    });
                });
            },
        );
        (output, rects)
    };
    let (_, rects) = draw(vec![]);
    for index in [0, 1, 3, 4] {
        let _ = draw(vec![egui::Event::PointerMoved(rects[index].center())]);
        let (output, _) = draw(vec![]);
        assert_eq!(
            output.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand,
            "Control {index}"
        );
        for (button_index, rect) in rects.iter().enumerate() {
            let painted = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Rect(r) if r.rect == *rect => Some(r),
                    _ => None,
                })
                .unwrap();
            assert_eq!(painted.stroke.width, 0.0, "Buttons must not have a border");
            if button_index == 1 {
                assert_eq!(
                    painted.fill,
                    if index == 1 {
                        super::primary_action_hover_fill()
                    } else {
                        super::primary_action_fill()
                    }
                );
            } else if button_index == index {
                assert_eq!(painted.fill, super::HOVER_FILL);
            }
        }
        let lines: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::LineSegment { stroke, .. } => Some(stroke.color),
                _ => None,
            })
            .collect();
        assert!(lines.len() >= 2);
        assert!(lines.iter().all(|color| *color == super::SEPARATOR_COLOR));
    }
}

#[test]
fn tab_label_and_leading_icon_share_the_available_space() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut layouts = vec![];
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for closable in [false, true] {
                let (response, _) = super::tab_with_icon(
                    ui,
                    Some(egui_phosphor::regular::FACTORY),
                    "Factory",
                    false,
                    220.0,
                    closable,
                );
                layouts.push((
                    closable,
                    ctx.data_mut(|d| {
                        d.get_temp::<(f32, f32, egui::Rect)>(response.id.with("test-tab-alignment"))
                    })
                    .unwrap(),
                ));
            }
        });
    });
    for (closable, (left, right, rect)) in layouts {
        let expected =
            rect.center().x + super::TAB_ICON_SPACE / 2.0 - if closable { 16.0 } else { 0.0 };
        assert!(((left + right) / 2.0 - expected).abs() < 0.1);
    }
}

#[test]
fn tab_close_is_centered_and_preserves_whole_tab_hover() {
    let app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let draw = |events| {
        let mut geometry = None;
        let mut clicks = (false, false);
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(820.0, 560.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, close) =
                        super::tab(ui, "Langer Sessiontitel", false, 220.0, true);
                    clicks = (response.clicked(), close);
                    geometry = ctx.data_mut(|d| {
                        d.get_temp::<(egui::Rect, egui::Pos2, egui::Pos2, egui::Rect, bool)>(
                            response.id.with("test-tab-content"),
                        )
                    });
                });
            },
        );
        (output, geometry.unwrap(), clicks)
    };
    let (_, (tab, title_center, icon_center, close_rect, _), _) = draw(vec![]);
    assert!((title_center.y - icon_center.y).abs() < 0.1);
    assert!((icon_center.y - tab.center().y).abs() < 0.1);
    assert!(
        tab.contains_rect(close_rect),
        "Close target must not expand below the tab"
    );
    for pos in [title_center, close_rect.center()] {
        let _ = draw(vec![egui::Event::PointerMoved(pos)]);
        let (output, (_, _, _, _, hovered), _) = draw(vec![]);
        assert!(hovered);
        assert!(
            output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::epaint::Shape::Rect(r)
                    if r.rect == tab && r.fill == egui::Color32::from_rgb(54, 65, 81)
            )),
            "The tab hover background must remain visible over its close icon"
        );
    }
    let pos = close_rect.center();
    let (_, _, (activated, closed)) = draw(vec![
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
    ]);
    assert!(closed);
    assert!(!activated, "Closing must not also activate the tab");
}

#[test]
fn read_only_prompt_is_selectable_copyable_and_unchanged_by_edit_events() {
    let ctx = egui::Context::default();
    let source = "Gespeicherter Prompt\nGrüße 界";
    let draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let prompt = super::task_prompt_read_only(ui, source, 3);
                    prompt.request_focus();
                });
            },
        )
    };
    let _ = draw(vec![]);
    let modifiers = egui::Modifiers {
        ctrl: true,
        command: true,
        ..Default::default()
    };
    let _ = draw(vec![egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }]);
    let output = draw(vec![egui::Event::Copy]);
    assert!(output
        .platform_output
        .commands
        .iter()
        .any(|command| matches!(command,egui::OutputCommand::CopyText(text) if text==source)));
    let output = draw(vec![
        egui::Event::Text("Nicht übernehmen".into()),
        egui::Event::Paste("Auch nicht übernehmen".into()),
    ]);
    fn has_original(shape: &egui::epaint::Shape, source: &str) -> bool {
        match shape {
            egui::epaint::Shape::Text(t) => t.galley.job.text == source,
            egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| has_original(s, source)),
            _ => false,
        }
    }
    assert!(output.shapes.iter().any(|s| has_original(&s.shape, source)));
}

#[test]
fn prompt_history_preserves_select_all_copy_and_replacement() {
    for history in [&[][..], &["Earlier prompt"][..]] {
        let ctx = egui::Context::default();
        let source = "First line\nGrüße 界";
        let mut text = source.to_owned();
        let draw = |text: &mut String, events| {
            let mut id = egui::Id::NULL;
            let output = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (response, _) = super::task_prompt_with_history(ui, text, 3, history);
                        id = response.id;
                        response.request_focus();
                    });
                },
            );
            (id, output)
        };
        draw(&mut text, vec![]);
        let (id, _) = draw(
            &mut text,
            vec![egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    ctrl: true,
                    command: true,
                    ..Default::default()
                },
            }],
        );
        let range = egui::TextEdit::load_state(&ctx, id)
            .unwrap()
            .cursor
            .char_range()
            .unwrap()
            .as_sorted_char_range();
        assert_eq!(
            range,
            0..source.chars().count(),
            "Prompt history must not consume the select-all shortcut"
        );
        let (_, output) = draw(&mut text, vec![egui::Event::Copy]);
        assert!(output.platform_output.commands.iter().any(
            |command| matches!(command,egui::OutputCommand::CopyText(value) if value==source)
        ));
        draw(&mut text, vec![egui::Event::Text("Replacement".into())]);
        assert_eq!(text, "Replacement");
    }
}

#[test]
fn elision_marks_character_line_and_measured_overflow_with_an_ellipsis() {
    assert_eq!(super::elide("Grüße界", 5), "Grüße…");
    assert_eq!(super::elide("Grüße", 5), "Grüße");
    assert_eq!(
        super::elide_first_line("Kurz\nVerborgene zweite Zeile", 100),
        "Kurz…"
    );
    assert_eq!(super::elide_first_line("Kurz", 100), "Kurz");
    let ctx = egui::Context::default();
    let source = "Ein langer Titel ohne stilles Abschneiden ".repeat(12);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for rows in [1, 2, 8] {
                let galley = ui.painter().layout_job(super::elided_text_job(
                    source.clone(),
                    egui::FontId::proportional(16.0),
                    egui::Color32::WHITE,
                    100.0,
                    rows,
                ));
                assert!(galley.elided);
                assert_eq!(galley.rows.len(), rows);
                assert_eq!(galley.rows.last().unwrap().glyphs.last().unwrap().chr, '…');
                assert_eq!(galley.job.text, source);
            }
        });
    });
    let file = factory_core::PromptFile::from_bytes(
        "lang.txt".into(),
        "Weitere Zeile\n".repeat(20).as_bytes(),
    )
    .unwrap();
    assert!(super::attachment_text(&file).unwrap().ends_with('…'));
}

use super::*;
