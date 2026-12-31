use super::*;

/// Paint on the dialog's layer without affecting its size or position.

pub fn dialog_loading_overlay(dialog: &egui::Response, corner_radius: egui::CornerRadius) {
    #[cfg(test)]
    dialog.ctx.data_mut(|data| {
        data.insert_temp(egui::Id::new("test-dialog-loading-overlay"), dialog.rect)
    });
    paint_loading_overlay(
        &dialog.ctx,
        dialog.id,
        dialog.layer_id,
        dialog.rect,
        corner_radius,
    );
}

/// Block the window without opening a visible intermediate dialog.

pub(crate) fn window_loading_overlay(ctx: &egui::Context, id: egui::Id, reason: &str) {
    let response = egui::Modal::new(id)
        .frame(egui::Frame::NONE)
        .backdrop_color(Color32::TRANSPARENT)
        .show(ctx, |_| ());
    // Paint independently of Area's initial invisible sizing pass.
    paint_loading_overlay(
        ctx,
        id,
        response.response.layer_id,
        ctx.content_rect(),
        egui::CornerRadius::ZERO,
    );
    response.backdrop_response.on_hover_text(reason);
}

pub(super) fn paint_loading_overlay(
    ctx: &egui::Context,
    id: egui::Id,
    layer_id: egui::LayerId,
    rect: egui::Rect,
    corner_radius: egui::CornerRadius,
) {
    const SPINNER_SIZE: f32 = 32.0;
    let mut ui = egui::Ui::new(
        ctx.clone(),
        id.with("loading-overlay"),
        egui::UiBuilder::new().layer_id(layer_id).max_rect(rect),
    );
    ui.painter()
        .rect_filled(rect, corner_radius, DIALOG_LOADING_SCRIM);
    let spinner = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(SPINNER_SIZE));
    ui.put(spinner, egui::Spinner::new().size(SPINNER_SIZE));
}

pub fn dialog_content_size(viewport: egui::Vec2) -> egui::Vec2 {
    wide_dialog_content_size(viewport).min(egui::vec2(780.0, f32::INFINITY))
}

pub fn wide_dialog_content_size(viewport: egui::Vec2) -> egui::Vec2 {
    (viewport - egui::Vec2::splat(2.0 * (DIALOG_OUTER_GAP + DIALOG_PADDING as f32)))
        .max(egui::vec2(80.0, 80.0))
}

pub fn section_heading(ui: &mut egui::Ui, title: &str) -> egui::Response {
    ui.label(RichText::new(title).size(20.0).strong())
}

/// Center a single empty-list message in the content area below the toolbar.

pub fn list_empty_state(ui: &mut egui::Ui, icon: &str, message: &str) {
    list_empty_state_with_hint(ui, icon, message, None);
}

pub fn list_empty_state_with_hint(
    ui: &mut egui::Ui,
    icon: &str,
    message: &str,
    hint: Option<&str>,
) {
    let bounds = ui.available_rect_before_wrap();
    if !bounds.is_positive() || !bounds.is_finite() {
        return;
    }
    ui.allocate_rect(bounds, egui::Sense::hover());
    let color = crate::app::MUTED;
    let glyph =
        ui.painter()
            .layout_no_wrap(icon.to_owned(), egui::FontId::proportional(32.0), color);
    let text = ui.painter().layout(
        message.to_owned(),
        egui::TextStyle::Body.resolve(ui.style()),
        color,
        bounds.width(),
    );
    let gap = 8.0;
    let hint = hint.map(|hint| {
        egui::WidgetText::from(RichText::new(hint).strong()).into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            bounds.width(),
            egui::TextStyle::Body,
        )
    });
    let hint_height = hint.as_ref().map_or(0.0, |hint| gap + hint.size().y);
    let top = bounds.center().y - (glyph.size().y + gap + text.size().y + hint_height) / 2.0;
    let icon_pos = egui::pos2(bounds.center().x - glyph.size().x / 2.0, top);
    let label_rect = egui::Rect::from_min_size(
        egui::pos2(
            bounds.center().x - text.size().x / 2.0,
            top + glyph.size().y + gap,
        ),
        text.size(),
    );
    ui.painter()
        .with_clip_rect(bounds)
        .galley(icon_pos, glyph, color);
    let _label = ui.put(label_rect, egui::Label::new(text).selectable(false));
    if let Some(hint) = hint {
        let rect = egui::Rect::from_min_size(
            egui::pos2(
                bounds.center().x - hint.size().x / 2.0,
                label_rect.bottom() + gap,
            ),
            hint.size(),
        );
        ui.put(rect, egui::Label::new(hint).selectable(false));
    }
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new("test-list-empty-state"),
            (
                bounds,
                egui::Rect::from_min_max(
                    egui::pos2(_label.rect.left(), top),
                    _label.rect.right_bottom(),
                ),
            ),
        )
    });
}

