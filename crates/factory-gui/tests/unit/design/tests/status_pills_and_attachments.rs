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
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().fill(surface))
                        .show(ctx, |ui| match variant {
                            "standard" => status_badge(ui, "Status".into(), color, false),
                            "compact" => {
                                compact_status_pill(ui, "Status", color, 220.0);
                            }
                            "card" => {
                                IntentCardPill::status(ui, "INT-1", "Status", color, None, 220.0)
                                    .show(ui)
                            }
                            "picker" => {
                                session_choice(ui, "Session", Some(("Status", color)), false);
                            }
                            "badge" => crate::app::badge(ui, "Status", color),
                            "header" => {
                                content_header(
                                    ui,
                                    "Session",
                                    [],
                                    Some(("Status", color)),
                                    None,
                                    true,
                                    false,
                                );
                            }
                            _ => unreachable!(),
                        });
                });
                assert!(
                    output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(rect) if rect.fill == expected)),
                    "{variant}: {color:?} on {surface:?} must use the shared opaque fill"
                );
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
    ]
    .into_iter()
    .enumerate()
    {
        let output = ctx.run(
            egui::RawInput {
                time: Some(frame as f64 * 0.3),
                ..Default::default()
            },
            |ctx| {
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
            },
        );
        let pill = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(r) if r.fill == pill_fill(color) => Some(r.rect),
                _ => None,
            })
            .expect("status pill background");
        for glyphs in [label, status_icon(color)] {
            let ink = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.job.text == glyphs => {
                        Some(t.visual_bounding_rect())
                    }
                    _ => None,
                })
                .expect("painted status glyphs");
            assert!(pill.contains_rect(ink), "{glyphs} must be inside the pill");
            assert!(
                (ink.center().y - pill.round_to_pixels(output.pixels_per_point).center().y).abs()
                    <= 0.51 / output.pixels_per_point,
                "{glyphs} must be visually centered: {ink:?} in {pill:?}"
            );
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
        ]
        .into_iter()
        .enumerate()
        {
            for variant in ["standard", "compact", "card", "picker"] {
                let mut input = egui::RawInput {
                    time: Some(frame as f64 * 0.31),
                    ..Default::default()
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(scale);
                let output = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(0.35);
                        match variant {
                            "standard" => crate::app::status_badge(ui, label, color),
                            "compact" => {
                                compact_status_pill(ui, label, color, 220.0);
                            }
                            "card" => IntentCardPill::status(
                                ui,
                                "",
                                label,
                                color,
                                Some(gear_angle(ui, color == crate::app::BLUE)),
                                220.0,
                            )
                            .show(ui),
                            "picker" => {
                                session_choice(ui, "Session", Some((label, color)), false);
                            }
                            _ => unreachable!(),
                        }
                    });
                });
                let ppp = output.pixels_per_point;
                assert_eq!(ppp, scale);
                let mesh_bounds = |find: &dyn Fn(&egui::Shape) -> bool| {
                    let shape = output
                        .shapes
                        .iter()
                        .find(|clipped| find(&clipped.shape))
                        .unwrap_or_else(|| panic!("missing shape for {variant}: {label}"));
                    let primitives = ctx.tessellate(vec![shape.clone()], ppp);
                    let egui::epaint::Primitive::Mesh(mesh) = &primitives[0].primitive else {
                        panic!("expected a mesh for {variant}: {label}");
                    };
                    mesh.calc_bounds()
                };
                let fill = pill_fill(color);
                let pill = mesh_bounds(&|s| matches!(s, egui::Shape::Rect(r) if r.fill == fill));
                let displayed = if variant == "card" {
                    flow_status_text(label)
                } else {
                    label
                };
                let text = mesh_bounds(
                    &|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == displayed),
                );
                for shape in &output.shapes {
                    if let egui::Shape::Text(t) = &shape.shape {
                        if t.galley.text() == displayed || t.galley.text() == status_icon(color) {
                            assert_eq!(t.fallback_color, Color32::WHITE);
                            for row in &t.galley.rows {
                                assert!(
                                    row.visuals
                                        .mesh
                                        .vertices
                                        .iter()
                                        .all(|v| v.color == Color32::WHITE),
                                    "{variant} ({label}): pill text and icon must be white"
                                );
                            }
                        }
                    }
                }
                assert!(pill.contains_rect(text));
                if variant == "card" && color == crate::app::MUTED {
                    continue; // Neutral card pills deliberately have no icon.
                }
                let icon = mesh_bounds(
                    &|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == status_icon(color)),
                );
                assert!(
                    pill.contains_rect(text)
                        && pill.contains_rect(icon)
                        && icon.right() < text.left()
                );
                assert!(
                    (text.center().y - pill.center().y).abs() * ppp <= 0.51,
                    "{variant} ({label}, {scale}×): label {text:?} off center in {pill:?}"
                );
                assert!(
                    (icon.center().y - text.center().y).abs() * ppp < 0.01,
                    "{variant} ({label}, {scale}×): icon {icon:?} off the label axis {text:?}"
                );
            }
        }
    }
}

