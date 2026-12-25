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
    let glyph = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == icon => Some(text),
        _ => None,
    }).expect("visible plus glyph");
    let ink = glyph.galley.mesh_bounds.translate(glyph.pos.to_vec2());
    assert!(ink.center().distance(rect.get().center()) < 0.01);
}

#[test]
fn content_header_keeps_optional_close_and_explains_inherited_blockers() {
    for (with_close, probe_close) in [(true, true), (true, false), (false, false)] {
        let ctx = egui::Context::default();
        let reason = super::saving(true).unwrap();
        let target = std::cell::Cell::new(egui::Rect::NOTHING);
        let draw = |events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0))),
            events,
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                super::action_scope(ui, Some(reason), |ui| {
                    let (close, [switch], _) = super::content_header(ui, "OpenCode",
                        [(egui_phosphor::regular::BROWSERS, "Switch view")], None, None, true, with_close);
                    assert_eq!(close.is_some(), with_close);
                    assert!(!switch.enabled());
                    assert!(close.as_ref().is_none_or(|button| !button.enabled()));
                    target.set(if probe_close { close.unwrap().rect } else { switch.rect });
                });
            });
        });
        let _ = draw(vec![]);
        crate::tests::assert_hover_tooltip(&ctx, target.get().center(), reason, draw);
    }
}

#[test]
fn disabled_buttons_explain_local_and_inherited_blockers_without_activating() {
    use egui::{Event, PointerButton};
    use crate::i18n::{set_language, Language};

    fn contains_text(shape: &egui::epaint::Shape, expected: &str) -> bool {
        match shape {
            egui::epaint::Shape::Text(text) => text.galley.job.text == expected,
            egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| contains_text(s, expected)),
            _ => false,
        }
    }

    for (language, offline, saving) in [
        (Language::German, "Keine Verbindung zum Server.", "Änderungen werden gerade gespeichert."),
        (Language::English, "No connection to the server.", "Changes are being saved."),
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
                        let button = super::icon_button(ui, egui_phosphor::regular::CHECK,
                            "Test action", super::offline(!local));
                        assert_eq!(button.enabled(), !local && !inherited);
                        activated |= button.clicked();
                    });
                });
            };
            // Lay out the control, then hover and finally click it.
            let _ = ctx.run(egui::RawInput { time: Some(0.0), ..Default::default() }, &mut draw);
            let pointer = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-icon-button", "Test action"))).unwrap()).center();
            let mut shapes = vec![];
            for frame in 1..8 {
                shapes = ctx.run(egui::RawInput { time: Some(f64::from(frame)),
                    events: vec![Event::PointerMoved(pointer)], ..Default::default() }, &mut draw).shapes;
            }
            let has_text = |text| shapes.iter().any(|s| contains_text(&s.shape, text));
            assert!(has_text(expected), "missing tooltip: {expected}");
            assert_eq!(has_text("Test action"), !local && !inherited);
            for (time, pressed) in [(8.0, true), (8.05, false)] {
                let _ = ctx.run(egui::RawInput { time: Some(time), events: vec![Event::PointerButton {
                    pos: pointer, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
                }], ..Default::default() }, &mut draw);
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
                super::ticket_title(ui, kind, reference, "Beispiel", egui::FontId::proportional(16.0), 300.0);
            });
        });
        let position = |label: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos.x),
            _ => None,
        }).unwrap();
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
            ui.allocate_space(egui::vec2(ui.available_width(), super::settings_body_height(ui, bottom)));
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
    let app=crate::tests::fixture();
    let ctx=app.backend.context().clone();
    let draw=|events| {
        let mut rects=vec![];
        let output=ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(820.0,560.0))),
            events,..Default::default()
        },|ctx| {
            egui::CentralPanel::default().show(ctx,|ui| {
                rects.push(ui.button("Anzeigen").rect);
                rects.push(super::accent_button(ui,egui::Button::new("Einreihen"),None,super::primary_action_fill()).rect);
                rects.push(ui.add_enabled(false,egui::Button::new("Deaktiviert")).rect);
                rects.push(egui::ComboBox::from_id_salt("cursor-dropdown")
                    .selected_text("Auswahl").show_ui(ui,|ui|{ui.label("Option");}).response
                    .on_hover_cursor(egui::CursorIcon::PointingHand).rect);
                rects.push(super::accent_button(ui,egui::Button::new("Löschen"),None,crate::app::RED.gamma_multiply(0.7)).rect);
                ui.separator();
                ui.horizontal(|ui| {ui.label("Links");ui.separator();ui.label("Rechts");});
            });
        });
        (output,rects)
    };
    let (_,rects)=draw(vec![]);
    for index in [0,1,3,4] {
        let _=draw(vec![egui::Event::PointerMoved(rects[index].center())]);
        let (output,_)=draw(vec![]);
        assert_eq!(output.platform_output.cursor_icon,egui::CursorIcon::PointingHand,"Control {index}");
        for (button_index,rect) in rects.iter().enumerate() {
            let painted=output.shapes.iter().find_map(|shape|match &shape.shape {
                egui::epaint::Shape::Rect(r) if r.rect==*rect=>Some(r),
                _=>None,
            }).unwrap();
            assert_eq!(painted.stroke.width,0.0,"Buttons must not have a border");
            if button_index==1 {
                assert_eq!(painted.fill, if index==1 {super::primary_action_hover_fill()} else {super::primary_action_fill()});
            } else if button_index==index {
                assert_eq!(painted.fill,super::HOVER_FILL);
            }
        }
        let lines:Vec<_>=output.shapes.iter().filter_map(|shape|match &shape.shape {
            egui::epaint::Shape::LineSegment{stroke,..}=>Some(stroke.color),
            _=>None,
        }).collect();
        assert!(lines.len()>=2);
        assert!(lines.iter().all(|color|*color==super::SEPARATOR_COLOR));
    }
}