/// Keep the label and its input together; separate this field from the next one.

pub fn settings_field<R>(
    ui: &mut egui::Ui,
    label: &str,
    input: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.label(label);
    let result = input(ui);
    ui.add_space(SETTINGS_FIELD_GAP);
    result
}

pub fn settings_body_height(ui: &egui::Ui, bottom: f32) -> f32 {
    (bottom - ui.cursor().top() - SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0)
}

pub fn settings_footer<R>(
    ui: &mut egui::Ui,
    bottom: f32,
    draw: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let gap = bottom - ui.cursor().top() - SETTINGS_FOOTER_HEIGHT - ui.spacing().item_spacing.y;
    if gap > 0.0 {
        ui.add_space(gap);
    }
    dialog_footer(ui, draw)
}

/// Draw a right-aligned action row without filling unused vertical space.

pub fn dialog_footer<R>(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(SETTINGS_FOOTER_TOP_GAP);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), SETTINGS_FOOTER_ACTION_HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center),
        draw,
    )
    .inner
}

pub fn settings_save_button(ui: &mut egui::Ui, blocked: Option<&str>) -> egui::Response {
    let response = accent_button(
        ui,
        egui::Button::new(crate::tr!("Speichern")),
        blocked,
        crate::app::BLUE.gamma_multiply(0.7),
    );
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new("test-settings-save"), response.rect);
        data.insert_temp(
            egui::Id::new("test-settings-save-enabled"),
            response.enabled(),
        );
    });
    response
}

pub fn dialog_header(ui: &mut egui::Ui, title: &str) -> egui::Response {
    dialog_header_with_logo(ui, title, None)
}

pub fn dialog_header_with_logo(
    ui: &mut egui::Ui,
    title: &str,
    project: Option<&factory_core::Project>,
) -> egui::Response {
    content_header_impl(
        ui,
        title,
        [],
        None,
        None,
        false,
        true,
        project,
        0,
        Default::default(),
    )
    .0
    .expect("dialog close button")
}

pub(crate) fn single_line_title(title: &str) -> String {
    if title.contains(['\n', '\r']) {
        title.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        title.to_owned()
    }
}

/// Header actions are ordered from the right edge (or close button) toward the title.
/// A status pill and its optional compact action sit to the left of those actions.
pub fn content_header<const N: usize>(
    ui: &mut egui::Ui,
    title: &str,
    actions: [(&str, &str); N],
    status: Option<(&str, Color32)>,
    pill_action: Option<(&str, &str, Option<&str>)>,
    single_line: bool,
    with_close: bool,
) -> (
    Option<egui::Response>,
    [egui::Response; N],
    Option<egui::Response>,
) {
    content_header_impl(
        ui,
        title,
        actions.map(|(glyph, label)| (glyph, label, None)),
        status,
        pill_action,
        single_line,
        with_close,
        None,
        0,
        Default::default(),
    )
}

pub fn intent_content_header<const N: usize>(
    ui: &mut egui::Ui,
    title: &str,
    actions: [(&str, &str, Option<&str>); N],
    status: Option<(&str, Color32)>,
    pill_action: Option<(&str, &str, Option<&str>)>,
    offline: crate::runner_status::Offline,
) -> ([egui::Response; N], Option<egui::Response>) {
    let (_, actions, accept) = content_header_impl(
        ui,
        title,
        actions,
        status,
        pill_action,
        true,
        false,
        None,
        0,
        offline,
    );
    (actions, accept)
}

