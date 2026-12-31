use super::*;

pub(crate) fn overview_visible(output: &egui::FullOutput) -> bool {
    output
        .shapes
        .iter()
        .filter(|entry| {
            matches!(&entry.shape,
        egui::Shape::Rect(rect) if rect.rect.height() == 54.0
            && rect.fill == crate::design::FLOW_HEADER_FILL)
        })
        .count()
        == 4
        && output.shapes.iter().any(|entry| {
            matches!(&entry.shape,
            egui::Shape::Rect(rect) if rect.rect.height() == 12.0
                && (43..=53).contains(&rect.fill.r())
                && rect.fill.g() == rect.fill.r() + 5
                && rect.fill.b() == rect.fill.r() + 12)
        })
}

#[test]
fn loading_pages_select_their_content_structure() {
    use crate::model::Page;
    for (page, kind) in [
        (Page::Tasks, Kind::Intents),
        (Page::Sessions, Kind::Chats),
        (Page::Overview, Kind::Overview),
        (Page::Infrastructure, Kind::Infrastructure),
        (Page::ProjectActivity, Kind::Agents),
        (Page::Settings, Kind::Form),
        (Page::Synchronization, Kind::Cards),
        (Page::Releases, Kind::Rows),
        (Page::Merger, Kind::Chats),
        (Page::Diagnostics, Kind::Rows),
    ] {
        assert_eq!(for_page(page), kind);
    }
}

#[test]
fn history_has_full_width_prompt_tool_and_prose_blocks() {
    for width in [24.0, 96.0, 360.0, 1200.0] {
        let ctx = egui::Context::default();
        let bounds = Rect::from_min_size(egui::pos2(16.0, 20.0), Vec2::new(width, 900.0));
        let output = ctx.run(
            crate::tests::frame_input(Vec2::new(1400.0, 1000.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| paint(ui, bounds, Kind::History));
            },
        );
        let shapes: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.left() >= bounds.left() => Some(r),
                _ => None,
            })
            .collect();
        let panels: Vec<_> = shapes
            .iter()
            .filter(|r| r.fill == Color32::from_rgb(27, 31, 39))
            .collect();
        assert_eq!(
            panels.iter().map(|r| r.rect.top()).collect::<Vec<_>>(),
            vec![20.0, 220.0, 508.0, 656.0, 856.0]
        );
        assert!(panels
            .iter()
            .all(|r| r.rect.left() == bounds.left() && r.rect.width() == width));
        assert!(shapes.iter().filter(|r| r.rect.height() == 10.0).count() > 20);
        assert!(shapes
            .iter()
            .any(|r| r.rect.width() == 6.0 && r.rect.height() == 100.0));
        assert!(shapes.iter().all(|r| bounds.contains_rect(r.rect)));
        assert!(!output
            .shapes
            .iter()
            .any(|s| matches!(s.shape, egui::Shape::Text(_))));
    }
}

#[test]
fn history_show_uses_available_height_instead_of_four_lines() {
    let ctx = egui::Context::default();
    let _ = ctx.run(
        crate::tests::frame_input(Vec2::new(800.0, 600.0), vec![]),
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let top = ui.cursor().top();
                show(ui, Kind::History);
                assert!(ui.cursor().top() - top > 500.0);
            });
        },
    );
}

#[test]
fn agent_placeholders_follow_the_responsive_card_grid() {
    for (width, columns) in [(300.0, 1), (600.0, 2), (1000.0, 3)] {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 1000.0));
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| paint(ui, rect, Kind::Agents));
            },
        );
        let cards: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.height() == 96.0 => Some(r.rect),
                _ => None,
            })
            .collect();
        assert_eq!(cards.len(), 8);
        assert_eq!(cards.iter().filter(|r| r.top() == 0.0).count(), columns);
        assert!(cards
            .iter()
            .all(|r| r.left() >= 0.0 && r.right() <= width + 0.01));
        assert_eq!(cards[columns].top(), 112.0);
        assert!(!overview_visible(&output));
    }
}

#[test]
fn intent_and_chat_cards_match_their_pills_and_icon_positions() {
    for width in [96.0, 240.0, 900.0] {
        for kind in [Kind::Intents, Kind::Chats] {
            let ctx = egui::Context::default();
            let card = Rect::from_min_size(egui::pos2(10.0, 10.0), Vec2::new(width, 96.0));
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| paint(ui, card, kind));
            });
            let pills: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.height() == 18.0 => Some(r.rect),
                    _ => None,
                })
                .collect();
            let circles: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Circle(c) => Some(c),
                    _ => None,
                })
                .collect();
            let chat = matches!(kind, Kind::Chats);
            assert_eq!(pills.len(), if chat { 2 } else { 1 });
            assert_eq!(circles.len(), if chat { 0 } else { 5 });
            assert_eq!(pills[0].left(), card.left() + 16.0);
            assert_eq!(pills[0].top(), card.top() + 14.0);
            if chat {
                assert!((pills[1].right() - (card.right() - 16.0)).abs() < 0.01);
                assert!(pills[0].right() < pills[1].left());
            }
            for circle in &circles {
                assert_eq!(circle.center.y, card.top() + 80.0);
                assert!(circle.center.x - circle.radius >= card.left() + 16.0 - 0.01);
                assert!(circle.center.x + circle.radius <= card.right() - 16.0 + 0.01);
            }
            for pair in circles.windows(2) {
                assert!(pair[0].center.x - pair[1].center.x > pair[0].radius * 2.0);
            }
            assert!(!output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.rect.top() >= card.top() + 40.0 && r.rect.height() > 10.0)),
                "the card body must contain thin text lines, not a bottom status bar");
        }
    }
}

