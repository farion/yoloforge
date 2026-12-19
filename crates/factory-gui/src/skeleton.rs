//! Content placeholders only: never use these for writes or background refreshes.
use egui::{Color32, Rect, Sense, Ui, Vec2};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Rows,
    Cards,
    Overview,
    Form,
    History,
}

pub(crate) fn show(ui: &mut Ui, kind: Kind) {
    let height: f32 = match kind {
        Kind::History => 112.0,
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

pub(crate) fn tail(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::hover());
    paint(ui, rect, Kind::Rows);
}

pub(crate) fn paint(ui: &Ui, rect: Rect, kind: Kind) {
    let rect = rect.intersect(ui.clip_rect());
    if !rect.is_positive() || !rect.is_finite() { return; }
    let motion = ui.style().animation_time > 0.0;
    let pulse = if motion { ui.input(|i| (i.time * std::f64::consts::TAU / 2.4).sin() as f32 * 0.5 + 0.5) } else { 0.5 };
    let tone = (43.0 + pulse * 10.0) as u8;
    let color = Color32::from_rgb(tone, tone + 5, tone + 12);
    let painter = ui.painter().with_clip_rect(rect);
    let columns = if matches!(kind, Kind::Overview) { 3 } else { 1 };
    let gap = 16.0;
    let width = ((rect.width() - gap * (columns - 1) as f32) / columns as f32).max(0.0);
    let step = match kind { Kind::History => 24.0, Kind::Rows => 64.0, Kind::Form => 84.0, _ => 112.0 };
    for column in 0..columns {
        let x = rect.left() + column as f32 * (width + gap);
        for row in 0..4 {
            let y = rect.top() + row as f32 * step;
            if y >= rect.bottom() { break; }
            let line = |x, y, w, h| {
                painter.rect_filled(Rect::from_min_size(egui::pos2(x, y), Vec2::new(w, h)), 4, color);
            };
            if matches!(kind, Kind::Cards | Kind::Overview) {
                painter.rect_filled(Rect::from_min_size(egui::pos2(x, y), Vec2::new(width, 96.0)), 8,
                    Color32::from_rgb(27, 31, 39));
                line(x + 16.0, y + 16.0, (width - 32.0).max(0.0) * 0.7, 12.0);
                line(x + 16.0, y + 38.0, (width - 32.0).max(0.0) * 0.9, 10.0);
                line(x + 16.0, y + 62.0, (width - 32.0).clamp(0.0, 90.0), 16.0);
            } else {
                line(x, y + 4.0, width * if row % 2 == 0 { 0.68 } else { 0.46 }, 10.0);
                if !matches!(kind, Kind::History) {
                    line(x, y + 26.0, width * 0.3, if matches!(kind, Kind::Form) { 32.0 } else { 10.0 });
                }
            }
        }
    }
    if motion { ui.ctx().request_repaint_after(std::time::Duration::from_millis(40)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skeletons_are_neutral_clipped_and_noninteractive_from_first_frame() {
        for kind in [Kind::Rows, Kind::Cards, Kind::Overview, Kind::Form, Kind::History] {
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
