use super::*;

impl ToolPreview {
    pub(super) fn new(limited: bool) -> Self {
        // Also bound layout work for minified data with very few newlines.
        Self {
            remaining: limited.then_some((20, 4096)),
            cut: false,
        }
    }

    pub(super) fn take<'a>(&mut self, text: &'a str) -> Option<&'a str> {
        if text.is_empty() || self.cut {
            return None;
        }
        let Some((lines, bytes)) = &mut self.remaining else {
            return Some(text);
        };
        let max = text.floor_char_boundary(text.len().min(*bytes));
        let mut end = 0;
        for line in text[..max].split_inclusive('\n').take(*lines) {
            end += line.len();
            *lines -= 1;
        }
        *bytes -= end;
        self.cut = end < text.len();
        (end > 0).then(|| {
            if self.cut || *lines == 0 {
                text[..end]
                    .strip_suffix("\r\n")
                    .or_else(|| text[..end].strip_suffix('\n'))
                    .unwrap_or(&text[..end])
            } else {
                text
            }
        })
    }

    pub(super) fn text(&mut self, ui: &mut egui::Ui, text: &str) {
        if let Some(text) = self.take(text) {
            read_text(ui, text, true);
        }
    }

    pub(super) fn json(&mut self, ui: &mut egui::Ui, text: &str) {
        let json = pretty_json_text(text).is_some();
        if let Some(text) = self.take(text) {
            read_code_with_limit(ui, text, json.then_some("json"), 256 * 1024);
        }
    }
}

pub(super) fn tool_call_id(part: &Value) -> Option<&str> {
    ["callId", "callID", "id"]
        .into_iter()
        .find_map(|key| part[key].as_str().filter(|id| !id.is_empty()))
}

impl ToolSelection {
    pub(super) fn new(
        command: CommandId,
        entry: &ArchivedMessage,
        index: Option<usize>,
        tool: &Value,
        revision: bool,
    ) -> Self {
        let message = message_identity(entry).0.map(str::to_owned);
        Self {
            command,
            sequence: (revision || message.is_none()).then_some(entry.sequence),
            message,
            index,
            call_id: index.and_then(|_| tool_call_id(tool)).map(str::to_owned),
        }
    }

    pub(super) fn resolve<'a>(&self, rows: &'a [TranscriptRow]) -> Option<&'a Value> {
        let entry = rows
            .iter()
            .filter_map(|row| match row {
                TranscriptRow::Message(command, entry)
                    if *command == self.command
                        && self.sequence.map_or_else(
                            || message_identity(entry).0 == self.message.as_deref(),
                            |seq| seq == entry.sequence,
                        ) =>
                {
                    Some(entry)
                }
                _ => None,
            })
            .max_by_key(|entry| entry.sequence)?;
        match (self.index, self.call_id.as_deref()) {
            (None, _) => Some(&entry.message),
            (Some(index), Some(id)) => archived_tool(entry, index)
                .filter(|tool| tool_call_id(tool) == Some(id))
                .or_else(|| {
                    parts(&entry.message)
                        .into_iter()
                        .find_map(|part| match part {
                            Part::Tool(tool) if tool_call_id(tool) == Some(id) => Some(tool),
                            _ => None,
                        })
                }),
            (Some(index), None) => archived_tool(entry, index),
        }
    }
}

pub(super) fn tool_dialog_id() -> egui::Id {
    egui::Id::new("opencode-tool-dialog")
}

pub(super) fn tool_detail_section(
    ui: &mut egui::Ui,
    section: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    let rect = ui.scope(body).response.rect;
    let top = ui.clip_rect().top();
    ui.data_mut(|data| {
        if let Some(mut layout) = data.get_temp::<ToolDetailLayout>(tool_dialog_id().with("layout"))
        {
            if layout
                .prior
                .as_ref()
                .is_some_and(|anchor| anchor.section == section)
            {
                layout.delta = rect.top() - top - layout.prior.as_ref().unwrap().y;
            }
            if layout.next.is_none() && rect.bottom() > top {
                layout.next = Some(ToolDetailAnchor {
                    section: section.into(),
                    y: rect.top() - top,
                });
            }
            data.insert_temp(tool_dialog_id().with("layout"), layout);
        }
    });
}

pub(super) fn tool_details_link(ui: &mut egui::Ui, cut: bool, source: Option<ToolSelection>) {
    if let Some(source) = source.filter(|_| cut) {
        log_line(ui, LOG_INSET, |ui| {
            let link = ui.link(crate::tr!("… Vollständigen Toolcall anzeigen"));
            if link.clicked() {
                ui.data_mut(|data| data.insert_temp(tool_dialog_id(), source));
            }
        });
    }
}

