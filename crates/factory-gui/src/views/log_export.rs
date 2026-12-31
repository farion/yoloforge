use super::*;

pub(super) fn log_export_dialog(ctx: &egui::Context, options: &mut Option<bool>) -> Option<bool> {
    let anonymized = options.as_mut()?;
    let viewport = ctx.content_rect();
    let size = design::dialog_content_size(viewport.size());
    let id = egui::Id::new("log-export");
    let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
    let modal = egui::Modal::new(id)
        .area(egui::Modal::default_area(id).constrain_to(viewport.shrink(design::DIALOG_OUTER_GAP)))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(size.x.min(400.0));
            let close = design::dialog_header(ui, crate::tr!("Log exportieren"));
            let body_height = (size.y - ui.min_rect().height() - 82.0).max(24.0);
            egui::ScrollArea::vertical()
                .max_height(body_height)
                .min_scrolled_height(0.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.add(egui::Label::new(crate::tr!("Exportiert die geladenen Einträge der aktuellen Auswahl.")).wrap());
                    let _choice = ui.checkbox(anonymized, crate::tr!("Anonymisieren"))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let (hint, color) = if *anonymized {
                        (crate::tr!("Nur technische Kategorien, ohne Freitext, Namen, IDs oder Zeitstempel."), MUTED)
                    } else {
                        (crate::tr!("Der unveränderte Export kann sensible Daten enthalten."), AMBER)
                    };
                    let _hint = ui.add(egui::Label::new(RichText::new(hint).color(color)).wrap());
                    #[cfg(test)]
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-log-export-options"), (_choice.rect, _hint.rect)));
                });
            ui.separator();
            let (save, cancel) = design::dialog_footer(ui, |ui| {
                let save = design::accent_button(ui, egui::Button::new(crate::tr!("Speichern …")), None, BLUE.gamma_multiply(0.7));
                let cancel = design::button(ui, egui::Button::new(crate::tr!("Abbrechen")), None);
                (save, cancel)
            });
            #[cfg(test)]
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-log-export-actions"), (save.rect, cancel.rect)));
            (save.clicked(), close.clicked() || cancel.clicked())
        });
    #[cfg(test)]
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-log-export-modal"), modal.response.rect));
    let (save, dismiss) = modal.inner;
    if dismiss || modal.should_close() {
        *options = None;
        None
    } else if save {
        options.take()
    } else {
        None
    }
}

pub(super) fn log_source_name(
    runners: &std::collections::BTreeMap<RunnerId, String>,
    source: LogSource,
) -> String {
    match source {
        LogSource::Gui => "GUI".into(),
        LogSource::Factory => "Factory".into(),
        LogSource::Runner(id) => format!(
            "Runner · {}",
            runners.get(&id).cloned().unwrap_or_else(|| id.to_string())
        ),
    }
}

pub(crate) fn log_event_source(event: &FactoryEvent) -> LogSource {
    let payload = &event.payload;
    // Pending/created commands show Factory scheduling, not runner activity.
    if event.kind == "command.updated"
        && matches!(
            payload["state"].as_str(),
            Some("accepted" | "succeeded" | "failed")
        )
    {
        if let Some(id) = payload
            .get("runner_id")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
        {
            return LogSource::Runner(id);
        }
    }
    LogSource::Factory
}

pub(crate) fn log_event_message(event: &FactoryEvent) -> String {
    let payload = &event.payload;
    let description = event.kind.as_str();
    let state = payload["state"].as_str();
    let kind = payload["kind"]
        .as_str()
        .filter(|_| event.kind.starts_with("command."));
    let phase = payload["agent_progress"]["phase"].as_str();
    let detail = state
        .into_iter()
        .chain(kind)
        .chain(phase)
        .collect::<Vec<_>>()
        .join(" · ");
    if detail.is_empty() {
        format!("{description} · {}", event.aggregate_id)
    } else {
        format!("{description} · {detail} · {}", event.aggregate_id)
    }
}
