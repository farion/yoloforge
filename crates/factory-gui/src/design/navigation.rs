use super::*;

/// A row picker uses the content height, not a ScrollArea's cached popup size.
/// Only lists that exceed the space above/below the control need scrolling.
pub(crate) fn row_dropdown(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    selected: &str,
    width: f32,
    rows: usize,
    contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    row_dropdown_with_popup_width(ui, id, selected, width, width, rows, contents)
}

/// Keep the control compact while allowing its options to use more space.
pub(crate) fn row_dropdown_with_popup_width(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    selected: &str,
    width: f32,
    popup_width: f32,
    rows: usize,
    contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let response = ui
        .push_id(id, |ui| {
            ui.add_sized(
                egui::vec2(width, ui.spacing().interact_size.y),
                egui::Button::new(selected)
                    .right_text(egui_phosphor::regular::CARET_DOWN)
                    .truncate(),
            )
        })
        .inner
        .on_hover_text(selected)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::new(egui::WidgetType::ComboBox);
        info.enabled = ui.is_enabled();
        info.current_text_value = Some(selected.to_owned());
        info
    });
    let height =
        rows as f32 * LIST_ROW_HEIGHT + rows.saturating_sub(1) as f32 * ui.spacing().item_spacing.y;
    row_popup(ui, &response, popup_width, height, contents);
    response
}

/// Content-sized menus share the same viewport budget as row dropdowns.
pub(crate) fn row_popup(
    ui: &mut egui::Ui,
    response: &egui::Response,
    width: f32,
    height: f32,
    contents: impl FnOnce(&mut egui::Ui),
) {
    let frame = egui::Frame::popup(ui.style());
    let margins = frame.total_margin().sum();
    let screen = ui.ctx().content_rect();
    let width = width.min(screen.width());
    let below = (screen.bottom() - response.rect.bottom() - margins.y).max(0.0);
    let above = (response.rect.top() - screen.top() - margins.y).max(0.0);
    let down = height <= below || below >= above;
    let available = if down { below } else { above };
    egui::Popup::menu(response)
        .frame(frame)
        .gap(0.0)
        .width(width)
        .align(if down {
            egui::RectAlign::BOTTOM_START
        } else {
            egui::RectAlign::TOP_START
        })
        .align_alternatives(&[])
        .show(|ui| {
            ui.set_width((width - margins.x).max(0.0));
            // An Area remembers its last size. Recalculate the viewport on every
            // frame so expanding the window or changing the options can grow it.
            ui.set_max_height(available);
            if height > available {
                egui::ScrollArea::vertical()
                    .max_height(available)
                    .min_scrolled_height(0.0)
                    .show(ui, contents);
            } else {
                contents(ui);
            }
            #[cfg(test)]
            ui.data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-row-dropdown", response.id)),
                    (height > available, ui.min_rect()),
                )
            });
        });
}

/// Same-width, flat navigation rows. Badge space is inside the hit target.

pub fn navigation_row(
    ui: &mut egui::Ui,
    title: &str,
    selected: bool,
    count: Option<(usize, Color32)>,
) -> egui::Response {
    navigation_row_with_icon(ui, None, title, selected, count)
}

pub fn picker_row(ui: &mut egui::Ui, title: &str, selected: bool) -> egui::Response {
    navigation_row_content(
        ui,
        None,
        title,
        selected,
        &[],
        None,
        None,
        PICKER_ROW_HEIGHT,
        0.0,
    )
    .on_hover_text(title)
}

/// Center the visible glyph, not the font's advance or line box.

pub(crate) fn paint_centered_icon(
    ui: &egui::Ui,
    center: egui::Pos2,
    icon: &str,
    size: f32,
    color: Color32,
) -> egui::Rect {
    let glyph = ui
        .painter()
        .layout_no_wrap(icon.into(), egui::FontId::proportional(size), color);
    let pos = center - glyph.mesh_bounds.center().to_vec2();
    let bounds = glyph.mesh_bounds.translate(pos.to_vec2());
    ui.painter().galley(pos, glyph, color);
    bounds
}

/// Fixed rail target; badges are overlays and never affect its geometry.