#[test]
fn tab_label_and_leading_icon_share_the_available_space() {
    let app=crate::tests::fixture();
    let ctx=app.backend.context().clone();
    let mut layouts=vec![];
    let _=ctx.run(egui::RawInput::default(),|ctx| {
        egui::CentralPanel::default().show(ctx,|ui| {
            for closable in [false,true] {
                let (response,_)=super::tab_with_icon(ui,Some(egui_phosphor::regular::FACTORY),
                    "Factory",false,220.0,closable);
                layouts.push((closable,ctx.data_mut(|d|d.get_temp::<(f32,f32,egui::Rect)>(
                    response.id.with("test-tab-alignment"),
                )).unwrap()));
            }
        });
    });
    for (closable,(left,right,rect)) in layouts {
        let expected=rect.center().x + super::TAB_ICON_SPACE / 2.0 - if closable {16.0}else{0.0};
        assert!(((left+right)/2.0-expected).abs()<0.1);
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
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO, egui::vec2(820.0, 560.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (response, close) = super::tab(ui, "Langer Sessiontitel", false, 220.0, true);
                    clicks = (response.clicked(), close);
                    geometry = ctx.data_mut(|d| d.get_temp::<(
                        egui::Rect, egui::Pos2, egui::Pos2, egui::Rect, bool,
                    )>(response.id.with("test-tab-content")));
                });
            },
        );
        (output, geometry.unwrap(), clicks)
    };
    let (_, (tab, title_center, icon_center, close_rect, _), _) = draw(vec![]);
    assert!((title_center.y - icon_center.y).abs() < 0.1);
    assert!((icon_center.y - tab.center().y).abs() < 0.1);
    assert!(tab.contains_rect(close_rect), "Close target must not expand below the tab");
    for pos in [title_center, close_rect.center()] {
        let _ = draw(vec![egui::Event::PointerMoved(pos)]);
        let (output, (_, _, _, _, hovered), _) = draw(vec![]);
        assert!(hovered);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::epaint::Shape::Rect(r)
                if r.rect == tab && r.fill == egui::Color32::from_rgb(54, 65, 81)
        )), "The tab hover background must remain visible over its close icon");
    }
    let pos = close_rect.center();
    let (_, _, (activated, closed)) = draw(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed:true,modifiers:egui::Modifiers::NONE},
        egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed:false,modifiers:egui::Modifiers::NONE},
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
        let ctx=egui::Context::default();
        let source="First line\nGrüße 界";
        let mut text=source.to_owned();
        let draw=|text:&mut String,events|{
            let mut id=egui::Id::NULL;
            let output=ctx.run(egui::RawInput {events,..Default::default()},|ctx|{
                egui::CentralPanel::default().show(ctx,|ui|{
                    let (response,_)=super::task_prompt_with_history(ui,text,3,history);
                    id=response.id;
                    response.request_focus();
                });
            });
            (id,output)
        };
        draw(&mut text,vec![]);
        let (id,_)=draw(&mut text,vec![egui::Event::Key {
            key:egui::Key::A,physical_key:None,pressed:true,repeat:false,
            modifiers:egui::Modifiers {ctrl:true,command:true,..Default::default()},
        }]);
        let range=egui::TextEdit::load_state(&ctx,id).unwrap().cursor.char_range().unwrap().as_sorted_char_range();
        assert_eq!(range,0..source.chars().count(),"Prompt history must not consume the select-all shortcut");
        let (_,output)=draw(&mut text,vec![egui::Event::Copy]);
        assert!(output.platform_output.commands.iter().any(|command|
            matches!(command,egui::OutputCommand::CopyText(value) if value==source)));
        draw(&mut text,vec![egui::Event::Text("Replacement".into())]);
        assert_eq!(text,"Replacement");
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
#[test]
fn status_pills_use_the_same_opaque_light_fill_on_every_surface() {
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    for (color, rgb) in [
        (crate::app::GREEN, [59, 119, 102]),
        (crate::app::BLUE, [41, 90, 145]),
        (crate::app::PURPLE, [98, 92, 147]),
        (crate::app::AMBER, [127, 113, 79]),
        (crate::app::RED, [129, 80, 89]),
        (crate::app::MUTED, [95, 109, 127]),
    ] {
        let expected = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        assert_eq!(pill_fill(color), expected);
        for surface in [Color32::BLACK, FLOW_TASK_FILL, HOVER_FILL] {
            for variant in ["standard", "compact", "card", "picker", "badge", "header"] {
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::new().fill(surface)).show(ctx, |ui| {
                        match variant {
                            "standard" => status_badge(ui, "Status".into(), color, false),
                            "compact" => { compact_status_pill(ui, "Status", color, 220.0); }
                            "card" => IntentCardPill::status(ui, "INT-1", "Status", color, None, 220.0).show(ui),
                            "picker" => { session_choice(ui, "Session", Some(("Status", color)), false); }
                            "badge" => crate::app::badge(ui, "Status", color),
                            "header" => { content_header(ui, "Session", [], Some(("Status", color)), None, true, false); }
                            _ => unreachable!(),
                        }
                    });
                });
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(rect) if rect.fill == expected)),
                    "{variant}: {color:?} on {surface:?} must use the shared opaque fill");
            }
        }
    }
}

