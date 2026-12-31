use super::*;

/// Compact transcript disclosure, with no navigation chrome or status controls.

pub(crate) fn task_header(
    ui: &mut egui::Ui,
    title: &str,
    status: &str,
    color: Color32,
    open: bool,
) -> egui::Response {
    task_status_header(ui, title, status, color, open, None)
}

/// Align expanded content with the header text, after its result and disclosure.

pub(crate) fn task_body<R>(
    ui: &mut egui::Ui,
    result: bool,
    body: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let glyph = activity_glyph_width(ui, &FontId::monospace(CLI_FONT_SIZE));
    let left = (f32::from(LOG_INSET) + if result { 24.0 } else { 0.0 } + 2.0 * glyph).round() as i8;
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left,
            right: 0,
            top: 0,
            bottom: 0,
        })
        .show(ui, body)
}

pub(crate) fn task_status_header(
    ui: &mut egui::Ui,
    title: &str,
    status: &str,
    color: Color32,
    open: bool,
    result: Option<TaskStatus>,
) -> egui::Response {
    let font = FontId::monospace(CLI_FONT_SIZE);
    let height = line_height(ui) + 8.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    let heading = format!("{} {title}", if open { "-" } else { "+" });
    let suffix = if status.is_empty() {
        String::new()
    } else {
        format!(" · {status}")
    };
    let text = format!("{heading}{suffix}");
    let prefix = if result.is_some() { 24.0 } else { 0.0 };
    let width = (rect.width() - 2.0 * f32::from(LOG_INSET) - prefix).max(1.0);
    let layout = |text: String, color, max_width| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, font.clone(), color);
        job.wrap.max_width = max_width;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let suffix = layout(suffix, color, width * 0.6);
    let title_color = if response.hovered() || response.has_focus() {
        Color32::WHITE
    } else {
        MUTED
    };
    let heading = layout(heading, title_color, (width - suffix.size().x).max(1.0));
    let mut start =
        rect.left_top() + egui::vec2(f32::from(LOG_INSET), (height - heading.size().y) / 2.0);
    if let Some(result) = result {
        match result {
            TaskStatus::Running => {
                paint_activity_spinner(ui, ui.painter(), start, 18.0, heading.size().y)
            }
            state => {
                ui.painter().text(
                    start,
                    egui::Align2::LEFT_TOP,
                    match state {
                        TaskStatus::Waiting => egui_phosphor::regular::CLOCK,
                        TaskStatus::Succeeded => egui_phosphor::regular::CHECK,
                        _ => egui_phosphor::regular::X,
                    },
                    FontId::proportional(CLI_FONT_SIZE),
                    color,
                );
            }
        }
        start.x += prefix;
    }
    let suffix_start = start + egui::vec2(heading.size().x, 0.0);
    ui.painter().galley(start, heading, title_color);
    ui.painter().galley(suffix_start, suffix, color);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &text)
    });
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(text)
}