/// Keep navigation immediately after the status, ahead of the optional
/// acceptance action, while sharing title elision and compact header geometry.
pub fn intent_history_content_header<const N: usize>(
    ui: &mut egui::Ui,
    title: &str,
    actions: [(&str, &str, Option<&str>); N],
    status: Option<(&str, Color32)>,
    pill_action: Option<(&str, &str, Option<&str>)>,
    offline: crate::runner_status::Offline,
) -> ([egui::Response; N], Option<egui::Response>) {
    let (_, actions, accept) = content_header_impl(
        ui,
        title,
        actions,
        status,
        pill_action,
        true,
        false,
        None,
        1.min(N),
        offline,
    );
    (actions, accept)
}

pub fn session_content_header<const N: usize>(
    ui: &mut egui::Ui,
    title: &str,
    actions: [(&str, &str, Option<&str>); N],
    status: Option<(&str, Color32)>,
    offline: crate::runner_status::Offline,
) -> [egui::Response; N] {
    content_header_impl(
        ui, title, actions, status, None, true, false, None, 0, offline,
    )
    .1
}

pub(super) fn content_header_impl<const N: usize>(
    ui: &mut egui::Ui,
    title: &str,
    actions: [(&str, &str, Option<&str>); N],
    status: Option<(&str, Color32)>,
    pill_action: Option<(&str, &str, Option<&str>)>,
    single_line: bool,
    with_close: bool,
    logo: Option<&factory_core::Project>,
    adjacent_actions: usize,
    offline: crate::runner_status::Offline,
) -> (
    Option<egui::Response>,
    [egui::Response; N],
    Option<egui::Response>,
) {
    let width = ui.available_width();
    let logo_width = logo.as_ref().map_or(0.0, |_| HEADER_LOGO_SIZE + 8.0);
    let control_step = ICON_BUTTON_SIZE + ui.spacing().item_spacing.x;
    let close_slot = usize::from(with_close);
    let controls_width = (N + close_slot) as f32 * control_step;
    let pill_action_width =
        pill_action.map_or(0.0, |_| ICON_BUTTON_SIZE + ui.spacing().item_spacing.x);
    let available = (width - logo_width - controls_width - pill_action_width).max(1.0);
    let status = status.map(|(text, color)| {
        (
            text,
            color,
            compact_status_galley(ui, text, available * 0.45),
        )
    });
    let status_width = status
        .as_ref()
        .map_or(0.0, |(_, _, galley)| compact_status_size(galley).x + 10.0);
    let title_width = (available - status_width).max(1.0);
    let galley = if single_line {
        ui.painter().layout_job(elided_text_job(
            single_line_title(title),
            egui::FontId::proportional(PAGE_TITLE_FONT_SIZE),
            ui.visuals().text_color(),
            title_width,
            1,
        ))
    } else {
        egui::WidgetText::from(RichText::new(title).heading().strong()).into_galley(
            ui,
            Some(egui::TextWrapMode::Wrap),
            title_width,
            egui::TextStyle::Heading,
        )
    };
    // The visible X ends at the content edge, not at the center of an
    // inset button. Keep the larger click target independently of the glyph.
    let icon = ui.painter().layout_no_wrap(
        egui_phosphor::regular::X.into(),
        egui::FontId::proportional(20.0),
        Color32::PLACEHOLDER,
    );
    let icon_half = icon.mesh_bounds.size() / 2.0;
    // Align to the body of the first title line. Descenders (g, j, …)
    // shouldn't pull the X down.
    let line_center = galley.rows.first().map_or(0.0, |line| {
        let ink = line.visuals.mesh_bounds;
        if !ink.is_positive() {
            return line.rect().center().y;
        }
        let baseline = line
            .glyphs
            .iter()
            .find(|glyph| !glyph.chr.is_whitespace())
            .map_or(ink.bottom(), |glyph| {
                glyph.pos.y.clamp(ink.top(), ink.bottom())
            });
        line.pos.y + (ink.top() + baseline) / 2.0
    });
    let title_y = if with_close {
        icon_half.y - line_center
    } else {
        (30.0 - galley.size().y).max(0.0) / 2.0
    };
    let min_height = if with_close { 30.0 } else { ICON_BUTTON_SIZE };
    let height = min_height.max(title_y + galley.size().y);
    let (id, row) = ui.allocate_space(egui::vec2(width, height));
    let icon_center = row.right_top() + egui::vec2(-icon_half.x, icon_half.y);
    let close_rect = egui::Rect::from_center_size(icon_center, egui::Vec2::splat(ICON_BUTTON_SIZE));
    let title_pos = row.left_top()
        + egui::vec2(
            logo_width,
            if with_close {
                title_y
            } else {
                (height - galley.size().y) / 2.0
            },
        );
    if let Some(logo) = logo {
        // Center the logo on the title's visual axis without reserving vertical
        // space in the row; the top of the image can use the dialog padding.
        let top = title_pos.y + line_center - HEADER_LOGO_SIZE / 2.0;
        crate::project_logo::paint_tile(
            ui,
            egui::Rect::from_min_size(
                egui::pos2(row.left(), top),
                egui::Vec2::splat(HEADER_LOGO_SIZE),
            ),
            Some(logo),
        );
    }
    let title_rect = egui::Rect::from_min_size(title_pos, galley.size());
    ui.interact(title_rect, id.with("title"), egui::Sense::hover())
        .on_hover_text(title)
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), title));
    if let Some((text, color, galley)) = status {
        let pill_size = compact_status_size(&galley);
        let origin = egui::pos2(
            row.right() - controls_width - pill_action_width - pill_size.x,
            title_rect.center().y - pill_size.y / 2.0,
        );
        // The tab header is a horizontal control row. Don't inherit its height for the pill.
        let mut pill = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("title-status")
                .layout(egui::Layout::top_down(egui::Align::LEFT))
                .max_rect(egui::Rect::from_min_size(origin, pill_size)),
        );
        let _response = show_compact_status_pill(&mut pill, text, color, galley, offline);
        #[cfg(test)]
        ui.data_mut(|data| {
            data.insert_temp(egui::Id::new("test-intent-title-pill"), _response.rect)
        });
    }
    #[cfg(test)]
    if single_line {
        ui.data_mut(|data| data.insert_temp(egui::Id::new("test-intent-title"), title_rect));
    }

    ui.painter()
        .galley(title_pos, galley, ui.visuals().text_color());
    let close = with_close.then(|| {
        let response = ui.interact(close_rect, id.with("close"), egui::Sense::click());
        let label = crate::tr!("Dialog schließen · Entwürfe behalten");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(close_rect, 4, HOVER_FILL);
        }
        let color = ui.style().interact(&response).text_color();
        let icon_pos = icon_center - icon.mesh_bounds.center().to_vec2();
        ui.painter().galley(icon_pos, icon, color);
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-dialog-close-rect"), response.rect));
        action_tooltip(ui, response, None)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
    });
    let extra = std::array::from_fn(|index| {
        let (glyph, label, blocked) = actions[index];
        let rect = if with_close {
            close_rect.translate(egui::vec2(-((index + 1) as f32) * control_step, 0.0))
        } else {
            let shift = if index >= N - adjacent_actions {
                pill_action_width
            } else {
                0.0
            };
            let center = egui::pos2(
                row.right() - ICON_BUTTON_SIZE / 2.0 - index as f32 * control_step - shift,
                row.center().y,
            );
            egui::Rect::from_center_size(center, egui::Vec2::splat(ICON_BUTTON_SIZE))
        };
        let response = if blocked.is_none() {
            ui.interact(
                rect,
                id.with(("header-action", index)),
                egui::Sense::click(),
            )
        } else {
            let action_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).disabled());
            action_ui.interact(
                rect,
                id.with(("header-action", index)),
                egui::Sense::click(),
            )
        };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
        });
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 4, HOVER_FILL);
        }
        let icon = ui.painter().layout_no_wrap(
            glyph.into(),
            egui::FontId::proportional(20.0),
            Color32::PLACEHOLDER,
        );
        ui.painter().galley(
            rect.center() - icon.mesh_bounds.center().to_vec2(),
            icon,
            ui.style().interact(&response).text_color(),
        );
        if response.enabled() {
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(label)
        } else {
            action_tooltip(ui, response, blocked)
        }
    });
    let pill_action = pill_action.map(|(glyph, label, blocked)| {
        let origin = egui::pos2(
            row.right() - controls_width + adjacent_actions as f32 * control_step
                - ICON_BUTTON_SIZE,
            row.center().y - ICON_BUTTON_SIZE / 2.0,
        );
        let mut action_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("title-pill-action")
                .layout(egui::Layout::top_down(egui::Align::LEFT))
                .max_rect(egui::Rect::from_min_size(
                    origin,
                    egui::Vec2::splat(ICON_BUTTON_SIZE),
                )),
        );
        flat_icon_button(&mut action_ui, glyph, label, blocked)
    });
    (close, extra, pill_action)
}

