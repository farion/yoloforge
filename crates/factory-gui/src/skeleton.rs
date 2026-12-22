//! Content placeholders only: never use these for writes or background refreshes.
use egui::{Color32, Rect, Sense, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Rows,
    Cards,
    Agents,
    Intents,
    Chats,
    Overview,
    Infrastructure,
    Form,
    History,
}

pub(crate) fn for_page(page: crate::model::Page) -> Kind {
    use crate::model::Page;
    match page {
        Page::Tasks => Kind::Intents,
        Page::Sessions => Kind::Chats,
        Page::Overview => Kind::Overview,
        Page::Infrastructure => Kind::Infrastructure,
        Page::ProjectActivity => Kind::Agents,
        Page::Settings => Kind::Form,
        Page::Synchronization => Kind::Cards,
        Page::Orchestrator | Page::Reviewer | Page::Supervisor | Page::Memorizer | Page::Merger => Kind::Chats,
        _ => Kind::Rows,
    }
}

pub(crate) fn show(ui: &mut Ui, kind: Kind) {
    if matches!(kind, Kind::Overview | Kind::Infrastructure) {
        // Paint only: allocating even the available size feeds the parent scroll
        // layout (and may be unbounded inside a ScrollArea). A loading canvas
        // must never contribute content size, including at fractional UI scales.
        let viewport = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if !viewport.is_positive() || !viewport.is_finite() { return; }
        let response = ui.interact(viewport, ui.id().with("structured-skeleton"), Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(
            egui::WidgetType::ProgressIndicator, false, crate::tr!("Wird geladen …")));
        let min_width = if matches!(kind, Kind::Overview) {
            4.0 * crate::design::FLOW_MIN_CARD_WIDTH + 64.0 + 3.0 * crate::design::FLOW_COLUMN_GAP
        } else { 780.0 };
        let rect = Rect::from_min_size(viewport.min,
            viewport.size().max(Vec2::new(min_width, 330.0)));
        let mut clipped = ui.new_child(egui::UiBuilder::new().max_rect(viewport));
        clipped.set_clip_rect(viewport.intersect(ui.clip_rect()));
        paint(&clipped, rect, kind);
        return;
    }
    let height: f32 = match kind {
        Kind::Agents => ui.available_height().max(0.0),
        Kind::History => ui.available_height().clamp(0.0, 720.0),
        Kind::Rows => 240.0,
        Kind::Form => 288.0,
        _ => 330.0,
    };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height.min(ui.available_height().max(0.0))),
        Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(
        egui::WidgetType::ProgressIndicator, false, crate::tr!("Wird geladen …")));
    paint(ui, rect, kind);
}

pub(crate) fn tail(ui: &mut Ui, kind: Kind) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 112.0), Sense::hover());
    paint(ui, rect, kind);
}

pub(crate) fn paint(ui: &Ui, rect: Rect, kind: Kind) {
    // Clip the paint, not the layout: scrolling must not reshape placeholders.
    let clip = rect.intersect(ui.clip_rect());
    if !clip.is_positive() || !rect.is_finite() { return; }
    let motion = ui.style().animation_time > 0.0;
    let pulse = if motion { ui.input(|i| (i.time * std::f64::consts::TAU / 2.4).sin() as f32 * 0.5 + 0.5) } else { 0.5 };
    let tone = (43.0 + pulse * 10.0) as u8;
    let color = Color32::from_rgb(tone, tone + 5, tone + 12);
    let painter = ui.painter().with_clip_rect(clip);
    if motion { ui.ctx().request_repaint_after(std::time::Duration::from_millis(40)); }
    if matches!(kind, Kind::Overview | Kind::Infrastructure) {
        paint_structure(&painter, rect, kind, color);
        return;
    }
    if kind == Kind::History {
        paint_history(&painter, rect, color);
        return;
    }
    if kind == Kind::Agents {
        let columns = crate::project_agents::columns(rect.width());
        let gap = crate::design::FLOW_COLUMN_GAP;
        let width = ((rect.width() - gap * (columns - 1) as f32) / columns as f32).max(0.0);
        for index in 0..8 {
            let x = rect.left() + (index % columns) as f32 * (width + gap);
            let y = rect.top() + (index / columns) as f32 * 112.0;
            if y >= rect.bottom() { break; }
            painter.rect_filled(Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 96.0)), 8,
                Color32::from_rgb(27, 31, 39));
            let inner = (width - 32.0).max(0.0);
            for (left, top, w, h) in [
                (16.0, 14.0, inner.min(18.0), 18.0),
                (46.0, 18.0, (inner - 30.0).max(0.0) * 0.7, 12.0),
                (16.0, 42.0, inner.min(90.0), 18.0),
                (16.0, 72.0, inner * 0.9, 10.0),
            ] {
                painter.rect_filled(Rect::from_min_size(egui::pos2(x + left, y + top), Vec2::new(w, h)), 4, color);
            }
        }
        return;
    }
    let columns = 1;
    let gap = 16.0;
    let width = ((rect.width() - gap * (columns - 1) as f32) / columns as f32).max(0.0);
    let step = match kind { Kind::Rows => 64.0, Kind::Form => 84.0, _ => 112.0 };
    for column in 0..columns {
        let x = rect.left() + column as f32 * (width + gap);
        for row in 0..4 {
            let y = rect.top() + row as f32 * step;
            if y >= rect.bottom() { break; }
            let line = |x, y, w, h| {
                painter.rect_filled(Rect::from_min_size(egui::pos2(x, y), Vec2::new(w, h)), 4, color);
            };
            if matches!(kind, Kind::Intents | Kind::Chats) {
                paint_list_card(&painter, Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 96.0)), kind, color);
            } else if matches!(kind, Kind::Cards) {
                painter.rect_filled(Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 96.0)), 8,
                    Color32::from_rgb(27, 31, 39));
                line(x + 16.0, y + 16.0, (width - 32.0).max(0.0) * 0.7, 12.0);
                line(x + 16.0, y + 38.0, (width - 32.0).max(0.0) * 0.9, 10.0);
                line(x + 16.0, y + 62.0, (width - 32.0).clamp(0.0, 90.0), 16.0);
            } else {
                line(x, y + 4.0, width * if row % 2 == 0 { 0.68 } else { 0.46 }, 10.0);
                line(x, y + 26.0, width * 0.3, if matches!(kind, Kind::Form) { 32.0 } else { 10.0 });
            }
        }
    }
}

