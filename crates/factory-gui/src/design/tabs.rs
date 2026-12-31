use super::*;

/// Shared search-left / tabs-right toolbar, with an optional leading action.

pub fn section_toolbar(
    ui: &mut egui::Ui,
    id: &str,
    query: &mut String,
    hint: &str,
    tabs: &[(&str, usize)],
    selected: &mut usize,
) {
    section_toolbar_with(ui, id, query, hint, tabs, selected, |_| {});
}

pub fn section_toolbar_with(
    ui: &mut egui::Ui,
    id: &str,
    query: &mut String,
    hint: &str,
    tabs: &[(&str, usize)],
    selected: &mut usize,
    leading: impl FnOnce(&mut egui::Ui),
) {
    section_toolbar_extras(ui, id, query, hint, tabs, selected, leading, 0.0, |_| {});
}

pub(crate) fn section_filter<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    selected: &mut T,
    options: &[(T, &str)],
) -> egui::Response {
    let text = options
        .iter()
        .find(|(value, _)| value == selected)
        .map_or("", |(_, text)| *text);
    let response = egui::ComboBox::from_id_salt("section-filter")
        .selected_text(text)
        .width(SECTION_FILTER_WIDTH)
        .show_ui(ui, |ui| {
            for &(value, text) in options {
                let option = navigation_row(ui, text, *selected == value, None);
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-section-filter-option", label, text)),
                        option.rect,
                    )
                });
                if option.clicked() {
                    *selected = value;
                    ui.close();
                }
            }
        })
        .response;
    response
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn section_toolbar_extras(
    ui: &mut egui::Ui,
    id: &str,
    query: &mut String,
    hint: &str,
    tabs: &[(&str, usize)],
    selected: &mut usize,
    leading: impl FnOnce(&mut egui::Ui),
    filter_width: f32,
    filter: impl FnOnce(&mut egui::Ui),
) {
    section_toolbar_action(
        ui,
        id,
        query,
        hint,
        tabs,
        selected,
        leading,
        filter_width,
        filter,
        None,
    );
}

pub fn section_toolbar_action<C: Copy + Into<Option<usize>>>(
    ui: &mut egui::Ui,
    id: &str,
    query: &mut String,
    hint: &str,
    tabs: &[(&str, C)],
    selected: &mut usize,
    leading: impl FnOnce(&mut egui::Ui),
    filter_width: f32,
    filter: impl FnOnce(&mut egui::Ui),
    action: Option<(&str, Option<&str>)>,
) -> bool {
    let labels: Vec<_> = tabs
        .iter()
        .map(|&(title, count)| {
            let count = count.into();
            (
                count.map_or_else(|| title.to_owned(), |count| format!("{title} ({count})")),
                count,
            )
        })
        .collect();
    ui.push_id(id, |ui| {
        let tab_width = section_tab_width(ui, labels.iter().map(|(label, _)| label.as_str()));
        let reserved = tabs.len() as f32 * (tab_width + ui.spacing().item_spacing.x)
            + if filter_width > 0.0 {
                filter_width + ui.spacing().item_spacing.x
            } else {
                0.0
            };
        let action_fits = action.is_some_and(|(label, _)| {
            let width = ui
                .painter()
                .layout_no_wrap(
                    label.to_owned(),
                    egui::TextStyle::Button.resolve(ui.style()),
                    Color32::WHITE,
                )
                .size()
                .x;
            ui.available_width()
                >= reserved
                    + 80.0
                    + width
                    + 2.0 * ui.spacing().button_padding.x
                    + ui.spacing().item_spacing.x
        });
        let show_action = |ui: &mut egui::Ui| {
            action.is_some_and(|(label, blocked)| {
                let button = self::button(ui, egui::Button::new(label), blocked);
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new(format!("test-{id}-action")), button.rect)
                });
                button.clicked()
            })
        };
        let clicked_above = !action_fits && show_action(ui);
        let _row = ui.horizontal(|ui| {
            leading(ui);
            let clicked_inline = action_fits && show_action(ui);
            let width = (ui.available_width() - reserved).clamp(80.0, 280.0)
                - f32::from(INPUT_MARGIN.left + INPUT_MARGIN.right);
            let _search = ui.add(
                singleline(query)
                    .hint_text(input_hint(hint))
                    .desired_width(width),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new(format!("test-{id}-search")), _search.rect)
            });
            filter(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (index, (label, _count)) in labels.iter().enumerate().rev() {
                    let active = *selected == index;
                    let tab = tab(ui, label, active, tab_width, false).0;
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            egui::Id::new((format!("test-{id}-bucket-tab"), index)),
                            (tab.rect, active, *_count),
                        )
                    });
                    if tab.clicked() {
                        *selected = index;
                    }
                }
            });
            clicked_inline
        });
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new(format!("test-{id}-controls-row")),
                _row.response.rect,
            )
        });
        clicked_above || _row.inner
    })
    .inner
}

