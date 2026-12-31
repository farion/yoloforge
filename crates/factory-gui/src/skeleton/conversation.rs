use super::*;

/// The outer loading view includes the composer; History is only the transcript.
/// Reuse the transcript/input/footer metrics instead of painting edge-to-edge.
pub(super) fn paint(ui: &Ui, rect: Rect, color: Color32) {
    let margin = crate::conversation::SURFACE_INSET;
    let inner = rect.shrink2(egui::vec2(margin.left as f32, margin.top as f32));
    if !inner.is_positive() {
        return;
    }
    let row = crate::conversation::line_height(ui);
    let footer = crate::dialogs::SessionPromptFooter::ROW_HEIGHT;
    let gap = ui.spacing().item_spacing.y;
    let prompt_height =
        (3.0 * row + crate::design::INPUT_MARGIN.sum().y).min(inner.height() * 0.35);
    let bottom = inner.bottom() - 8.0;
    let prompt = Rect::from_min_max(
        egui::pos2(
            inner.left(),
            (bottom - footer - gap - prompt_height).max(inner.top()),
        ),
        egui::pos2(inner.right(), (bottom - footer - gap).max(inner.top())),
    );
    let history = Rect::from_min_max(
        inner.min,
        egui::pos2(
            inner.right(),
            (prompt.top() - margin.sum().y).max(inner.top()),
        ),
    );
    super::paint(ui, history, Kind::History);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if prompt.is_positive() {
        painter.rect_filled(prompt, 4, ui.visuals().extreme_bg_color);
        let text = prompt.shrink2(egui::vec2(
            crate::design::INPUT_MARGIN.left as f32,
            crate::design::INPUT_MARGIN.top as f32,
        ));
        if text.is_positive() {
            painter.rect_filled(
                Rect::from_min_size(
                    text.min,
                    egui::vec2(text.width() * 0.42, 10.0_f32.min(text.height())),
                ),
                3,
                color,
            );
        }
    }
    let footer_top = bottom - footer;
    if footer_top >= inner.top() {
        let width = (inner.width() * 0.18).min(96.0);
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(inner.left(), footer_top + 12.0),
                egui::vec2(inner.width() * 0.4, 10.0),
            ),
            3,
            color,
        );
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(inner.right() - width, footer_top),
                egui::vec2(width, footer),
            ),
            4,
            color,
        );
    }
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new("test-conversation-skeleton"),
            (rect, history, prompt),
        )
    });
}