fn paint_history(painter: &egui::Painter, rect: Rect, color: Color32) {
    let inset = 22.0_f32.min(rect.width() * 0.25);
    let inner = (rect.width() - 2.0 * inset).max(0.0);
    let bar = |x, y, width, height: f32, fill| {
        if y < rect.height() && width > 0.0 {
            painter.rect_filled(Rect::from_min_size(
                rect.min + egui::vec2(x, y),
                Vec2::new(width, height.min(rect.height() - y))), 3, fill);
        }
    };
    // Prompt, prose, tool output, prose and a compact tool group. Only neutral
    // geometry: never imply a real message, action, role or execution status.
    let mut top = 0.0;
    while top < rect.height() {
        for (offset, height) in [(0.0, 100.0), (200.0, 132.0), (488.0, 56.0)] {
            bar(0.0, top + offset, rect.width(), height, Color32::from_rgb(27, 31, 39));
        }
        bar(0.0, top, rect.width().min(6.0), 100.0, color);
        for (offset, fractions) in [
            (22.0, &[0.78, 0.92, 0.56][..]),
            (124.0, &[0.90, 0.73, 0.46][..]),
            (222.0, &[0.32, 0.83, 0.65, 0.48][..]),
            (356.0, &[0.86, 0.96, 0.63, 0.78, 0.42][..]),
            (510.0, &[0.38][..]),
            (568.0, &[0.88, 0.59][..]),
        ] {
            for (line, fraction) in fractions.iter().enumerate() {
                bar(inset, top + offset + line as f32 * 20.0, inner * fraction, 10.0, color);
            }
        }
        top += 636.0;
    }
}

fn paint_list_card(painter: &egui::Painter, rect: Rect, kind: Kind, color: Color32) {
    painter.rect_filled(rect, 8, Color32::from_rgb(27, 31, 39));
    let inset = 16.0_f32.min(rect.width() * 0.5);
    let inner = (rect.width() - 2.0 * inset).max(0.0);
    let pill_width = (inner * 0.42).min(90.0);
    let pill = |x| {
        painter.rect_filled(Rect::from_min_size(egui::pos2(x, rect.top() + 14.0),
            Vec2::new(pill_width, 18.0)), 9, color);
    };
    pill(rect.left() + inset);
    if matches!(kind, Kind::Chats) {
        pill(rect.right() - inset - pill_width);
    }
    for (top, width, height) in [(44.0, inner * 0.9, 10.0), (64.0, inner * 0.6, 8.0)] {
        painter.rect_filled(Rect::from_min_size(egui::pos2(rect.left() + inset, rect.top() + top),
            Vec2::new(width, height)), 4, color);
    }
    if matches!(kind, Kind::Intents) {
        let radius = (inner / 14.0).min(8.0);
        for index in 0..5 {
            painter.circle_filled(egui::pos2(rect.right() - inset - radius - index as f32 * radius * 3.0,
                rect.top() + 80.0), radius, color);
        }
    }
}