pub(crate) fn section_tab_width<'a>(
    ui: &egui::Ui,
    labels: impl IntoIterator<Item = &'a str>,
) -> f32 {
    labels
        .into_iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(
                    label.to_owned(),
                    egui::FontId::proportional(16.0),
                    Color32::WHITE,
                )
                .size()
                .x
                + 24.0
        })
        .fold(SECTION_TAB_WIDTH, f32::max)
}

/// Shared tab appearance for list sections and the global session header.
/// Closing a header tab only removes the view, never the underlying session.
pub fn tab(
    ui: &mut egui::Ui,
    text: &str,
    selected: bool,
    width: f32,
    closable: bool,
) -> (egui::Response, bool) {
    tab_with_icon(ui, None, text, selected, width, closable)
}

pub fn tab_with_icon(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    text: &str,
    selected: bool,
    width: f32,
    closable: bool,
) -> (egui::Response, bool) {
    tab_with_icon_blocked(ui, icon, text, selected, width, closable, None)
}

pub fn tab_with_icon_blocked(
    ui: &mut egui::Ui,
    icon: Option<&str>,
    text: &str,
    selected: bool,
    width: f32,
    closable: bool,
    blocked: Option<&str>,
) -> (egui::Response, bool) {
    let (tab, close) = tab_control(
        ui,
        icon.map(TabIcon::Glyph),
        text,
        selected,
        width,
        closable.then_some(TabAction::Close),
        None,
        blocked,
    );
    (tab, close.is_some_and(|close| close.clicked()))
}

pub fn session_tab(
    ui: &mut egui::Ui,
    status: SessionTabStatus,
    text: &str,
    selected: bool,
    width: f32,
    blocked: Option<&str>,
    animate: bool,
) -> (egui::Response, bool) {
    let (tab, close) = tab_control(
        ui,
        Some(TabIcon::Session(status, animate)),
        text,
        selected,
        width,
        Some(TabAction::Close),
        None,
        blocked,
    );
    (tab, close.is_some_and(|close| close.clicked()))
}

impl RunTabStatus {
    pub(crate) fn waiting(label: &'static str) -> Self {
        let color = crate::app::AMBER;
        Self::Glyph(status_icon(color), color, label)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Working(_) => crate::tr!("Ausführung läuft"),
            Self::Glyph(_, _, label) => label,
            Self::Promptable => crate::tr!("OpenCode: Prompt möglich"),
            Self::Idle => crate::tr!("Inaktiv · kein Prompt möglich"),
        }
    }
}

pub fn run_tab(
    ui: &mut egui::Ui,
    id: egui::Id,
    title: &str,
    selected: bool,
    status: RunTabStatus,
    attempts: bool,
    animate: bool,
) -> (egui::Response, Option<egui::Response>) {
    let width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(
                title.into(),
                egui::FontId::proportional(16.0),
                Color32::WHITE,
            )
            .size()
            .x
            .ceil()
    }) + 2.0 * TAB_PADDING_X
        + TAB_ICON_SPACE
        + if attempts { 32.0 } else { 0.0 };
    tab_control(
        ui,
        Some(TabIcon::Status(status, animate)),
        title,
        selected,
        width.min(ui.max_rect().width()),
        attempts.then_some(TabAction::Attempts),
        Some(id),
        None,
    )
}