pub(crate) fn show_tool_dialog(ctx: &egui::Context, rows: &[TranscriptRow], online: bool) {
    let id = tool_dialog_id();
    let Some(selection) = ctx.data(|data| data.get_temp::<ToolSelection>(id)) else {
        return;
    };
    let Some(tool) = selection.resolve(rows) else {
        ctx.data_mut(|data| data.remove::<ToolSelection>(id));
        return;
    };
    let display = display_rows(rows, false);
    let background = display
        .iter()
        .filter_map(|row| match row {
            DisplayRow::Activity(items) => Some(items),
            _ => None,
        })
        .flatten()
        .find(|item| std::ptr::eq(item.value, tool) && background_shell_started(tool));
    let size = design::wide_dialog_content_size(ctx.content_rect().size());
    let modal = egui::Modal::new(id)
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            let close = design::dialog_header(ui, crate::tr!("Toolcall")).clicked();
            if !online {
                ui.label(crate::tr!("Keine Verbindung zur Factory."));
            }
            ui.separator();
            let scroll_id = ui.make_persistent_id("tool-content");
            let scroll = egui::ScrollArea::vertical()
                .id_salt("tool-content")
                .max_height(ui.available_height())
                .auto_shrink([false, false])
                .animated(false)
                .stick_to_bottom(true);
            // Start at the call's input; stick to the bottom only once the reader gets there.
            let first = ui.data_mut(|data| {
                let first = !data.get_temp::<bool>(scroll_id).unwrap_or_default();
                data.insert_temp(scroll_id, true);
                first
            });
            let scroll = if first {
                scroll.vertical_scroll_offset(0.0).stick_to_bottom(false)
            } else {
                scroll
            };
            let anchor_id = scroll_id.with("anchor");
            let prior = ui.data(|data| data.get_temp::<ToolDetailAnchor>(anchor_id));
            let interacting = ui.input(|input| {
                input.raw_scroll_delta != egui::Vec2::ZERO
                    || input.smooth_scroll_delta != egui::Vec2::ZERO
                    || input.pointer.any_down()
            });
            ui.data_mut(|data| {
                data.insert_temp(
                    id.with("layout"),
                    ToolDetailLayout {
                        prior: (!first && !interacting).then_some(prior).flatten(),
                        ..Default::default()
                    },
                )
            });
            let scroll = egui::Frame::new()
                .fill(Color32::BLACK)
                .show(ui, |ui| {
                    scroll.show_viewport(ui, |ui, viewport| {
                        transcript_style(ui);
                        if selection.index.is_some() {
                            render_tool_row_active(
                                ui,
                                tool,
                                None,
                                Color32::TRANSPARENT,
                                background.is_none() && tool_running(tool),
                            );
                            if let Some(background) = background {
                                tool_detail_section(ui, "background", |ui| {
                                    let status = if background.running() {
                                        "running"
                                    } else {
                                        background.background_result.map_or("", tool_status)
                                    };
                                    let title = tool_heading(
                                        crate::tr!("Background-Task"),
                                        status,
                                        &background_shell_task_id(tool).unwrap_or_default(),
                                    );
                                    activity_block(
                                        ui,
                                        &title,
                                        background.running(),
                                        Color32::TRANSPARENT,
                                        |ui| {
                                            if let Some(result) = background.background_result {
                                                native_activity(
                                                    ui,
                                                    result,
                                                    None,
                                                    Color32::TRANSPARENT,
                                                );
                                            }
                                        },
                                    );
                                });
                            }
                        } else {
                            native_activity(ui, tool, None, Color32::TRANSPARENT);
                        }
                        let delta = ui
                            .data(|data| data.get_temp::<ToolDetailLayout>(id.with("layout")))
                            .map_or(0.0, |layout| layout.delta);
                        if delta.abs() > 0.5 {
                            ui.scroll_with_delta_animation(
                                egui::vec2(0.0, -delta),
                                egui::style::ScrollAnimation::none(),
                            );
                            ctx.request_discard("retain the tool detail section");
                        }
                        viewport.top()
                    })
                })
                .inner;
            #[cfg(test)]
            ui.data_mut(|data| {
                data.insert_temp(
                    id.with("test-scroll"),
                    (scroll.id, scroll.inner_rect, anchor_id),
                )
            });
            ui.data_mut(|data| {
                let layout = data
                    .remove_temp::<ToolDetailLayout>(id.with("layout"))
                    .unwrap_or_default();
                let at_end = scroll.state.offset.y
                    >= (scroll.content_size.y - scroll.inner_rect.height()).max(0.0) - 0.5;
                if at_end {
                    data.remove::<ToolDetailAnchor>(anchor_id);
                } else if layout.delta.abs() <= 0.5 || interacting {
                    if let Some(mut anchor) = layout.next {
                        anchor.y -= scroll.state.offset.y - scroll.inner;
                        data.insert_temp(anchor_id, anchor);
                    }
                }
            });
            if (scroll.state.offset.y - scroll.inner).abs() > 0.5 {
                ctx.request_repaint();
            }
            (close, scroll_id)
        });
    if modal.inner.0 || modal.should_close() {
        ctx.data_mut(|data| {
            data.remove::<ToolSelection>(id);
            data.remove::<bool>(modal.inner.1);
        });
    }
}
