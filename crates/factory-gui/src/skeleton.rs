//! Content placeholders only: never use these for writes or background refreshes.
use egui::{Color32, Rect, Sense, Ui, Vec2};
mod conversation;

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
    Conversation,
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
        Page::Orchestrator | Page::Reviewer | Page::Supervisor | Page::Memorizer | Page::Merger => {
            Kind::Chats
        }
        _ => Kind::Rows,
    }
}

pub(crate) fn show(ui: &mut Ui, kind: Kind) {
    if matches!(kind, Kind::Overview | Kind::Infrastructure) {
        // Paint only: allocating even the available size feeds the parent scroll
        // layout (and may be unbounded inside a ScrollArea). A loading canvas
        // must never contribute content size, including at fractional UI scales.
        let viewport = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        if !viewport.is_positive() || !viewport.is_finite() {
            return;
        }
        let response = ui.interact(
            viewport,
            ui.id().with("structured-skeleton"),
            Sense::hover(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::ProgressIndicator,
                false,
                crate::tr!("Wird geladen …"),
            )
        });
        let min_width = if matches!(kind, Kind::Overview) {
            4.0 * crate::design::FLOW_MIN_CARD_WIDTH + 64.0 + 3.0 * crate::design::FLOW_COLUMN_GAP
        } else {
            780.0
        };
        let rect = Rect::from_min_size(
            viewport.min,
            viewport.size().max(Vec2::new(min_width, 330.0)),
        );
        let mut clipped = ui.new_child(egui::UiBuilder::new().max_rect(viewport));
        clipped.set_clip_rect(viewport.intersect(ui.clip_rect()));
        paint(&clipped, rect, kind);
        return;
    }
    let height: f32 = match kind {
        Kind::Agents | Kind::Conversation => ui.available_height().max(0.0),
        Kind::History => ui.available_height().clamp(0.0, 720.0),
        Kind::Rows => 240.0,
        Kind::Form => 288.0,
        _ => 330.0,
    };
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(
            ui.available_width(),
            height.min(ui.available_height().max(0.0)),
        ),
        Sense::hover(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::ProgressIndicator,
            false,
            crate::tr!("Wird geladen …"),
        )
    });
    paint(ui, rect, kind);
}

pub(crate) fn tail(ui: &mut Ui, kind: Kind) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 112.0), Sense::hover());
    paint(ui, rect, kind);
}

pub(crate) fn paint(ui: &Ui, rect: Rect, kind: Kind) {
    // Clip the paint, not the layout: scrolling must not reshape placeholders.
    let clip = rect.intersect(ui.clip_rect());
    if !clip.is_positive() || !rect.is_finite() {
        return;
    }
    #[cfg(test)]
    if kind == Kind::History {
        ui.ctx()
            .data_mut(|data| data.insert_temp(egui::Id::new("test-history-skeleton"), clip));
    }
    let motion = crate::design::animations_enabled(ui.ctx());
    let pulse = if motion {
        ui.input(|i| (i.time * std::f64::consts::TAU / 2.4).sin() as f32 * 0.5 + 0.5)
    } else {
        0.5
    };
    let tone = (43.0 + pulse * 10.0) as u8;
    let color = Color32::from_rgb(tone, tone + 5, tone + 12);
    let painter = ui.painter().with_clip_rect(clip);
    if motion {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(40));
    }
    if kind == Kind::Conversation {
        conversation::paint(ui, rect, color);
        return;
    }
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
            if y >= rect.bottom() {
                break;
            }
            painter.rect_filled(
                Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 96.0)),
                8,
                Color32::from_rgb(27, 31, 39),
            );
            let inner = (width - 32.0).max(0.0);
            for (left, top, w, h) in [
                (16.0, 14.0, inner.min(18.0), 18.0),
                (46.0, 18.0, (inner - 30.0).max(0.0) * 0.7, 12.0),
                (16.0, 42.0, inner.min(90.0), 18.0),
                (16.0, 72.0, inner * 0.9, 10.0),
            ] {
                painter.rect_filled(
                    Rect::from_min_size(egui::pos2(x + left, y + top), Vec2::new(w, h)),
                    4,
                    color,
                );
            }
        }
        return;
    }
    let columns = 1;
    let gap = 16.0;
    let width = ((rect.width() - gap * (columns - 1) as f32) / columns as f32).max(0.0);
    let step = match kind {
        Kind::Rows => 64.0,
        Kind::Form => 84.0,
        _ => 112.0,
    };
    for column in 0..columns {
        let x = rect.left() + column as f32 * (width + gap);
        for row in 0..4 {
            let y = rect.top() + row as f32 * step;
            if y >= rect.bottom() {
                break;
            }
            let line = |x, y, w, h| {
                painter.rect_filled(
                    Rect::from_min_size(egui::pos2(x, y), Vec2::new(w, h)),
                    4,
                    color,
                );
            };
            if matches!(kind, Kind::Intents | Kind::Chats) {
                paint_list_card(
                    &painter,
                    Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 96.0)),
                    kind,
                    color,
                );
            } else if matches!(kind, Kind::Cards) {
                painter.rect_filled(
                    Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 96.0)),
                    8,
                    Color32::from_rgb(27, 31, 39),
                );
                line(x + 16.0, y + 16.0, (width - 32.0).max(0.0) * 0.7, 12.0);
                line(x + 16.0, y + 38.0, (width - 32.0).max(0.0) * 0.9, 10.0);
                line(x + 16.0, y + 62.0, (width - 32.0).clamp(0.0, 90.0), 16.0);
            } else {
                line(
                    x,
                    y + 4.0,
                    width * if row % 2 == 0 { 0.68 } else { 0.46 },
                    10.0,
                );
                line(
                    x,
                    y + 26.0,
                    width * 0.3,
                    if matches!(kind, Kind::Form) {
                        32.0
                    } else {
                        10.0
                    },
                );
            }
        }
    }
}