pub fn activity_group(ui: &mut egui::Ui, items: &[Activity<'_>]) -> egui::Response {
    let id = items[0].expansion_key();
    // Either end can grow: live events append tools and older history can prepend them.
    let open = ui.data(|data| {
        items.iter().any(|item| {
            data.get_temp::<bool>(item.expansion_key())
                .unwrap_or_default()
        })
    });
    let marker = if open { "-" } else { "+" };
    let summary = activity_summary(items);
    let action = if open {
        crate::tr!("Aktivität einklappen")
    } else {
        crate::tr!("Aktivität aufklappen")
    };
    let width = ui.available_width();
    let inset = f32::from(LOG_INSET);
    let active = items.iter().any(Activity::running);
    let font = FontId::monospace(CLI_FONT_SIZE);
    let glyph_width = activity_glyph_width(ui, &font);
    let prefix = 2.0 * glyph_width;
    let galley = ui.painter().layout(
        format!("{marker} {summary}"),
        font,
        Color32::PLACEHOLDER,
        (width - 2.0 * inset).max(1.0),
    );
    let height = line_height(ui).max(galley.size().y) + 8.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            format!("{action}: {summary}"),
        )
    });
    let color = if response.hovered() || response.has_focus() {
        Color32::WHITE
    } else {
        MUTED
    };
    let start = rect.left_top() + egui::vec2(inset, (height - galley.size().y) / 2.0);
    if active {
        let line = line_height(ui);
        paint_activity_spinner(
            ui,
            ui.painter(),
            start - egui::vec2(prefix, 0.0),
            glyph_width,
            line,
        );
    }
    ui.painter().galley(start, galley, color);
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(action);
    let reveal_end = id.with("reveal-end");
    if response.clicked() {
        ui.data_mut(|data| {
            for item in items {
                let key = item.expansion_key();
                if open {
                    data.remove::<bool>(key);
                } else {
                    data.insert_temp(key, true);
                }
            }
            // A live update must not trigger the scroll used for an explicit click.
            data.insert_temp(reveal_end, !open);
        });
        ui.ctx().request_repaint();
    }
    if open {
        // Carry the chosen state onto appended/prepended calls, independently of status.
        if !response.clicked() {
            ui.data_mut(|data| {
                for item in items {
                    data.insert_temp(item.expansion_key(), true);
                }
            });
        }
        ui.push_id(id, |ui| {
            let mut index = 0;
            while index < items.len() {
                let skipped = reserve_offscreen_activity_run(ui, &items[index..]);
                if skipped > 0 {
                    index += skipped;
                    continue;
                }
                let item = &items[index];
                let rect = ui
                    .push_id(
                        (item.entry.message["id"].as_str(), item.part, index),
                        |ui| {
                            if item.part.is_some() {
                                let source = ToolSelection::new(
                                    item.command,
                                    item.entry,
                                    item.part,
                                    item.value,
                                    false,
                                );
                                if background_shell_started(item.value) {
                                    compact_activity_row(
                                        ui,
                                        tool_name(item.value),
                                        tool_input(item.value)["command"].as_str().unwrap_or(""),
                                        item.background_result
                                            .map_or(tool_status(item.value), tool_status),
                                        source,
                                        item.running(),
                                        true,
                                    );
                                } else {
                                    render_tool_row_active(
                                        ui,
                                        item.value,
                                        Some(source),
                                        TOOL_BACKGROUND,
                                        item.running(),
                                    );
                                }
                            } else {
                                let source = Some(ToolSelection::new(
                                    item.command,
                                    item.entry,
                                    None,
                                    item.value,
                                    false,
                                ));
                                native_activity_with_execution(
                                    ui,
                                    item.value,
                                    source,
                                    TOOL_BACKGROUND,
                                    item.running(),
                                );
                            }
                        },
                    )
                    .response
                    .rect;
                ui.data_mut(|data| data.insert_temp(item.expansion_key().with("rect"), rect));
                index += 1;
            }
        });
        // Wait for the expanded layout; invisible history measurements must not consume the jump.
        if ui.is_visible()
            && ui
                .data_mut(|data| data.remove_temp::<bool>(reveal_end))
                .unwrap_or_default()
        {
            let overflow = ui.next_widget_position().y - ui.clip_rect().bottom();
            if overflow > 0.0 {
                ui.scroll_with_delta_animation(
                    egui::vec2(0.0, -overflow),
                    egui::style::ScrollAnimation::none(),
                );
            }
        }
    }
    response
}

pub(super) fn reserve_offscreen_activity_run(ui: &mut egui::Ui, items: &[Activity<'_>]) -> usize {
    let height = line_height(ui) + 8.0;
    let spacing = ui.spacing().item_spacing.y;
    let top = ui.next_widget_position();
    let width = ui.available_width();
    let rect = |index: usize| {
        egui::Rect::from_min_size(
            top + egui::vec2(0.0, index as f32 * (height + spacing)),
            egui::vec2(width, height),
        )
    };
    let count = items
        .iter()
        .enumerate()
        .take_while(|(index, item)| {
            item.part.is_some()
                && !matches!(tool_name(item.value), "question" | "form" | "permission")
                && !ui.is_rect_visible(rect(*index))
        })
        .count();
    if count > 0 {
        // Keep exact positions for scroll anchors, but don't create hundreds of
        // offscreen widgets or inspect their inputs/output during a live frame.
        ui.allocate_exact_size(
            egui::vec2(width, count as f32 * (height + spacing) - spacing),
            egui::Sense::hover(),
        );
        ui.data_mut(|data| {
            for (index, item) in items[..count].iter().enumerate() {
                data.insert_temp(item.expansion_key().with("rect"), rect(index));
            }
        });
    }
    count
}

impl TranscriptRow {
    pub fn key(&self) -> String {
        match self {
            Self::Message(_, entry) => format!(
                "message/{:?}/{}/{}",
                message_identity(entry),
                entry.sequence,
                entry.sample_revision
            ),
            Self::Question(q) => format!("question/{}/{}", q.id, q.update_seq.0),
            Self::Factory(step) => format!("factory/{:?}", step.key()),
        }
    }
}