#[test]
fn structured_layouts_have_aligned_headers_and_component_cards() {
    for (kind, columns, card_height, header_height) in [
        (Kind::Overview, 4, 96.0, 54.0),
        (Kind::Infrastructure, 3, 244.0, 12.0),
    ] {
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                paint(
                    ui,
                    Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(1200.0, 500.0)),
                    kind,
                );
            });
        });
        let rectangles: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(rect) => Some(rect.rect),
                _ => None,
            })
            .collect();
        let cards: Vec<_> = rectangles
            .iter()
            .filter(|r| r.height() == card_height && r.top() < 100.0)
            .collect();
        let headers: Vec<_> = rectangles
            .iter()
            .filter(|r| r.height() == header_height && r.top() < 40.0)
            .collect();
        assert_eq!(cards.len(), columns);
        assert_eq!(headers.len(), columns);
        for (header, card) in headers.iter().zip(&cards) {
            assert!(header.bottom() < card.top());
            assert!((header.center().x - card.center().x).abs() < 0.01);
        }
        for pair in cards.windows(2) {
            assert!(pair[0].right() < pair[1].left());
            assert!((pair[0].width() - pair[1].width()).abs() < 0.01);
        }
    }
}

#[test]
fn clipping_does_not_move_or_resize_structured_placeholders() {
    let ctx = egui::Context::default();
    let mut layouts = Vec::new();
    for left in [0.0, 150.0] {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_clip_rect(Rect::from_min_max(
                    egui::pos2(left, 0.0),
                    egui::pos2(800.0, 500.0),
                ));
                paint(
                    ui,
                    Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1200.0, 500.0)),
                    Kind::Overview,
                );
            });
        });
        layouts.push(
            output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(rect) if rect.rect.height() == 54.0 => Some(rect.rect),
                    _ => None,
                })
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(layouts[0], layouts[1]);
    assert_eq!(layouts[0].len(), 4);
}

#[test]
fn structured_skeletons_do_not_feed_parent_scroll_layout() {
    for kind in [Kind::Overview, Kind::Infrastructure] {
        for pixels_per_point in [1.0, 1.25, 1.5, 2.0] {
            let ctx = egui::Context::default();
            for frame in 0..8 {
                let mut input = egui::RawInput {
                    time: Some(frame as f64 * 0.04),
                    ..crate::tests::frame_input(Vec2::new(319.3, 217.7), vec![])
                };
                input
                    .viewports
                    .get_mut(&egui::ViewportId::ROOT)
                    .unwrap()
                    .native_pixels_per_point = Some(pixels_per_point);
                let output =
                    ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let scroll =
                                egui::ScrollArea::both().auto_shrink([false, false]).show(
                                    ui,
                                    |ui| {
                                        let before = ui.min_rect();
                                        show(ui, kind);
                                        assert_eq!(ui.min_rect(), before,
                                    "{kind:?} must paint without contributing scroll content");
                                    },
                                );
                            assert_eq!(scroll.content_size, Vec2::ZERO);
                            assert_eq!(scroll.state.offset, Vec2::ZERO);
                        });
                    });
                let rectangles = output
                    .shapes
                    .iter()
                    .filter(|entry| matches!(&entry.shape, egui::Shape::Rect(_)))
                    .count();
                let expected = if matches!(kind, Kind::Overview) {
                    1 + 4 * 11
                } else {
                    1 + 3 * 10
                };
                assert_eq!(
                    rectangles, expected,
                    "paint placeholders, never scrollbar shapes"
                );
            }
        }
    }
}

#[test]
fn structured_skeletons_never_overflow_or_show_scrollbars_across_frames() {
    for kind in [Kind::Overview, Kind::Infrastructure] {
        let ctx = egui::Context::default();
        let mut previous = None;
        for size in [
            Vec2::new(240.0, 180.0),
            Vec2::new(240.0, 180.0),
            Vec2::new(1200.0, 600.0),
            Vec2::new(1200.0, 600.0),
            Vec2::new(240.0, 180.0),
            Vec2::new(240.0, 180.0),
        ] {
            let output = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let before = ui.min_rect();
                    show(ui, kind);
                    assert_eq!(ui.min_rect(), before, "{kind:?} must not affect layout");
                });
            });
            let geometry: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) => Some((s.clip_rect, r.rect)),
                    _ => None,
                })
                .collect();
            // Panel + three placeholders per column, with their text bars.
            let expected = if matches!(kind, Kind::Overview) {
                1 + 4 * 11
            } else {
                1 + 3 * 10
            };
            assert_eq!(geometry.len(), expected, "no additional scrollbar shapes");
            if let Some((last_size, last_geometry)) = &previous {
                if *last_size == size {
                    assert_eq!(
                        &geometry, last_geometry,
                        "repaints must not move placeholders"
                    );
                }
            }
            previous = Some((size, geometry));
        }
    }
}

#[test]
fn skeletons_are_neutral_clipped_and_noninteractive_from_first_frame() {
    for kind in [
        Kind::Rows,
        Kind::Cards,
        Kind::Intents,
        Kind::Chats,
        Kind::Overview,
        Kind::Infrastructure,
        Kind::Form,
        Kind::History,
    ] {
        for width in [24.0, 240.0, 1200.0] {
            let ctx = egui::Context::default();
            let output = ctx.run(
                crate::tests::frame_input(Vec2::new(width, 400.0), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, kind));
                },
            );
            assert!(output
                .shapes
                .iter()
                .any(|s| matches!(s.shape, egui::Shape::Rect(_))));
            assert!(
                !output
                    .shapes
                    .iter()
                    .any(|s| matches!(s.shape, egui::Shape::Text(_))),
                "placeholders must not invent messages or roles"
            );
        }
    }
}