pub(crate) fn navigation_icon(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    selected: bool,
    counts: &[(usize, Color32)],
    indicator: Option<RowIndicator>,
    hint: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(RAIL_BUTTON_SIZE, egui::Sense::click());
    if selected || response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, 5, if selected { SELECTED_FILL } else { HOVER_FILL });
    }
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(0.0, 10.0),
                egui::vec2(2.0, 28.0),
            ),
            1,
            crate::app::BLUE,
        );
    }
    let _glyph = paint_centered_icon(
        ui,
        rect.center(),
        icon,
        20.0,
        if selected {
            Color32::WHITE
        } else {
            crate::app::MUTED
        },
    );
    let total = counts
        .iter()
        .fold(0usize, |total, (n, _)| total.saturating_add(*n));
    let badge = (total > 0).then(|| {
        if total > 99 {
            "99+".into()
        } else {
            total.to_string()
        }
    });
    if let Some(text) = &badge {
        ui.painter().text(
            rect.right_top() + egui::vec2(-1.0, 1.0),
            egui::Align2::RIGHT_TOP,
            text,
            egui::FontId::proportional(10.0),
            Color32::WHITE,
        );
    }
    // Error > input > prolonged wait > work > ready. Color is accompanied by a glyph.
    let priority = |color| {
        if color == crate::app::RED {
            5
        } else if color == crate::app::PURPLE {
            4
        } else if color == crate::app::AMBER {
            3
        } else if color == crate::app::BLUE {
            2
        } else if color == crate::app::GREEN {
            1
        } else {
            0
        }
    };
    let count_status = counts
        .iter()
        .filter(|(n, _)| *n > 0)
        .max_by_key(|(_, color)| priority(*color))
        .filter(|(_, color)| priority(*color) > 0)
        .map(|(_, color)| (labeled_status_icon("", *color), *color, ""));
    let status = indicator.map(|indicator| match indicator {
        RowIndicator::Status(icon, color, label) => (icon, color, label),
        RowIndicator::Activity(color, label) => (
            if color == crate::app::PURPLE {
                egui_phosphor::regular::QUESTION
            } else {
                egui_phosphor::regular::GEAR_SIX
            },
            color,
            label,
        ),
    });
    let shown = match (count_status, status) {
        (Some(count), Some(status)) if priority(count.1) > priority(status.1) => Some(count),
        (_, Some(status)) => Some(status),
        (count, None) => count,
    };
    if let Some((icon, color, _)) = shown {
        let anchor = rect.right_bottom() - egui::vec2(1.0, 2.0);
        if icon == egui_phosphor::regular::GEAR_SIX {
            let bounds = egui::Rect::from_min_max(anchor - egui::Vec2::splat(13.0), anchor);
            if ui.is_rect_visible(bounds) {
                // The rail only samples existing frames; it must never schedule a repaint.
                let angle = if ui.is_enabled() && super::animations_enabled(ui.ctx()) {
                    current_gear_angle(ui)
                } else {
                    0.0
                };
                paint_gear(ui, bounds.center(), bounds.width(), color, angle);
            }
        } else {
            ui.painter().text(
                anchor,
                egui::Align2::RIGHT_BOTTOM,
                icon,
                egui::FontId::proportional(13.0),
                color,
            );
        }
    }
    let mut details = title.to_owned();
    if !hint.is_empty() {
        details.push_str(&format!("\n{hint}"));
    }
    if let Some((_, _, label)) = status.filter(|(_, _, label)| !label.is_empty()) {
        details.push_str(&format!("\n{label}"));
    }
    if hint.is_empty() {
        for (count, color) in counts.iter().filter(|(n, _)| *n > 0) {
            details.push_str(&format!("\n{count}: {}", rail_count_label(*color)));
        }
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            &details,
        )
    });
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(("test-rail-icon", title)),
            (
                rect,
                _glyph,
                selected,
                badge,
                shown.map(|(icon, color, _)| (icon.to_owned(), color)),
                details.clone(),
            ),
        )
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(details)
}

pub(super) fn rail_count_label(color: Color32) -> &'static str {
    if color == crate::app::RED {
        crate::tr!("Fehler")
    } else if color == crate::app::PURPLE {
        crate::tr!("Antwort oder Entscheidung erforderlich")
    } else if color == crate::app::AMBER {
        crate::tr!("Wartende Intents")
    } else if color == crate::app::BLUE {
        crate::tr!("Arbeitende Sessions")
    } else if color == crate::app::GREEN {
        crate::tr!("Erledigt")
    } else {
        crate::tr!("Anzahl")
    }
}