pub(super) fn tab_control(
    ui: &mut egui::Ui,
    icon: Option<TabIcon<'_>>,
    text: &str,
    selected: bool,
    width: f32,
    action: Option<TabAction>,
    id: Option<egui::Id>,
    blocked: Option<&str>,
) -> (egui::Response, Option<egui::Response>) {
    let size = egui::vec2(width, SECTION_TAB_HEIGHT);
    let (rect, response) = if let Some(id) = id {
        let (_, rect) = ui.allocate_space(size);
        (rect, ui.interact(rect, id, egui::Sense::click()))
    } else {
        ui.allocate_exact_size(size, egui::Sense::click())
    };
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 18.0, rect.center().y),
        egui::vec2(28.0, 28.0),
    );
    let action_button = action.map(|action| {
        let (id, icon, label) = match action {
            TabAction::Close => (
                "close",
                egui_phosphor::regular::X,
                crate::tr!("Tab schließen — Session läuft weiter"),
            ),
            TabAction::Attempts => (
                "attempts",
                egui_phosphor::regular::CARET_DOWN,
                crate::tr!("Session auswählen"),
            ),
        };
        let button = action_tooltip(
            ui,
            ui.interact(close_rect, response.id.with(id), egui::Sense::click()),
            blocked,
        )
        .on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
        button.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        (action, button, icon)
    });
    // A child action takes hovered() away from its parent, but the whole tab
    // must stay highlighted while the pointer is over that action.
    let hovered = ui.is_enabled() && ui.rect_contains_pointer(rect);
    let label = match &icon {
        Some(TabIcon::Status(status, _)) => {
            std::borrow::Cow::Owned(format!("{text} — {}", status.label()))
        }
        Some(TabIcon::Session(
            SessionTabStatus {
                label: Some(status),
                ..
            },
            _,
        )) => std::borrow::Cow::Owned(format!("{text} — {status}")),
        _ => std::borrow::Cow::Borrowed(text),
    };
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label.as_ref(),
        )
    });
    if selected || hovered || response.has_focus() {
        ui.painter()
            .rect_filled(rect, 2, if selected { SELECTED_FILL } else { HOVER_FILL });
    }
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(rect.left(), rect.bottom() - 3.0),
                rect.right_bottom(),
            ),
            0,
            crate::app::BLUE,
        );
    }
    let color = if selected || hovered {
        ui.visuals().text_color()
    } else {
        crate::app::MUTED
    };
    let compact_session = matches!(icon, Some(TabIcon::Session(..)));
    let icon_space = if compact_session {
        24.0
    } else if icon.is_some() {
        TAB_ICON_SPACE
    } else {
        0.0
    };
    let close_space = if action.is_some() { 32.0 } else { 0.0 };
    let session_title = matches!(action, Some(TabAction::Close));
    let content_rect = egui::Rect::from_min_max(
        rect.min + egui::vec2(TAB_PADDING_X + icon_space, 0.0),
        rect.max - egui::vec2(TAB_PADDING_X + close_space, 0.0),
    );
    let font = egui::FontId::proportional(if session_title {
        SESSION_TITLE_FONT_SIZE
    } else {
        16.0
    });
    let text = if session_title {
        single_line_title(text)
    } else {
        text.to_owned()
    };
    let width = content_rect.width().max(0.0);
    let galley = if compact_session {
        faded_single_line(ui, text, font, color, width)
    } else {
        ui.painter()
            .layout_job(elided_text_job(text, font, color, width, 1))
    };
    let text_rect = if compact_session {
        egui::Rect::from_min_size(
            egui::pos2(
                content_rect.left(),
                content_rect.center().y - galley.size().y / 2.0,
            ),
            galley.size(),
        )
    } else {
        egui::Rect::from_center_size(content_rect.center(), galley.size())
    };
    let position = text_rect.min;
    let _text_center = position + galley.size() / 2.0;
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            response.id.with("test-tab-alignment"),
            (text_rect.left(), text_rect.right(), rect),
        )
    });
    ui.painter().galley(position, galley, color);
    match icon {
        Some(TabIcon::Session(status, animate)) => {
            let center = egui::pos2(rect.left() + TAB_PADDING_X + 9.0, rect.center().y);
            if status.working {
                paint_gear(
                    ui,
                    center,
                    18.0,
                    status.color,
                    gear_angle(ui, animate && ui.is_enabled() && ui.is_rect_visible(rect)),
                );
            } else {
                ui.painter().text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    status.glyph,
                    egui::FontId::proportional(18.0),
                    status.color,
                );
            }
        }
        Some(TabIcon::Glyph(icon)) => {
            ui.painter().text(
                egui::pos2(text_rect.left() - 8.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                icon,
                egui::FontId::proportional(20.0),
                color,
            );
        }
        Some(TabIcon::Status(status, animate)) => {
            let center = egui::pos2(rect.left() + TAB_PADDING_X + 10.0, rect.center().y);
            match status {
                RunTabStatus::Working(color) => paint_gear(
                    ui,
                    center,
                    18.0,
                    color,
                    gear_angle(
                        ui,
                        animate
                            && ui.is_rect_visible(egui::Rect::from_center_size(
                                center,
                                egui::Vec2::splat(18.0),
                            )),
                    ),
                ),
                RunTabStatus::Promptable => paint_opencode_mark(ui, center),
                status => {
                    let (glyph, color) = match status {
                        RunTabStatus::Glyph(glyph, color, _) => (glyph, color),
                        _ => (egui_phosphor::regular::MOON_STARS, crate::app::MUTED),
                    };
                    ui.painter().text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        glyph,
                        egui::FontId::proportional(18.0),
                        color,
                    );
                }
            }
        }
        None => {}
    }
    let action_button = action_button.map(|(_action, button, glyph)| {
        // Paint inside the exact hit rectangle: a Button would expand to the
        // global minimum control height and shift the icon below the title.
        let icon =
            ui.painter()
                .layout_no_wrap(glyph.to_string(), egui::FontId::proportional(18.0), color);
        let icon_position = close_rect.center() - icon.size() / 2.0;
        #[cfg(test)]
        if matches!(_action, TabAction::Close) {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    response.id.with("test-tab-content"),
                    (
                        rect,
                        _text_center,
                        icon_position + icon.size() / 2.0,
                        close_rect,
                        hovered,
                    ),
                )
            });
        }
        ui.painter().galley(icon_position, icon, color);
        button
    });
    (
        action_tooltip(ui, response, blocked)
            .on_hover_text(label)
            .on_hover_cursor(egui::CursorIcon::PointingHand),
        action_button,
    )
}