fn paint_structure(painter: &egui::Painter, rect: Rect, kind: Kind, color: Color32) {
    let overview = matches!(kind, Kind::Overview);
    let columns = if overview { 4 } else { 3 };
    let inset = if overview { 32.0 } else { 24.0 };
    let gap = if overview { crate::design::FLOW_COLUMN_GAP } else { 48.0 };
    let width = ((rect.width() - 2.0 * inset - gap * (columns - 1) as f32) / columns as f32).max(0.0);
    let bar = |x, y, w: f32, h| {
        painter.rect_filled(Rect::from_min_size(egui::pos2(x, y), Vec2::new(w.max(0.0), h)), 4, color);
    };
    for column in 0..columns {
        let x = rect.left() + inset + column as f32 * (width + gap);
        let y = rect.top() + 12.0;
        if overview {
            painter.rect_filled(Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 54.0)),
                8, crate::design::FLOW_HEADER_FILL);
            bar(x + 12.0, y + 17.0, 20.0, 20.0);
            bar(x + 42.0, y + 21.0, (width - 58.0) * 0.7, 12.0);
        } else {
            bar(x + width * 0.3, y + 4.0, width * 0.4, 12.0);
        }
        let top = y + if overview { 68.0 } else { 42.0 };
        let height = if overview { 96.0 } else { 244.0 };
        for row in 0..if overview { 2 } else { 1 } {
            let y = top + row as f32 * (height + crate::design::FLOW_CARD_GAP);
            painter.rect_filled(Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, height)),
                8, Color32::from_rgb(27, 31, 39));
            let inner = (width - 32.0).max(0.0);
            if overview {
                bar(x + 16.0, y + 16.0, inner.min(90.0), 16.0);
                bar(x + 16.0, y + 44.0, inner * 0.9, 10.0);
                bar(x + 16.0, y + 66.0, inner * 0.65, 10.0);
            } else {
                bar(x + 16.0, y + 16.0, 24.0, 24.0);
                bar(x + 52.0, y + 22.0, (width - 68.0) * 0.8, 12.0);
                bar(x + 16.0, y + 58.0, inner.min(100.0), 18.0);
                for (line, fraction) in [0.85, 0.6, 0.75, 0.5, 0.65].into_iter().enumerate() {
                    bar(x + 16.0, y + 96.0 + line as f32 * 26.0, inner * fraction, 10.0);
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn overview_visible(output: &egui::FullOutput) -> bool {
        output.shapes.iter().filter(|entry| matches!(&entry.shape,
            egui::Shape::Rect(rect) if rect.rect.height() == 54.0
                && rect.fill == crate::design::FLOW_HEADER_FILL)).count() == 4
            && output.shapes.iter().any(|entry| matches!(&entry.shape,
                egui::Shape::Rect(rect) if rect.rect.height() == 12.0
                    && (43..=53).contains(&rect.fill.r())
                    && rect.fill.g() == rect.fill.r() + 5
                    && rect.fill.b() == rect.fill.r() + 12))
    }

    #[test]
    fn loading_pages_select_their_content_structure() {
        use crate::model::Page;
        for (page, kind) in [
            (Page::Tasks, Kind::Intents), (Page::Sessions, Kind::Chats),
            (Page::Overview, Kind::Overview), (Page::Infrastructure, Kind::Infrastructure),
            (Page::ProjectActivity, Kind::Agents), (Page::Settings, Kind::Form),
            (Page::Synchronization, Kind::Cards), (Page::Releases, Kind::Rows),
            (Page::Merger, Kind::Chats), (Page::Diagnostics, Kind::Rows),
        ] {
            assert_eq!(for_page(page), kind);
        }
    }

    #[test]
    fn history_has_full_width_prompt_tool_and_prose_blocks() {
        for width in [24.0, 96.0, 360.0, 1200.0] {
            let ctx = egui::Context::default();
            let bounds = Rect::from_min_size(egui::pos2(16.0, 20.0), Vec2::new(width, 900.0));
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1400.0, 1000.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| paint(ui, bounds, Kind::History));
            });
            let shapes: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.left() >= bounds.left() => Some(r),
                _ => None,
            }).collect();
            let panels: Vec<_> = shapes.iter().filter(|r| r.fill == Color32::from_rgb(27, 31, 39)).collect();
            assert_eq!(panels.iter().map(|r| r.rect.top()).collect::<Vec<_>>(),
                vec![20.0, 220.0, 508.0, 656.0, 856.0]);
            assert!(panels.iter().all(|r| r.rect.left() == bounds.left() && r.rect.width() == width));
            assert!(shapes.iter().filter(|r| r.rect.height() == 10.0).count() > 20);
            assert!(shapes.iter().any(|r| r.rect.width() == 6.0 && r.rect.height() == 100.0));
            assert!(shapes.iter().all(|r| bounds.contains_rect(r.rect)));
            assert!(!output.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Text(_))));
        }
    }

    #[test]
    fn history_show_uses_available_height_instead_of_four_lines() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(800.0, 600.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let top = ui.cursor().top();
                show(ui, Kind::History);
                assert!(ui.cursor().top() - top > 500.0);
            });
        });
    }

    #[test]
    fn agent_placeholders_follow_the_responsive_card_grid() {
        for (width, columns) in [(300.0, 1), (600.0, 2), (1000.0, 3)] {
            let ctx = egui::Context::default();
            let rect = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 1000.0));
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(rect), ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| paint(ui, rect, Kind::Agents));
            });
            let cards: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.height() == 96.0 => Some(r.rect),
                _ => None,
            }).collect();
            assert_eq!(cards.len(), 8);
            assert_eq!(cards.iter().filter(|r| r.top() == 0.0).count(), columns);
            assert!(cards.iter().all(|r| r.left() >= 0.0 && r.right() <= width + 0.01));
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
                let pills: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.rect.height() == 18.0 => Some(r.rect),
                    _ => None,
                }).collect();
                let circles: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Circle(c) => Some(c),
                    _ => None,
                }).collect();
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
                    paint(ui, Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(1200.0, 500.0)), kind);
                });
            });
            let rectangles: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Rect(rect) => Some(rect.rect),
                _ => None,
            }).collect();
            let cards: Vec<_> = rectangles.iter().filter(|r| r.height() == card_height && r.top() < 100.0).collect();
            let headers: Vec<_> = rectangles.iter().filter(|r| r.height() == header_height && r.top() < 40.0).collect();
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
                    ui.set_clip_rect(Rect::from_min_max(egui::pos2(left, 0.0), egui::pos2(800.0, 500.0)));
                    paint(ui, Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1200.0, 500.0)), Kind::Overview);
                });
            });
            layouts.push(output.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Rect(rect) if rect.rect.height() == 54.0 => Some(rect.rect),
                _ => None,
            }).collect::<Vec<_>>());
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
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO,
                            Vec2::new(319.3, 217.7))),
                        time: Some(frame as f64 * 0.04),
                        ..Default::default()
                    };
                    input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                        .native_pixels_per_point = Some(pixels_per_point);
                    let output = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            let scroll = egui::ScrollArea::both()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    let before = ui.min_rect();
                                    show(ui, kind);
                                    assert_eq!(ui.min_rect(), before,
                                        "{kind:?} must paint without contributing scroll content");
                                });
                            assert_eq!(scroll.content_size, Vec2::ZERO);
                            assert_eq!(scroll.state.offset, Vec2::ZERO);
                        });
                    });
                    let rectangles = output.shapes.iter().filter(|entry|
                        matches!(&entry.shape, egui::Shape::Rect(_))).count();
                    let expected = if matches!(kind, Kind::Overview) { 1 + 4 * 11 } else { 1 + 3 * 10 };
                    assert_eq!(rectangles, expected, "paint placeholders, never scrollbar shapes");
                }
            }
        }
    }

    #[test]
    fn structured_skeletons_never_overflow_or_show_scrollbars_across_frames() {
        for kind in [Kind::Overview, Kind::Infrastructure] {
            let ctx = egui::Context::default();
            let mut previous = None;
            for size in [Vec2::new(240.0, 180.0), Vec2::new(240.0, 180.0),
                Vec2::new(1200.0, 600.0), Vec2::new(1200.0, 600.0),
                Vec2::new(240.0, 180.0), Vec2::new(240.0, 180.0)] {
                let output = ctx.run(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let before = ui.min_rect();
                        show(ui, kind);
                        assert_eq!(ui.min_rect(), before, "{kind:?} must not affect layout");
                    });
                });
                let geometry: Vec<_> = output.shapes.iter().filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) => Some((s.clip_rect, r.rect)),
                    _ => None,
                }).collect();
                // Panel + three placeholders per column, with their text bars.
                let expected = if matches!(kind, Kind::Overview) { 1 + 4 * 11 } else { 1 + 3 * 10 };
                assert_eq!(geometry.len(), expected, "no additional scrollbar shapes");
                if let Some((last_size, last_geometry)) = &previous {
                    if *last_size == size {
                        assert_eq!(&geometry, last_geometry, "repaints must not move placeholders");
                    }
                }
                previous = Some((size, geometry));
            }
        }
    }

    #[test]
    fn skeletons_are_neutral_clipped_and_noninteractive_from_first_frame() {
        for kind in [Kind::Rows, Kind::Cards, Kind::Intents, Kind::Chats, Kind::Overview, Kind::Infrastructure, Kind::Form, Kind::History] {
            for width in [24.0, 240.0, 1200.0] {
                let ctx = egui::Context::default();
                let output = ctx.run(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 400.0))),
                    ..Default::default()
                }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, kind));
                });
                assert!(output.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Rect(_))));
                assert!(!output.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Text(_))),
                    "placeholders must not invent messages or roles");
            }
        }
    }
}