/// Side-anchored cached-data panels; egui constrains the Area to the viewport.

pub(crate) fn rail_popup(response: &egui::Response) -> egui::Popup<'_> {
    let width =
        (response.ctx.content_rect().right() - response.rect.right() - 24.0).clamp(1.0, 320.0);
    egui::Popup::menu(response)
        .align(egui::RectAlign::RIGHT_START)
        .align_alternatives(&[egui::RectAlign::RIGHT_END])
        .width(width)
}

pub(crate) fn picker_row_with_logo(
    ui: &mut egui::Ui,
    title: &str,
    selected: bool,
    logo: Option<&factory_core::ProjectLogo>,
    indicator: Option<RowIndicator>,
    motion: bool,
) -> egui::Response {
    let (activity, status, hint) = match indicator {
        Some(RowIndicator::Activity(color, hint)) => {
            (Some((motion, color, hint)), None, Some(hint))
        }
        Some(RowIndicator::Status(icon, color, hint)) => {
            (None, Some((icon, color, hint)), Some(hint))
        }
        None => (None, None, None),
    };
    navigation_row_content(
        ui,
        Some(RowIcon::Logo(logo)),
        title,
        selected,
        &[],
        activity,
        status,
        PICKER_ROW_HEIGHT,
        0.0,
    )
    .on_hover_text(hint.map_or_else(|| title.to_owned(), |hint| format!("{title} · {hint}")))
}

pub fn navigation_row_with_icon(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    title: &str,
    selected: bool,
    count: Option<(usize, Color32)>,
) -> egui::Response {
    navigation_row_with_badges(ui, icon, title, selected, count.as_slice()).on_hover_text(title)
}

pub fn navigation_row_with_badges(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    title: &str,
    selected: bool,
    counts: &[(usize, Color32)],
) -> egui::Response {
    navigation_row_content(
        ui,
        icon.map(RowIcon::Glyph),
        title,
        selected,
        counts,
        None,
        None,
        LIST_ROW_HEIGHT,
        0.0,
    )
}

pub fn navigation_row_with_activity(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    selected: bool,
    animate: bool,
    color: Color32,
    activity_label: &str,
) -> egui::Response {
    navigation_row_content(
        ui,
        Some(RowIcon::Glyph(icon)),
        title,
        selected,
        &[],
        Some((animate, color, activity_label)),
        None,
        LIST_ROW_HEIGHT,
        0.0,
    )
    .on_hover_text(activity_label)
}

fn current_gear_angle(ui: &egui::Ui) -> f32 {
    (ui.input(|i| i.time) % 2.4 / 2.4) as f32 * std::f32::consts::TAU
}

pub(crate) fn gear_angle(ui: &egui::Ui, animate: bool) -> f32 {
    if animate && super::animations_enabled(ui.ctx()) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        current_gear_angle(ui)
    } else {
        0.0
    }
}

pub fn navigation_row_with_status_icon(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    selected: bool,
    status_icon: &str,
    status_color: Color32,
    status_label: &str,
) -> egui::Response {
    navigation_row_content(
        ui,
        Some(RowIcon::Glyph(icon)),
        title,
        selected,
        &[],
        None,
        Some((status_icon, status_color, status_label)),
        LIST_ROW_HEIGHT,
        0.0,
    )
    .on_hover_text(status_label)
}

pub(crate) fn navigation_row_with_trailing_action(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    selected: bool,
    counts: &[(usize, Color32)],
    indicator: Option<RowIndicator>,
    animate: bool,
) -> (egui::Response, egui::Rect) {
    let (activity, status, hint) = match indicator {
        Some(RowIndicator::Activity(color, hint)) => {
            (Some((animate, color, hint)), None, Some(hint))
        }
        Some(RowIndicator::Status(icon, color, hint)) => {
            (None, Some((icon, color, hint)), Some(hint))
        }
        None => (None, None, None),
    };
    let row = navigation_row_content(
        ui,
        Some(RowIcon::Glyph(icon)),
        title,
        selected,
        counts,
        activity,
        status,
        LIST_ROW_HEIGHT,
        NAVIGATION_ACTION_SIZE.x,
    );
    let action = egui::Rect::from_center_size(
        egui::pos2(
            row.rect.right() - 5.0 - NAVIGATION_ACTION_SIZE.x / 2.0,
            row.rect.center().y,
        ),
        NAVIGATION_ACTION_SIZE,
    );
    (
        if let Some(hint) = hint {
            row.on_hover_text(hint)
        } else {
            row
        },
        action,
    )
}

