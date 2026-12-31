use crate::{app::App, design};
use factory_core::statistics::{StatisticRow, Statistics};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub kind: &'static str,
    pub id: String,
}
impl Target {
    pub fn path(&self) -> String {
        format!(
            "/v1/{}/{}/statistics",
            if self.kind == "intent" {
                "tickets"
            } else {
                "directs"
            },
            self.id
        )
    }
}
#[derive(Default)]
pub(crate) struct State {
    target: Option<Target>,
    result: Option<Result<Statistics, String>>,
    pending: bool,
    dirty: bool,
    request: factory_core::RequestId,
}
pub(crate) fn open(app: &mut App, target: Target) {
    app.statistics = State {
        target: Some(target.clone()),
        pending: true,
        ..Default::default()
    };
    app.backend.statistics(target, app.statistics.request);
}
pub(crate) fn changed(app: &mut App, id: &str) {
    let Some(target) = app
        .statistics
        .target
        .clone()
        .filter(|t| id.is_empty() || t.id == id)
    else {
        return;
    };
    // A reconnected backend may have cancelled the old generation's read.
    // Waiting for that old reply would leave the dialog loading indefinitely.
    if id.is_empty() {
        app.statistics.pending = false;
        app.statistics.dirty = false;
    }
    if app.statistics.pending {
        app.statistics.dirty = true;
    } else {
        app.statistics.pending = true;
        app.statistics.request = factory_core::RequestId::new();
        app.backend.statistics(target, app.statistics.request);
    }
}
pub(crate) fn receive(
    app: &mut App,
    target: Target,
    request: factory_core::RequestId,
    result: Result<Statistics, String>,
) {
    if app.statistics.target.as_ref() != Some(&target) || request != app.statistics.request {
        return;
    }
    app.statistics.pending = false;
    app.statistics.result = Some(result);
    if std::mem::take(&mut app.statistics.dirty) {
        changed(app, &target.id);
    }
}

