use super::*;

pub(super) fn native_activity(
    ui: &mut egui::Ui,
    value: &Value,
    source: Option<ToolSelection>,
    fill: Color32,
) {
    native_activity_with_execution(ui, value, source, fill, tool_running(value));
}

pub(super) fn native_activity_with_execution(
    ui: &mut egui::Ui,
    value: &Value,
    source: Option<ToolSelection>,
    fill: Color32,
    active: bool,
) {
    let role = value["type"].as_str().or(value["role"].as_str());
    let result = (role == Some("synthetic"))
        .then(|| background_shell_result(value))
        .flatten();
    let (title, output) = if let Some((command, output)) = result {
        (format!("$ {command}"), Some(output))
    } else if role == Some("shell") {
        let command = value["command"].as_str().unwrap_or_default();
        (format!("$ {command}"), value["output"]["output"].as_str())
    } else {
        let title = value["name"]
            .as_str()
            .or(value["description"].as_str())
            .or_else(|| {
                value["text"]
                    .as_str()?
                    .lines()
                    .find(|line| !line.trim().is_empty())
            })
            .unwrap_or(crate::tr!("Anweisung"));
        (title.to_owned(), value["text"].as_str())
    };
    if let Some(source) = source {
        if role == Some("shell") || result.is_some() {
            compact_activity_row(
                ui,
                "shell",
                title.strip_prefix("$ ").unwrap_or(&title),
                tool_status(value),
                source,
                active,
                result.is_some(),
            );
        } else {
            compact_activity_row(ui, &title, "", "completed", source, active, false);
        }
        return;
    }
    let mut budget = ToolPreview::new(source.is_some());
    let visible_title = budget.take(&title).unwrap_or("");
    let block = activity_block(
        ui,
        visible_title,
        role == Some("shell") && active,
        fill,
        |ui| {
            if value["output"]["truncated"] == true {
                ui.colored_label(AMBER, crate::tr!("Die erfasste Toolausgabe ist gekürzt; nicht als vollständigen Stand behandeln."));
            }
            if let Some(output) = output.and_then(|text| budget.take(text)) {
                let height = line_height(ui);
                ui.add_space(height);
                if !native_blocks::source(ui, output, None) {
                    read_activity_output(ui, output, role == Some("shell") || result.is_some());
                }
            }
        },
    );
    tool_details_link(ui, budget.cut, source);
    copy_block(ui, &block, || {
        match output.filter(|text| !text.is_empty()) {
            Some(output) => format!("{title}\n\n{output}"),
            None => title,
        }
    });
}

pub(crate) fn intent_log_step(
    ui: &mut egui::Ui,
    entry: &factory_protocol::TaskHistoryEntry,
) -> bool {
    let title = entry.message.clone();
    if let Some(details) = entry
        .log
        .as_deref()
        .filter(|log| !log.trim().is_empty() && log.trim() != entry.message.trim())
    {
        return factory_step(ui, ("intent-log", entry.sequence), &title, details);
    }
    factory_action(ui, &title, None);
    false
}

pub(crate) fn factory_step(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    title: &str,
    details: &str,
) -> bool {
    factory_step_log(ui, key, title, details, None::<fn(&egui::Ui)>)
}