#[test]
fn compact_status_pill_centers_visible_text_and_icons_in_header_and_sidebar() {
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    for (frame, (label, color, in_header)) in [
        ("Abgeschlossen", crate::app::GREEN, true),
        ("Completed", crate::app::GREEN, false),
        ("Implementieren", crate::app::BLUE, true),
        ("Implementieren", crate::app::BLUE, false),
    ].into_iter().enumerate() {
        let output = ctx.run(egui::RawInput { time: Some(frame as f64 * 0.3), ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                if in_header {
                    content_header(ui, "Session", [], Some((label, color)), None, true, false);
                } else {
                    ui.horizontal_top(|ui| {
                        ui.small("Intent");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            compact_status_pill(ui, label, color, 150.0);
                        });
                    });
                }
            });
        });
        let pill = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(r) if r.fill == pill_fill(color) => Some(r.rect),
            _ => None,
        }).expect("status pill background");
        for glyphs in [label, status_icon(color)] {
            let ink = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.job.text == glyphs => Some(t.visual_bounding_rect()),
                _ => None,
            }).expect("painted status glyphs");
            assert!(pill.contains_rect(ink), "{glyphs} must be inside the pill");
            assert!((ink.center().y - pill.round_to_pixels(output.pixels_per_point).center().y).abs()
                <= 0.51 / output.pixels_per_point,
                "{glyphs} must be visually centered: {ink:?} in {pill:?}");
        }
    }
}

