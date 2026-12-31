use super::*;

pub(crate) fn transcript_scroll_area() -> egui::ScrollArea {
    // Keep wrapping to the viewport, but make any remaining overflow reachable.
    // Disabling an axis does not prevent egui from storing an offset on it.
    egui::ScrollArea::both().auto_shrink([false, false])
}

pub(super) fn log_line(ui: &mut egui::Ui, inset: i8, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(inset, 0))
        .show(ui, contents);
}

pub(crate) fn transcript_surface(
    ui: &mut egui::Ui,
    viewport: egui::Rect,
    retained: Option<egui::Rangef>,
    contents: impl FnOnce(&mut egui::Ui),
) {
    // Keep egui's extra scroll clip margin from leaking text into the header.
    ui.shrink_clip_rect(viewport);
    // egui's galley cache rounds wrap widths to whole points, not the finer UI
    // grid. Round down on that same grid before subtracting the integer insets:
    // otherwise wrapped text can grow past a fractional viewport and repeatedly
    // toggle its horizontal scrollbar. Intrinsically wide rows can still grow.
    ui.set_max_width(viewport.width().floor());
    egui::Frame::new()
        .inner_margin(SURFACE_INSET)
        .show(ui, |ui| {
            transcript_style(ui);
            selection_scope(ui, retained, contents);
        });
}

pub(crate) fn settle_transcript_end(
    ctx: &egui::Context,
    scroll: &egui::scroll_area::ScrollAreaOutput<f32>,
    following: bool,
    passive: bool,
) {
    let id = scroll.id.with("transcript-end-correction");
    let offset = scroll.state.offset.y;
    if !following || (offset - scroll.inner).abs() <= 0.5 {
        ctx.data_mut(|d| d.remove::<bool>(id));
        return;
    }
    let end = (scroll.content_size.y - scroll.inner_rect.height()).max(0.0);
    if !passive || ctx.current_pass_index() != 0 || (offset - end).abs() > 0.5 {
        return;
    }
    // egui updates the sticky offset after layout. Try one corrective pass so
    // a growing transcript doesn't briefly clip its tail (e.g. an open question).
    // Virtual rows can change the measured extent at the new offset. Do not retry
    // until the rendered and stored offsets agree, even across subsequent frames.
    let already_attempted =
        ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(id), true));
    if already_attempted {
        return;
    }
    if ctx.options(|o| o.max_passes.get() > 1) {
        ctx.request_discard("keep the OpenCode transcript pinned to the end");
    } else {
        ctx.request_repaint();
    }
}

/// Keep both selection endpoints laid out for egui's multi-label selection,
/// even if the virtual list would normally skip the off-screen endpoint.
/// Only the real viewport is painted.
pub(super) fn selection_scope(
    ui: &mut egui::Ui,
    range: Option<egui::Rangef>,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let Some(range) = range else {
        return contents(ui);
    };
    let clip = ui.clip_rect();
    if clip.top() <= range.min && range.max <= clip.bottom() {
        return contents(ui);
    }
    let layer = ui.layer_id();
    let clip_id = layer.id.with("transcript-selection-clip");
    ui.data_mut(|d| d.insert_temp(clip_id, clip));
    let start = ui.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    ui.set_clip_rect(egui::Rect::from_min_max(
        egui::pos2(clip.left(), clip.top().min(range.min)),
        egui::pos2(clip.right(), clip.bottom().max(range.max)),
    ));
    contents(ui);
    ui.set_clip_rect(clip);
    ui.data_mut(|d| d.remove::<egui::Rect>(clip_id));
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for index in start.0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(index), |shape| {
                shape.clip_rect = shape.clip_rect.intersect(clip);
            });
        }
    });
}

impl TranscriptSelection {
    pub(crate) fn load(ui: &egui::Ui, id: egui::Id) -> Option<Self> {
        if ui.input(|i| i.pointer.any_pressed() || i.key_pressed(egui::Key::Escape)) {
            return None;
        }
        ui.data(|d| d.get_temp::<Option<Self>>(id))
            .flatten()
            .filter(|_| {
                ui.ctx()
                    .plugin::<egui::text_selection::LabelSelectionState>()
                    .lock()
                    .has_selection()
            })
    }