pub(super) fn navigation_row_content(
    ui: &mut egui::Ui,
    icon: Option<RowIcon<'_>>,
    title: &str,
    selected: bool,
    counts: &[(usize, Color32)],
    activity: Option<(bool, Color32, &str)>,
    status_icon: Option<(&str, Color32, &str)>,
    height: f32,
    trailing_width: f32,
) -> egui::Response {
    const BADGE_MIN_WIDTH: f32 = 24.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            activity
                .map(|(_, _, label)| label)
                .or(status_icon.map(|(_, _, label)| label))
                .map_or_else(|| title.to_owned(), |text| format!("{title} · {text}")),
        )
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = ui.is_enabled() && ui.rect_contains_pointer(rect);
    if selected || hovered || response.has_focus() {
        let fill = if selected { SELECTED_FILL } else { HOVER_FILL };
        ui.painter().rect_filled(rect, 5, fill);
    }
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(0.0, 10.0),
                egui::vec2(3.0, rect.height() - 20.0),
            ),
            2,
            crate::app::BLUE,
        );
    }
    let color = if selected || hovered || response.has_focus() {
        Color32::from_rgb(241, 244, 249)
    } else {
        crate::app::MUTED
    };
    let badges: Vec<_> = counts
        .iter()
        .copied()
        .filter(|(n, _)| *n > 0)
        .map(|(n, color)| {
            let text = ui.painter().layout_no_wrap(
                n.to_string(),
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            );
            let size = egui::vec2((text.size().x + 14.0).max(BADGE_MIN_WIDTH), 22.0);
            (text, size, color)
        })
        .collect();
    let badge_width = badges.iter().map(|(_, size, _)| size.x + 6.0).sum::<f32>()
        + if activity.is_some() || status_icon.is_some() {
            BADGE_MIN_WIDTH + 6.0
        } else {
            0.0
        };
    let icon_width = match icon {
        Some(RowIcon::Glyph(icon)) => {
            paint_centered_icon(
                ui,
                egui::pos2(rect.left() + 23.0, rect.center().y),
                icon,
                20.0,
                color,
            );
            NAVIGATION_GLYPH_WIDTH
        }
        Some(RowIcon::Logo(logo)) => {
            const SIDE: f32 = 24.0;
            if ui.is_rect_visible(rect) {
                let center = egui::pos2(rect.left() + 14.0 + SIDE / 2.0, rect.center().y);
                crate::project_logo::paint_logo(
                    ui,
                    egui::Rect::from_center_size(center, egui::Vec2::splat(SIDE)),
                    logo,
                    title,
                );
            }
            SIDE + 8.0
        }
        None => 0.0,
    };
    let job = elided_text_job(
        title.to_owned(),
        egui::FontId::proportional(16.0),
        color,
        (rect.width() - 28.0 - badge_width - icon_width - trailing_width).max(1.0),
        1,
    );
    let galley = ui.painter().layout_job(job);
    let text_pos = egui::pos2(
        rect.left() + NAVIGATION_TEXT_PADDING + icon_width,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(text_pos, galley, color);
    let mut right = rect.right() - 14.0 - trailing_width;
    for (text, size, color) in badges.into_iter().rev() {
        let center = egui::pos2(right - size.x / 2.0, rect.center().y);
        let pill = egui::Rect::from_center_size(center, size);
        ui.painter().rect_filled(pill, 11, pill_fill(color));
        ui.painter().galley(
            center - text.mesh_bounds.center().to_vec2(),
            text,
            Color32::WHITE,
        );
        right -= size.x + 6.0;
    }
    if let Some((animate, color, _)) = activity {
        let center = egui::pos2(right - BADGE_MIN_WIDTH / 2.0, rect.center().y);
        if ui.is_rect_visible(egui::Rect::from_center_size(
            center,
            egui::Vec2::splat(18.0),
        )) {
            paint_gear(ui, center, 18.0, color, gear_angle(ui, animate));
        }
    } else if let Some((icon, color, _)) = status_icon {
        ui.painter().text(
            egui::pos2(right - BADGE_MIN_WIDTH / 2.0, rect.center().y),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(20.0),
            color,
        );
    }
    action_tooltip(ui, response, None).on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn paint_gear(ui: &egui::Ui, center: egui::Pos2, size: f32, color: Color32, angle: f32) {
    let gear = ui.painter().layout_no_wrap(
        egui_phosphor::regular::GEAR_SIX.into(),
        egui::FontId::proportional(size),
        color,
    );
    let offset = egui::emath::Rot2::from_angle(angle) * gear.mesh_bounds.center().to_vec2();
    ui.painter()
        .add(egui::epaint::TextShape::new(center - offset, gear, color).with_angle(angle));
}

pub(crate) fn opencode_activity_toggle(ui: &mut egui::Ui, selected: bool) -> egui::Response {
    cli_toggle(
        ui,
        selected,
        crate::tr!("CLI-Vorschau"),
        crate::tr!("Aktuellen Session-Text in den Kacheln anzeigen"),
    )
}

pub(crate) fn cli_toggle(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    hint: &str,
) -> egui::Response {
    let response = ui.add(
        egui::Button::new(())
            .min_size(egui::Vec2::splat(ICON_BUTTON_SIZE))
            .selected(selected),
    );
    paint_centered_icon(
        ui,
        response.rect.center(),
        egui_phosphor::regular::TERMINAL_WINDOW,
        20.0,
        ui.style().interact(&response).text_color(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            response.enabled(),
            selected,
            label,
        )
    });
    response
        .on_hover_text(format!("{label}\n{hint}"))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    blocked: Option<&str>,
) -> egui::Response {
    icon_button_impl(ui, icon, label, blocked, false, None)
}