#[test]
fn status_pill_icon_stays_on_the_label_axis_after_pixel_rounding() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        for (frame, (label, color)) in [
            ("YOLO-269: Abgeschlossen", crate::app::GREEN),
            ("In Bearbeitung", crate::app::BLUE),
            ("Review", crate::app::BLUE),
            ("Wartet auf Rückfrage", crate::app::PURPLE),
            ("Wartet auf Runner", crate::app::AMBER),
            ("Fehlgeschlagen", crate::app::RED),
            ("Abgebrochen", crate::app::MUTED),
        ].into_iter().enumerate() {
            for variant in ["standard", "compact", "card", "picker"] {
                let mut input = egui::RawInput { time: Some(frame as f64 * 0.31), ..Default::default() };
                input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(0.35);
                        match variant {
                            "standard" => crate::app::status_badge(ui, label, color),
                            "compact" => { compact_status_pill(ui, label, color, 220.0); }
                            "card" => IntentCardPill::status(ui, "", label, color,
                                Some(gear_angle(ui, color == crate::app::BLUE)), 220.0).show(ui),
                            "picker" => { session_choice(ui, "Session", Some((label, color)), false); }
                            _ => unreachable!(),
                        }
                    });
                });
                let ppp = output.pixels_per_point;
                assert_eq!(ppp, scale);
                let mesh_bounds = |find: &dyn Fn(&egui::Shape) -> bool| {
                    let shape = output.shapes.iter().find(|clipped| find(&clipped.shape))
                        .unwrap_or_else(|| panic!("missing shape for {variant}: {label}"));
                    let primitives = ctx.tessellate(vec![shape.clone()], ppp);
                    let egui::epaint::Primitive::Mesh(mesh) = &primitives[0].primitive else {
                        panic!("expected a mesh for {variant}: {label}");
                    };
                    mesh.calc_bounds()
                };
                let fill = pill_fill(color);
                let pill = mesh_bounds(&|s| matches!(s, egui::Shape::Rect(r) if r.fill == fill));
                let displayed = if variant == "card" { flow_status_text(label) } else { label };
                let text = mesh_bounds(&|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == displayed));
                for shape in &output.shapes {
                    if let egui::Shape::Text(t) = &shape.shape {
                        if t.galley.text() == displayed || t.galley.text() == status_icon(color) {
                            assert_eq!(t.fallback_color, Color32::WHITE);
                            for row in &t.galley.rows {
                                assert!(row.visuals.mesh.vertices.iter().all(|v| v.color == Color32::WHITE),
                                    "{variant} ({label}): pill text and icon must be white");
                            }
                        }
                    }
                }
                assert!(pill.contains_rect(text));
                if variant == "card" && color == crate::app::MUTED {
                    continue; // Neutral card pills deliberately have no icon.
                }
                let icon = mesh_bounds(&|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == status_icon(color)));
                assert!(pill.contains_rect(text) && pill.contains_rect(icon) && icon.right() < text.left());
                assert!((text.center().y - pill.center().y).abs() * ppp <= 0.51,
                    "{variant} ({label}, {scale}×): label {text:?} off center in {pill:?}");
                assert!((icon.center().y - text.center().y).abs() * ppp < 0.01,
                    "{variant} ({label}, {scale}×): icon {icon:?} off the label axis {text:?}");
            }
        }
    }
}

#[test]
fn identity_token_count_and_action_pills_keep_white_contents_and_shared_fills() {
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    for color in [crate::app::GREEN, crate::app::BLUE, crate::app::PURPLE,
        crate::app::AMBER, crate::app::RED, crate::app::MUTED] {
        for variant in ["badge", "ticket", "token", "card-token", "count", "action"] {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    match variant {
                        "badge" => crate::app::badge(ui, "Badge", color),
                        "ticket" => { ticket_pill(ui, "INT-1"); }
                        "token" => token_pill(ui, Some("1.234 Tks")),
                        "card-token" => IntentCardPill::tokens(ui, Some(1234)).unwrap().show(ui),
                        "count" => { navigation_row_content(ui, None, "", false, &[(7, color)],
                            None, None, LIST_ROW_HEIGHT, 0.0); }
                        "action" => { intent_card_pill_action(ui, ACCEPTANCE_ICON, "Accept", None); }
                        _ => unreachable!(),
                    }
                });
            });
            let expected_fill = match variant {
                "ticket" => Color32::from_rgb(42, 47, 56),
                "card-token" | "token" => pill_fill(crate::app::MUTED),
                "count" => pill_fill(color),
                "action" => FLOW_ACTION_FILL,
                _ => pill_fill(color),
            };
            assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.fill == expected_fill)), "{variant}: background changed");
            let contents: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if !t.galley.text().is_empty() => Some(t),
                _ => None,
            }).collect();
            assert!(!contents.is_empty(), "{variant}: missing contents");
            for text in contents {
                for row in &text.galley.rows {
                    assert!(row.visuals.mesh.vertices.iter().all(|v| v.color == Color32::WHITE),
                        "{variant}: pill contents must be white");
                }
            }
        }
    }
}