    pub(crate) fn update(
        selection: &mut Option<Self>,
        ui: &egui::Ui,
        viewport: egui::Rect,
        offset: f32,
    ) -> (Option<egui::Rangef>, f32) {
        let Some(selection) = selection else {
            return (None, 0.0);
        };
        let to_content = |y: f32| offset + y - viewport.top();
        let (position, down, released, dt) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.stable_dt,
            )
        });
        let mut delta = 0.0;
        if let Some(pos) = position.filter(|_| down || released) {
            selection.end = to_content(pos.y).max(0.0);
            if down {
                let outside = pos.y - pos.y.clamp(viewport.top(), viewport.bottom());
                if outside != 0.0 {
                    delta =
                        outside.signum() * (80.0 + 8.0 * outside.abs()).min(1000.0) * dt.min(0.05);
                }
            }
        }
        let to_screen = |y: f32| viewport.top() + y - offset;
        // Include the glyph row on either side of the cursor.
        let margin = 2.0 * CLI_FONT_SIZE;
        (
            Some(egui::Rangef::new(
                to_screen(selection.anchor.min(selection.end)) - margin,
                to_screen(selection.anchor.max(selection.end)) + margin,
            )),
            delta,
        )
    }

    pub(crate) fn start(ui: &egui::Ui, viewport: egui::Rect, offset: f32) -> Option<Self> {
        let pos = ui.input(|i| {
            i.pointer
                .interact_pos()
                .filter(|_| i.pointer.primary_pressed())
        })?;
        if !viewport.contains(pos)
            || ui.ctx().output(|o| o.cursor_icon) != egui::CursorIcon::Text
            || !ui
                .ctx()
                .plugin::<egui::text_selection::LabelSelectionState>()
                .lock()
                .has_selection()
        {
            return None;
        }
        let anchor = offset + pos.y - viewport.top();
        Some(Self {
            anchor,
            end: anchor,
        })
    }
}

pub(super) fn copy_block(ui: &mut egui::Ui, block: &egui::Response, text: impl FnOnce() -> String) {
    let label = crate::tr!("Block kopieren");
    let size = egui::vec2(24.0, 20.0);
    let id = block.id.with("copy-block");
    let clip = ui
        .data(|d| d.get_temp::<egui::Rect>(ui.layer_id().id.with("transcript-selection-clip")))
        .map_or_else(|| ui.clip_rect(), |clip| clip.intersect(ui.clip_rect()));
    let visible = block.rect.intersect(clip);
    if !visible.is_positive()
        || (!ui.rect_contains_pointer(visible) && !ui.ctx().memory(|m| m.has_focus(id)))
    {
        return;
    }
    let rect =
        egui::Rect::from_min_size(visible.right_top() + egui::vec2(-size.x - 3.0, 2.0), size);
    let response = ui.interact(rect.intersect(clip), id, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let fill = if response.hovered() || response.has_focus() {
        design::HOVER_FILL
    } else {
        TOOL_BACKGROUND
    };
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_filled(rect, 3.0, fill);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        egui_phosphor::regular::COPY_SIMPLE,
        FontId::proportional(15.0),
        TOOL_CALL,
    );
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
        .clicked()
    {
        let text = text();
        if !text.is_empty() {
            ui.ctx().copy_text(text);
        }
    }
}

pub fn transcript_style(ui: &mut egui::Ui) {
    let height = line_height(ui);
    let style = ui.style_mut();
    style.wrap_mode = Some(egui::TextWrapMode::Wrap);
    style.override_font_id = Some(FontId::monospace(CLI_FONT_SIZE));
    for (key, size) in [
        (egui::TextStyle::Body, CLI_FONT_SIZE),
        (egui::TextStyle::Button, CLI_FONT_SIZE),
        (egui::TextStyle::Small, 12.0),
        (egui::TextStyle::Heading, 16.0),
        (egui::TextStyle::Monospace, CLI_FONT_SIZE),
    ] {
        style
            .text_styles
            .insert(key, FontId::new(size, FontFamily::Monospace));
    }
    // CommonMark wraps inline widgets into rows. Vertical item spacing is added
    // between every such row, not just between paragraphs: CLI rows need none.
    style.spacing.item_spacing = egui::vec2(8.0, 0.0);
    style.spacing.interact_size.y = height;
    style.spacing.button_padding.y = 0.0;
    style.visuals.override_text_color = None;
    style.visuals.widgets.noninteractive.fg_stroke.color = TEXT;
    style.visuals.widgets.active.fg_stroke.color = EMPHASIS;
    style.visuals.hyperlink_color = BLUE;
    style.visuals.code_bg_color = Color32::from_rgb(22, 25, 31);
    style.url_in_tooltip = true;
}