pub(crate) fn sync_status_tile(
    ui: &mut egui::Ui,
    tile: SyncTile<'_>,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    #[cfg(test)]
    let width = ui.available_width();
    let response = list_card(ui, tile.color, tile.clickable, tile.working, |ui| {
        ui.columns(2, |cols| {
            let left = &mut cols[0];
            left.horizontal_top(|ui| {
                let (rect, icon) =
                    ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                if tile.working {
                    paint_gear(
                        ui,
                        rect.center(),
                        18.0,
                        tile.color,
                        gear_angle(ui, ui.is_rect_visible(rect)),
                    );
                } else {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        tile.icon,
                        egui::FontId::proportional(18.0),
                        tile.color,
                    );
                }
                icon.on_hover_text(tile.status);
                ui.vertical(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(tile.title)
                                .size(LIST_CARD_TITLE_SIZE)
                                .strong(),
                        )
                        .truncate()
                        .selectable(false)
                        .show_tooltip_when_elided(false),
                    )
                    .on_hover_text(tile.title);
                    if let Some(subtitle) = tile.subtitle {
                        ui.add(
                            egui::Label::new(
                                RichText::new(subtitle)
                                    .size(LIST_CARD_DETAIL_SIZE)
                                    .color(crate::app::MUTED),
                            )
                            .truncate()
                            .selectable(false)
                            .show_tooltip_when_elided(false),
                        )
                        .on_hover_text(subtitle);
                    }
                });
            });
            cols[1].with_layout(egui::Layout::top_down(egui::Align::Max), |right| {
                if let Some(commit) = tile.commit {
                    let short: String = commit.chars().take(8).collect();
                    let short = if short.len() < commit.len() {
                        format!("{short}…")
                    } else {
                        short
                    };
                    right
                        .add(
                            egui::Label::new(
                                RichText::new(short).size(LIST_CARD_DETAIL_SIZE).monospace(),
                            )
                            .truncate()
                            .selectable(false)
                            .show_tooltip_when_elided(false),
                        )
                        .on_hover_text(commit);
                } else {
                    right.add(
                        egui::Label::new(
                            RichText::new(crate::tr!("Kein Commit gemeldet"))
                                .size(LIST_CARD_DETAIL_SIZE),
                        )
                        .truncate()
                        .selectable(false),
                    );
                }
                if let Some(distance) = tile.distance {
                    right.add(
                        egui::Label::new(
                            RichText::new(distance)
                                .size(LIST_CARD_DETAIL_SIZE)
                                .color(crate::app::MUTED),
                        )
                        .wrap()
                        .selectable(false),
                    );
                }
            });
        });
        body(ui);
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new(("test-sync-tile", tile.title)),
            (response.rect, tile.color),
        );
        data.insert_temp(egui::Id::new(("test-sync-tile-width", tile.title)), width);
    });
    response
}