pub(crate) fn status_icon_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    blocked: Option<&str>,
    color: Option<Color32>,
) -> egui::Response {
    icon_button_impl(ui, icon, label, blocked, false, color)
}

pub(crate) fn primary_action_fill() -> Color32 {
    crate::app::BLUE.gamma_multiply(0.7)
}

pub(crate) fn primary_action_hover_fill() -> Color32 {
    crate::app::BLUE.gamma_multiply(0.8)
}

/// Use the same neutral button surface as the adjacent project picker.

pub(crate) fn project_menu_button(ui: &mut egui::Ui) -> egui::Response {
    let response = ui.add(egui::Button::new(()).min_size(RAIL_BUTTON_SIZE));
    paint_centered_icon(
        ui,
        response.rect.center(),
        egui_phosphor::regular::DOTS_THREE_VERTICAL,
        20.0,
        ui.style().interact(&response).text_color(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn navigation_action_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    blocked: Option<&str>,
    rail: bool,
) -> egui::Response {
    let response = accent_button(
        ui,
        egui::Button::new(()).min_size(if rail {
            RAIL_BUTTON_SIZE
        } else {
            NAVIGATION_ACTION_SIZE
        }),
        blocked,
        primary_action_fill(),
    );
    paint_centered_icon(
        ui,
        response.rect.center(),
        icon,
        20.0,
        ui.style().interact(&response).text_color(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new(("test-navigation-action", label)),
            response.rect,
        )
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label)
}

pub fn flat_icon_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    blocked: Option<&str>,
) -> egui::Response {
    icon_button_impl(ui, icon, label, blocked, true, None)
}

pub(super) fn icon_button_impl(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    blocked: Option<&str>,
    flat: bool,
    color: Option<Color32>,
) -> egui::Response {
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0);
            if flat {
                ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            }
            action_widget(
                ui,
                |ui: &mut egui::Ui| {
                    let response =
                        ui.add(egui::Button::new(()).min_size(egui::Vec2::splat(ICON_BUTTON_SIZE)));
                    if ui.is_rect_visible(response.rect) {
                        let color =
                            color.unwrap_or_else(|| ui.style().interact(&response).text_color());
                        paint_centered_icon(ui, response.rect.center(), icon, 20.0, color);
                    }
                    response
                },
                blocked,
            )
        })
        .inner;
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new(("test-icon-button", label)), response.rect)
    });
    response.on_hover_text(label)
}