fn paint_history(painter: &egui::Painter, rect: Rect, color: Color32) {
    let inset = 22.0_f32.min(rect.width() * 0.25);
    let inner = (rect.width() - 2.0 * inset).max(0.0);
    let bar = |x, y, width, height: f32, fill| {
        if y < rect.height() && width > 0.0 {
            painter.rect_filled(
                Rect::from_min_size(
                    rect.min + egui::vec2(x, y),
                    Vec2::new(width, height.min(rect.height() - y)),
                ),
                3,
                fill,
            );
        }
    };
    // Prompt, prose, tool output, prose and a compact tool group. Only neutral
    // geometry: never imply a real message, action, role or execution status.
    let mut top = 0.0;
    while top < rect.height() {
        for (offset, height) in [(0.0, 100.0), (200.0, 132.0), (488.0, 56.0)] {
            bar(
                0.0,
                top + offset,
                rect.width(),
                height,
                Color32::from_rgb(27, 31, 39),
            );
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
                bar(
                    inset,
                    top + offset + line as f32 * 20.0,
                    inner * fraction,
                    10.0,
                    color,
                );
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
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(x, rect.top() + 14.0),
                Vec2::new(pill_width, 18.0),
            ),
            9,
            color,
        );
    };
    pill(rect.left() + inset);
    if matches!(kind, Kind::Chats) {
        pill(rect.right() - inset - pill_width);
    }
    for (top, width, height) in [(44.0, inner * 0.9, 10.0), (64.0, inner * 0.6, 8.0)] {
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(rect.left() + inset, rect.top() + top),
                Vec2::new(width, height),
            ),
            4,
            color,
        );
    }
    if matches!(kind, Kind::Intents) {
        let radius = (inner / 14.0).min(8.0);
        for index in 0..5 {
            painter.circle_filled(
                egui::pos2(
                    rect.right() - inset - radius - index as f32 * radius * 3.0,
                    rect.top() + 80.0,
                ),
                radius,
                color,
            );
        }
    }
}

fn paint_structure(painter: &egui::Painter, rect: Rect, kind: Kind, color: Color32) {
    let overview = matches!(kind, Kind::Overview);
    let columns = if overview { 4 } else { 3 };
    let inset = if overview { 32.0 } else { 24.0 };
    let gap = if overview {
        crate::design::FLOW_COLUMN_GAP
    } else {
        48.0
    };
    let width =
        ((rect.width() - 2.0 * inset - gap * (columns - 1) as f32) / columns as f32).max(0.0);
    let bar = |x, y, w: f32, h| {
        painter.rect_filled(
            Rect::from_min_size(egui::pos2(x, y), Vec2::new(w.max(0.0), h)),
            4,
            color,
        );
    };
    for column in 0..columns {
        let x = rect.left() + inset + column as f32 * (width + gap);
        let y = rect.top() + 12.0;
        if overview {
            painter.rect_filled(
                Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 54.0)),
                8,
                crate::design::FLOW_HEADER_FILL,
            );
            bar(x + 12.0, y + 17.0, 20.0, 20.0);
            bar(x + 42.0, y + 21.0, (width - 58.0) * 0.7, 12.0);
        } else {
            bar(x + width * 0.3, y + 4.0, width * 0.4, 12.0);
        }
        let top = y + if overview { 68.0 } else { 42.0 };
        let height = if overview { 96.0 } else { 244.0 };
        for row in 0..if overview { 2 } else { 1 } {
            let y = top + row as f32 * (height + crate::design::FLOW_CARD_GAP);
            painter.rect_filled(
                Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, height)),
                8,
                Color32::from_rgb(27, 31, 39),
            );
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
                    bar(
                        x + 16.0,
                        y + 96.0 + line as f32 * 26.0,
                        inner * fraction,
                        10.0,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/skeleton/tests.rs"]
pub(crate) mod tests;