pub(crate) fn factory_step_log(
    ui: &mut egui::Ui,
    key: impl std::hash::Hash,
    title: &str,
    details: &str,
    fetch_full: Option<impl FnOnce(&egui::Ui)>,
) -> bool {
    let remote = fetch_full.is_some();
    let block = egui::Frame::new()
        .fill(TOOL_BACKGROUND)
        .inner_margin(egui::Margin::symmetric(12, 4))
        .show(ui, |ui| {
            let id = egui::Id::new(("factory-step", &key));
            let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
            ui.horizontal_top(|ui| {
                ui.colored_label(MUTED, egui_phosphor::regular::FACTORY)
                    .on_hover_text("Factory");
                // Header and expanded log share the column after the Factory icon.
                ui.vertical(|ui| {
                    let response = task_header(ui, title, "", MUTED, open);
                    if response.clicked() {
                        open = !open;
                        ui.data_mut(|d| d.insert_temp(id, open));
                    }
                    if open {
                        task_body(ui, false, |ui| {
                            let mut preview = ToolPreview::new(true);
                            if let Some(text) = preview.take(details) {
                                ui.add(egui::Label::new(RichText::new(text).monospace()).wrap());
                            }
                            if preview.cut || fetch_full.is_some() {
                                let link = ui.link(crate::tr!("… Vollständiges Log anzeigen"));
                                #[cfg(test)]
                                ui.data_mut(|d| {
                                    d.insert_temp(
                                        egui::Id::new("test-factory-full-log-link"),
                                        link.rect,
                                    )
                                });
                                if link.clicked() {
                                    if let Some(fetch) = fetch_full {
                                        fetch(ui);
                                    } else {
                                        open_factory_log_dialog(
                                            ui.ctx(),
                                            title.to_owned(),
                                            details.to_owned(),
                                        );
                                    }
                                }
                            }
                        });
                    }
                    response
                })
                .inner
            })
            .inner
        });
    copy_block(ui, &block.response, || {
        format!("{title}\n{details}{}", if remote { "\n…" } else { "" })
    });
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(egui::Id::new("test-factory-step-header"), block.inner.rect);
        d.insert_temp(
            egui::Id::new("test-factory-step-block"),
            block.response.rect,
        );
    });
    block.inner.clicked()
}

pub(super) fn transcript_dialog_id() -> egui::Id {
    egui::Id::new("transcript-details")
}

pub(crate) fn open_factory_log_dialog(ctx: &egui::Context, title: String, log: String) {
    open_transcript_dialog(ctx, crate::tr!("Factory-Log"), title, log);
}

pub(super) fn open_transcript_dialog(
    ctx: &egui::Context,
    header: &'static str,
    title: String,
    text: String,
) {
    ctx.data_mut(|d| d.insert_temp(transcript_dialog_id(), (header, title, text)));
}

pub(crate) fn show_transcript_dialog(ctx: &egui::Context) {
    let id = transcript_dialog_id();
    let Some((header, title, log)) = ctx.data(|d| d.get_temp::<(&'static str, String, String)>(id))
    else {
        return;
    };
    let size = design::wide_dialog_content_size(ctx.content_rect().size());
    let modal = egui::Modal::new(id)
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            let close = design::dialog_header(ui, header).clicked();
            ui.separator();
            let scroll = egui::Frame::new()
                .fill(Color32::BLACK)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(ui.available_height())
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            transcript_style(ui);
                            egui::Frame::new().inner_margin(10).show(ui, |ui| {
                                ui.label(RichText::new(title).monospace().strong());
                                ui.add(
                                    egui::Label::new(RichText::new(log).monospace())
                                        .wrap()
                                        .selectable(true),
                                );
                            });
                        })
                })
                .inner;
            (close, scroll.id)
        });
    if modal.inner.0 || modal.should_close() {
        ctx.data_mut(|d| d.remove::<(&'static str, String, String)>(id));
        egui::scroll_area::State::default().store(ctx, modal.inner.1);
    }
}

pub(super) fn activity_block(
    ui: &mut egui::Ui,
    title: &str,
    active: bool,
    fill: Color32,
    contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    transcript_block(ui, fill, |ui| {
        ui.visuals_mut().override_text_color = Some(TOOL_OUTPUT);
        activity_prefix(ui, active, |ui| {
            ui.add(egui::Label::new(RichText::new(title).monospace().color(TOOL_CALL)).wrap())
        });
        contents(ui);
    })
}

pub(super) fn transcript_block(
    ui: &mut egui::Ui,
    fill: Color32,
    contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let width = ui.available_width();
    egui::Frame::new()
        .fill(fill)
        .corner_radius(0)
        .inner_margin(egui::Margin::symmetric(16, 0))
        .show(ui, |ui| {
            ui.set_min_width((width - 32.0).max(1.0));
            let height = line_height(ui);
            ui.add_space(height);
            contents(ui);
            ui.add_space(height);
        })
        .response
}