#[test]
fn identity_token_count_and_action_pills_keep_white_contents_and_shared_fills() {
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    for color in [
        crate::app::GREEN,
        crate::app::BLUE,
        crate::app::PURPLE,
        crate::app::AMBER,
        crate::app::RED,
        crate::app::MUTED,
    ] {
        for variant in ["badge", "ticket", "token", "card-token", "count", "action"] {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| match variant {
                    "badge" => crate::app::badge(ui, "Badge", color),
                    "ticket" => {
                        ticket_pill(ui, "INT-1");
                    }
                    "token" => token_pill(ui, Some("1.234 Tks")),
                    "card-token" => IntentCardPill::tokens(ui, Some(1234)).unwrap().show(ui),
                    "count" => {
                        navigation_row_content(
                            ui,
                            None,
                            "",
                            false,
                            &[(7, color)],
                            None,
                            None,
                            LIST_ROW_HEIGHT,
                            0.0,
                        );
                    }
                    "action" => {
                        intent_card_pill_action(ui, ACCEPTANCE_ICON, "Accept", None);
                    }
                    _ => unreachable!(),
                });
            });
            let expected_fill = match variant {
                "ticket" => Color32::from_rgb(42, 47, 56),
                "card-token" | "token" => pill_fill(crate::app::MUTED),
                "count" => pill_fill(color),
                "action" => FLOW_ACTION_FILL,
                _ => pill_fill(color),
            };
            assert!(
                output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.fill == expected_fill)),
                "{variant}: background changed"
            );
            let contents: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if !t.galley.text().is_empty() => Some(t),
                    _ => None,
                })
                .collect();
            assert!(!contents.is_empty(), "{variant}: missing contents");
            for text in contents {
                for row in &text.galley.rows {
                    assert!(
                        row.visuals
                            .mesh
                            .vertices
                            .iter()
                            .all(|v| v.color == Color32::WHITE),
                        "{variant}: pill contents must be white"
                    );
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
            crate::tests::frame_input(egui::vec2(536.0, 500.0), vec![]),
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
                egui::epaint::Shape::Text(text) => text.galley.job.text.contains(expected),
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().any(|shape| has_text(shape, expected))
                }
                _ => false,
            }
        }
        for expected in ["notizen.txt", "Datei", "28 KiB"] {
            assert_eq!(
                shapes.iter().any(|s| has_text(&s.shape, expected)),
                hovered,
                "{expected}"
            );
        }
    }
}
#[test]
fn compact_attachment_tiles_wrap_and_keep_the_x_at_the_top_right() {
    let ctx = egui::Context::default();
    for _ in 0..3 {
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(276.0, 400.0), vec![]),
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