fn label(metric: &str) -> &str {
    match metric {
        "total" => crate::tr!("Gesamt"),
        "input" => crate::tr!("Input"),
        "output" => crate::tr!("Output"),
        "reasoning" => crate::tr!("Reasoning"),
        "cache_read" => crate::tr!("Cache gelesen"),
        "cache_write" => crate::tr!("Cache geschrieben"),
        "executions" => crate::tr!("Ausführungen"),
        "implementation_rounds" => crate::tr!("Implementierungsrunden"),
        "review_steps" => crate::tr!("Reviewschritte"),
        "user_prompts" => crate::tr!("Nutzerprompts"),
        "factory_prompts" => crate::tr!("Factory-Prompts"),
        "calls" => crate::tr!("Tool-Aufrufe"),
        "succeeded" => crate::tr!("Erfolgreich"),
        "failed" => crate::tr!("Fehler"),
        "cancelled" | "aborted" => crate::tr!("Abgebrochen"),
        "retries" => crate::tr!("Wiederholungen"),
        "active_elapsed_ms" => crate::tr!("Aktive Agentenzeit (verstrichen, ms)"),
        "llm_sum_ms" => crate::tr!("LLM-Anfragedauer (Summe, ms)"),
        "llm_elapsed_ms" => crate::tr!("LLM-Anfragedauer (verstrichen, ms)"),
        "tool_sum_ms" => crate::tr!("Tool-Ausführungsdauer (Summe, ms)"),
        "tool_elapsed_ms" => crate::tr!("Tool-Ausführungsdauer (verstrichen, ms)"),
        "user_wait_ms" => crate::tr!("Warten auf Nutzer (ms)"),
        "infrastructure_wait_ms" => crate::tr!("Warten auf Infrastruktur (ms)"),
        "reported_usd" => crate::tr!("Gemeldete Kosten (USD)"),
        "accepted" => crate::tr!("Akzeptiert"),
        "rework_required" => crate::tr!("Nacharbeit erforderlich"),
        "completed" => crate::tr!("Abgeschlossen"),
        "net_added" => crate::tr!("Netto hinzugefügte Zeilen"),
        "net_removed" => crate::tr!("Netto entfernte Zeilen"),
        "net_files" => crate::tr!("Netto betroffene Dateien"),
        "volume_added" => crate::tr!("Bearbeitungsvolumen: hinzugefügte Zeilen"),
        "volume_removed" => crate::tr!("Bearbeitungsvolumen: entfernte Zeilen"),
        "volume_files" => crate::tr!("Bearbeitungsvolumen: betroffene Dateien"),
        "messages_missing_tokens" => crate::tr!("Nachrichten ohne Tokenmessung"),
        "messages_missing_cost" => crate::tr!("Nachrichten ohne Kostenmeldung"),
        "tools_missing_duration" => crate::tr!("Tools ohne Dauermessung"),
        "tools_without_file_measurements" => {
            crate::tr!("Tools ohne vollständige Dateiänderungsdaten")
        }
        "files_without_contiguous_baseline" => {
            crate::tr!("Dateien mit unterbrochener Änderungsfolge")
        }
        "retry_required" => crate::tr!("Erneuter Review erforderlich"),
        "activity_missing_terminal" => crate::tr!("Aktivintervalle ohne Abschlussereignis"),
        _ => metric,
    }
}
fn row(ui: &mut egui::Ui, metric: &str, value: Option<&str>) {
    // Scroll content has unbounded height: vertically centering a horizontal
    // value layout there would place the value outside the visible dialog.
    ui.columns(2, |columns| {
        columns[0].add(egui::Label::new(label(metric)).wrap());
        columns[1].with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
            ui.add(egui::Label::new(value.unwrap_or_else(|| crate::tr!("Nicht erfasst"))).wrap());
        });
    });
}
pub(crate) fn show(ctx: &egui::Context, app: &mut App) {
    if app.statistics.target.is_none() {
        return;
    }
    let size = design::dialog_content_size(ctx.content_rect().size());
    let modal=egui::Modal::new(egui::Id::new("execution-statistics"))
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx,|ui| {
            ui.set_width(size.x.min(720.0));
            // An auto-sized modal remembers its previous height (including the
            // small loading state). Reset the content limit so the scroll area
            // can grow when results arrive and when the window gets larger.
            ui.set_max_height(size.y);
            let close_button=design::dialog_header(ui,crate::tr!("Statistik"));
            #[cfg(test)]
            ctx.data_mut(|d|d.insert_temp(egui::Id::new("test-statistics-close"),close_button.rect));
            let close=close_button.clicked();
            egui::ScrollArea::vertical().max_height(ui.available_height()).show(ui,|ui| {
                match &app.statistics.result {
                    None=>{crate::skeleton::show(ui, crate::skeleton::Kind::Rows);},
                    Some(Err(error))=>{ui.colored_label(crate::app::RED,error);},
                    Some(Ok(statistics))=>{
                        ui.label(crate::tr!("Nur gemessene Werte. Fehlende Messwerte sind keine Nullwerte."));
                        ui.label(crate::tr!("Beobachtete Anfragedauer ist keine Modellrechenzeit. Gemeldete Kosten sind keine Rechnung."));
                        for (section,title,primary) in [
                            ("tokens",crate::tr!("Tokens"),"total"),
                            ("workflow",crate::tr!("Ablauf"),"executions"),
                            ("files",crate::tr!("Dateiänderungen"),"net_files"),
                            ("tools",crate::tr!("Werkzeuge"),"calls"),
                            ("time",crate::tr!("Zeit"),"active_elapsed_ms"),
                            ("cost",crate::tr!("Kosten"),"reported_usd"),
                            ("reviews",crate::tr!("Review-Ergebnisse"),"accepted"),
                            ("coverage",crate::tr!("Messabdeckung"),"messages_missing_tokens"),
                        ] {
                            ui.separator();
                            ui.strong(title);
                            let rows: Vec<&StatisticRow> = statistics.rows.iter().filter(|r|r.section==section).collect();
                            row(ui,primary,rows.iter().find(|r|r.metric==primary && r.dimension.is_empty())
                                .and_then(|r|r.value.as_deref()));
                            let details=egui::CollapsingHeader::new(crate::tr!("Details")).id_salt(section).show(ui,|ui| {
                                for (_,metric) in factory_core::statistics::STATISTIC_METRICS.iter()
                                    .filter(|(s,m)|*s==section&&*m!=primary) {
                                    row(ui,metric,rows.iter().find(|r|r.metric==*metric&&r.dimension.is_empty())
                                        .and_then(|r|r.value.as_deref()));
                                }
                                for r in &rows {
                                    if r.dimension.is_empty() {continue;}
                                    ui.label(dimension(&r.dimension));
                                    row(ui,&r.metric,r.value.as_deref());
                                }
                            });
                            #[cfg(test)]
                            ctx.data_mut(|d|d.insert_temp(egui::Id::new(("test-statistics-details",section)),
                                (details.header_response.rect,details.body_response.is_some())));
                            #[cfg(not(test))]
                            let _=details;
                        }
                    }
                }
            });
            close
        });
    #[cfg(test)]
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-statistics-dialog"), modal.response.rect));
    if modal.inner || modal.should_close() {
        app.statistics = State::default();
    }
}

#[cfg(test)]
#[path = "../tests/unit/statistics/tests.rs"]
mod tests;
fn dimension(value: &str) -> String {
    if let Ok((role, provider, model)) = serde_json::from_str::<(String, String, String)>(value) {
        return format!("{role} · {model} / {provider}");
    }
    match value {
        "shell" => crate::tr!("Shell").into(),
        "read_search" => crate::tr!("Lesen/Suchen").into(),
        "write_edit" => crate::tr!("Schreiben/Editieren").into(),
        "other" => crate::tr!("Weitere Tools").into(),
        "binary" => crate::tr!("Binärdateien").into(),
        "extensionless" => crate::tr!("Endungslose Dateien").into(),
        _ => value.into(),
    }
}