pub(crate) fn faded_single_line(
    ui: &egui::Ui,
    text: String,
    font: egui::FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let whole = ui.painter().layout_no_wrap(text, font.clone(), color);
    if whole.size().x <= width {
        return whole;
    }

    // Measure complete glyphs, then fade only the last five visible characters.
    // Alpha blends against the actual background, including on hover and selection.
    let count = whole.rows.first().map_or(0, |row| {
        row.glyphs
            .iter()
            .take_while(|glyph| glyph.max_x() <= width)
            .count()
    });
    let visible: String = whole.job.text.chars().take(count).collect();
    let visible = visible.trim_end();
    let count = visible.chars().count();
    let fade = [0.83, 0.64, 0.44, 0.24, 0.06];
    let start = visible
        .char_indices()
        .nth(count.saturating_sub(fade.len()))
        .map_or(0, |(start, _)| start);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &visible[..start],
        0.0,
        egui::TextFormat::simple(font.clone(), color),
    );
    for (ch, opacity) in visible[start..]
        .chars()
        .zip(fade.into_iter().skip(fade.len().saturating_sub(count)))
    {
        let mut bytes = [0; 4];
        job.append(
            ch.encode_utf8(&mut bytes),
            0.0,
            egui::TextFormat::simple(font.clone(), color.gamma_multiply(opacity)),
        );
    }
    ui.painter().layout_job(job)
}

pub(super) fn paint_opencode_mark(ui: &egui::Ui, center: egui::Pos2) {
    // Official transparent dark mark, scaled to 16×20 pt:
    // https://opencode.ai/brand/files/opencode-logo-transparent-dark.svg
    let origin = center - egui::vec2(8.0, 10.0);
    let paint = |x, y, w, h, color| {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(origin + egui::vec2(x, y), egui::vec2(w, h)),
            0,
            color,
        );
    };
    let ink = Color32::from_gray(238);
    paint(0.0, 0.0, 16.0, 4.0, ink);
    paint(0.0, 16.0, 16.0, 4.0, ink);
    paint(0.0, 4.0, 4.0, 12.0, ink);
    paint(12.0, 4.0, 4.0, 12.0, ink);
    paint(
        4.0,
        8.0,
        8.0,
        8.0,
        Color32::from_rgba_unmultiplied(238, 238, 238, 71),
    );
}

/// Unicode-safe display elision. Never use this to mutate stored content.

pub fn elide(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let mut result = chars.by_ref().take(max).collect::<String>();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

pub fn elide_first_line(text: &str, max: usize) -> String {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    let mut result = elide(first, max);
    if lines.next().is_some() && !result.ends_with('…') {
        result.push('…');
    }
    result
}

pub fn elided_text_job(
    text: String,
    font: egui::FontId,
    color: Color32,
    width: f32,
    rows: usize,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text, font, color, width);
    job.wrap.max_rows = rows.max(1);
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    job
}