#[test]
fn session_choices_wrap_titles_and_put_status_pills_at_the_top_right() {
    let ctx = egui::Context::default();
    let title="Können wir in der Konsole auch Mausbedienung ermöglichen und die vollständige Sessionbezeichnung mehrzeilig anzeigen?";
    for _ in 0..3 {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(536.0, 500.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    session_choice(
                        ui,
                        title,
                        Some((crate::tr!("Fertig"), crate::app::GREEN)),
                        false,
                    );
                    session_choice(
                        ui,
                        "Kurz",
                        Some(("Braucht Antwort", crate::app::PURPLE)),
                        true,
                    );
                });
            },
        );
    }
    let geometry = |title| {
        ctx.data_mut(|d| {
            d.get_temp::<(egui::Rect, egui::Rect, Option<egui::Rect>, usize)>(egui::Id::new((
                "test-session-choice",
                title,
            )))
        })
        .unwrap()
    };
    let (row, text, pill, lines) = geometry(title);
    let (short_row, _, _, _) = geometry("Kurz");
    let pill = pill.unwrap();
    assert_eq!(row.width(), short_row.width());
    assert!(
        lines >= 2,
        "Full session titles must wrap instead of truncating"
    );
    assert!(text.right() + 10.0 <= pill.left());
    assert!((text.top() - pill.top()).abs() < 1.0);
    assert!((row.right() - pill.right() - 10.0).abs() < 1.0);
    assert!(row.contains_rect(text) && row.contains_rect(pill));
}
#[test]
fn attachment_metadata_is_only_painted_in_the_hover_tooltip() {
    for hovered in [false, true] {
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
        let mut shapes = vec![];
        for frame in 0..8 {
            shapes = ctx
                .run(
                    egui::RawInput {
                        time: Some(frame as f64),
                        events: vec![egui::Event::PointerMoved(if hovered {
                            egui::pos2(40.0, 40.0)
                        } else {
                            egui::pos2(400.0, 400.0)
                        })],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            attachment_tile(ui, "notizen.txt", "text/plain · 28 KiB", None, |ui| {
                                ui.label("Preview")
                            });
                        });
                    },
                )
                .shapes;
        }
        fn has_text(shape: &egui::epaint::Shape, expected: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(text) => {
                    text.galley.job.text.contains(expected)
                }
                egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|shape| has_text(shape, expected)),
                _ => false,
            }
        }
        for expected in ["notizen.txt", "Datei", "28 KiB"] {
            assert_eq!(shapes.iter().any(|s| has_text(&s.shape, expected)), hovered, "{expected}");
        }
    }
}
#[test]
fn compact_attachment_tiles_wrap_and_keep_the_x_at_the_top_right() {
    let ctx = egui::Context::default();
    for _ in 0..3 {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(276.0, 400.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(260.0);
                    ui.horizontal_wrapped(|ui| {
                        for name in ["a", "b", "c"] {
                            attachment_tile(ui, name, "text/plain", None, |ui| ui.label("Preview"));
                        }
                    });
                });
            },
        );
    }
    let tiles: [egui::Rect; 3] = ["a", "b", "c"].map(|name| {
        ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-attachment-tile", name))))
            .unwrap()
    });
    assert_eq!(tiles[0].size(), ATTACHMENT_SIZE);
    assert_eq!(tiles[0].top(), tiles[1].top());
    assert!(tiles[2].top() >= tiles[0].bottom(), "{tiles:?}");
    let close: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-attachment-remove", "a"))))
        .unwrap();
    assert!(tiles[0].contains_rect(close));
    assert!((tiles[0].right() - close.right() - 2.0).abs() < 1.0);
    assert!((close.top() - tiles[0].top() - 2.0).abs() < 1.0);
}
#[test]
fn text_thumbnails_are_bounded_literal_text_including_html_not_active_content() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut file = factory_core::PromptFile::from_bytes(
        "seite.html".into(),
        b"<html><img src='https://invalid/image'></html>",
    )
    .unwrap();
    assert!(attachment_text(&file).unwrap().starts_with("<html>"));
    file.data = STANDARD.encode("Zeile\n".repeat(1000));
    assert!(attachment_text(&file).unwrap().lines().count() <= 12);
    file.data = STANDARD.encode([0, 1, 2, 3]);
    assert!(attachment_text(&file).is_none());
    file.name = "archiv.zip".into();
    file.data = STANDARD.encode("plain but not a text file");
    assert!(attachment_text(&file).is_none());
}
