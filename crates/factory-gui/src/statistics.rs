use crate::{app::App, design};
use factory_core::statistics::{Statistics, StatisticRow};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target { pub kind: &'static str, pub id: String }
impl Target {
    pub fn path(&self) -> String {
        format!("/v1/{}/{}/statistics",if self.kind=="intent" {"tickets"} else {"directs"},self.id)
    }
}
#[derive(Default)]
pub(crate) struct State {
    target: Option<Target>,
    result: Option<Result<Statistics,String>>,
    pending: bool,
    dirty: bool,
    request: factory_core::RequestId,
}
pub(crate) fn open(app: &mut App, target: Target) {
    app.statistics = State {target:Some(target.clone()),pending:true,..Default::default()};
    app.backend.statistics(target,app.statistics.request);
}
pub(crate) fn changed(app: &mut App, id: &str) {
    let Some(target) = app.statistics.target.clone().filter(|t|id.is_empty() || t.id==id) else {return;};
    // A reconnected backend may have cancelled the old generation's read.
    // Waiting for that old reply would leave the dialog loading indefinitely.
    if id.is_empty() {app.statistics.pending=false;app.statistics.dirty=false;}
    if app.statistics.pending { app.statistics.dirty=true; }
    else {
        app.statistics.pending=true;
        app.statistics.request=factory_core::RequestId::new();
        app.backend.statistics(target,app.statistics.request);
    }
}
pub(crate) fn receive(app: &mut App, target: Target, request:factory_core::RequestId,result: Result<Statistics,String>) {
    if app.statistics.target.as_ref()!=Some(&target) || request!=app.statistics.request {return;}
    app.statistics.pending=false;
    app.statistics.result=Some(result);
    if std::mem::take(&mut app.statistics.dirty) { changed(app,&target.id); }
}

fn label(metric: &str) -> &str {
    match metric {
        "total"=>crate::tr!("Gesamt"),
        "input"=>crate::tr!("Input"),
        "output"=>crate::tr!("Output"),
        "reasoning"=>crate::tr!("Reasoning"),
        "cache_read"=>crate::tr!("Cache gelesen"),
        "cache_write"=>crate::tr!("Cache geschrieben"),
        "executions"=>crate::tr!("Ausführungen"),
        "implementation_rounds"=>crate::tr!("Implementierungsrunden"),
        "review_steps"=>crate::tr!("Reviewschritte"),
        "user_prompts"=>crate::tr!("Nutzerprompts"),
        "factory_prompts"=>crate::tr!("Factory-Prompts"),
        "calls"=>crate::tr!("Tool-Aufrufe"),
        "succeeded"=>crate::tr!("Erfolgreich"),
        "failed"=>crate::tr!("Fehler"),
        "cancelled"|"aborted"=>crate::tr!("Abgebrochen"),
        "retries"=>crate::tr!("Wiederholungen"),
        "active_elapsed_ms"=>crate::tr!("Aktive Agentenzeit (verstrichen, ms)"),
        "llm_sum_ms"=>crate::tr!("LLM-Anfragedauer (Summe, ms)"),
        "llm_elapsed_ms"=>crate::tr!("LLM-Anfragedauer (verstrichen, ms)"),
        "tool_sum_ms"=>crate::tr!("Tool-Ausführungsdauer (Summe, ms)"),
        "tool_elapsed_ms"=>crate::tr!("Tool-Ausführungsdauer (verstrichen, ms)"),
        "user_wait_ms"=>crate::tr!("Warten auf Nutzer (ms)"),
        "infrastructure_wait_ms"=>crate::tr!("Warten auf Infrastruktur (ms)"),
        "reported_usd"=>crate::tr!("Gemeldete Kosten (USD)"),
        "accepted"=>crate::tr!("Akzeptiert"),
        "rework_required"=>crate::tr!("Nacharbeit erforderlich"),
        "completed"=>crate::tr!("Abgeschlossen"),
        "net_added"=>crate::tr!("Netto hinzugefügte Zeilen"),
        "net_removed"=>crate::tr!("Netto entfernte Zeilen"),
        "net_files"=>crate::tr!("Netto betroffene Dateien"),
        "volume_added"=>crate::tr!("Bearbeitungsvolumen: hinzugefügte Zeilen"),
        "volume_removed"=>crate::tr!("Bearbeitungsvolumen: entfernte Zeilen"),
        "volume_files"=>crate::tr!("Bearbeitungsvolumen: betroffene Dateien"),
        "messages_missing_tokens"=>crate::tr!("Nachrichten ohne Tokenmessung"),
        "messages_missing_cost"=>crate::tr!("Nachrichten ohne Kostenmeldung"),
        "tools_missing_duration"=>crate::tr!("Tools ohne Dauermessung"),
        "tools_without_file_measurements"=>crate::tr!("Tools ohne vollständige Dateiänderungsdaten"),
        "files_without_contiguous_baseline"=>crate::tr!("Dateien mit unterbrochener Änderungsfolge"),
        "retry_required"=>crate::tr!("Erneuter Review erforderlich"),
        "activity_missing_terminal"=>crate::tr!("Aktivintervalle ohne Abschlussereignis"),
        _=>metric,
    }
}
fn row(ui: &mut egui::Ui, metric: &str, value: Option<&str>) {
    // Scroll content has unbounded height: vertically centering a horizontal
    // value layout there would place the value outside the visible dialog.
    ui.columns(2, |columns| {
        columns[0].add(egui::Label::new(label(metric)).wrap());
        columns[1].with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
            ui.add(egui::Label::new(value.unwrap_or_else(||crate::tr!("Nicht erfasst"))).wrap());
        });
    });
}
pub(crate) fn show(ctx: &egui::Context, app: &mut App) {
    if app.statistics.target.is_none() {return;}
    let size=design::dialog_content_size(ctx.content_rect().size());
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
    ctx.data_mut(|d|d.insert_temp(egui::Id::new("test-statistics-dialog"),modal.response.rect));
    if modal.inner || modal.should_close() {app.statistics=State::default();}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn statistics_initial_read_uses_rows_skeleton_and_failure_removes_it() {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        app.statistics = State { target: Some(Target { kind: "intent", id: "scope".into() }),
            ..Default::default() };
        let draw = |app: &mut App| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 720.0))),
            ..Default::default()
        }, |ctx| show(ctx, app));
        let bars = |output: &egui::FullOutput| output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::Shape::Rect(rect) if rect.rect.height() == 10.0)).count();
        // Modal sizing has an invisible first measuring pass.
        draw(&mut app);
        assert!(bars(&draw(&mut app)) >= 4);
        app.statistics.result = Some(Err("HTTP 503".into()));
        assert_eq!(bars(&draw(&mut app)), 0);
    }

    #[test]
    fn statistics_grows_after_loading_and_uses_available_window_height() {
        let mut app=crate::tests::fixture();
        let ctx=app.backend.context().clone();
        app.statistics=State {target:Some(Target {kind:"intent",id:"scope".into()}),
            ..Default::default()};
        let frame=|app:&mut App,size| {
            let _=ctx.run(egui::RawInput {
                screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                ..Default::default()
            },|ctx|show(ctx,app));
            ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-statistics-dialog"))).unwrap()
        };
        let large=egui::vec2(1400.0,1000.0);
        for _ in 0..3 {frame(&mut app,large);}
        let loading=frame(&mut app,large);
        app.statistics.result=Some(Ok(Statistics::default()));
        for size in [large,egui::vec2(460.0,720.0),large] {
            for _ in 0..4 {
                let rect=frame(&mut app,size);
                assert!(rect.height()>loading.height()+200.0,
                    "results must grow beyond the loading dialog: {rect:?}, loading {loading:?}");
                assert!(rect.height()>size.y*0.5,"statistics must use available height: {rect:?}");
                assert!(rect.height()<=size.y-60.0 && rect.width()<=size.x-60.0,
                    "dialog must retain window margins: {rect:?} in {size:?}");
            }
        }
    }

    #[test]
    fn metric_rows_have_finite_compact_height_and_visible_wrapped_values() {
        for width in [260.0,720.0] {
            for value in [None,Some("123456"),Some("1234567890".repeat(12)).as_deref()] {
                let ctx=egui::Context::default();
                let output=ctx.run(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width+16.0,600.0))),
                    ..Default::default()
                },|ctx| {
                    egui::CentralPanel::default().show(ctx,|ui| {
                        ui.set_width(width);
                        egui::ScrollArea::vertical().show(ui,|ui| {
                            let top=ui.cursor().top();
                            row(ui,"active_elapsed_ms",value);
                            let height=ui.cursor().top()-top;
                            assert!(height.is_finite() && height<200.0,"row height: {height}");
                        });
                    });
                });
                let value=value.unwrap_or_else(||crate::tr!("Nicht erfasst"));
                let text=output.shapes.iter().find_map(|s|match &s.shape {
                    egui::epaint::Shape::Text(text) if text.galley.text()==value=>Some(text),
                    _=>None,
                }).expect("metric value must be painted in the scroll viewport");
                assert!(text.pos.y.is_finite() && text.pos.y<200.0,"value at {:?}",text.pos);
                assert!(text.galley.size().x<=width/2.0,
                    "value width {} must fit in a column of a {width}-point row",text.galley.size().x);
            }
        }
    }

    #[test]
    fn section_details_expand_independently() {
        let mut app=crate::tests::fixture();
        let ctx=app.backend.context().clone();
        app.statistics=State {target:Some(Target {kind:"intent",id:"scope".into()}),
            result:Some(Ok(Statistics::default())),..Default::default()};
        let frame=|app:&mut App,events|ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.0,1200.0))),
            events,..Default::default()
        },|ctx|show(ctx,app));
        let details=|section|ctx.data(|d|d.get_temp::<(egui::Rect,bool)>(
            egui::Id::new(("test-statistics-details",section)))).unwrap();
        for _ in 0..3 {let _=frame(&mut app,vec![]);}
        let tokens=details("tokens").0;
        let workflow=details("workflow").0;
        assert!(tokens.bottom()<workflow.top());
        let _=frame(&mut app,crate::tests::click_events(tokens.center()));
        for _ in 0..3 {let _=frame(&mut app,vec![]);}
        assert!(details("tokens").1,"clicked details must expand");
        for section in ["workflow","files","tools","time","cost","reviews","coverage"] {
            assert!(!details(section).1,"{section} must remain collapsed");
        }
    }

    #[test]
    fn statistics_targets_are_scoped_reads() {
        assert_eq!(Target {kind:"intent",id:"a".into()}.path(),"/v1/tickets/a/statistics");
        assert_eq!(Target {kind:"chat",id:"b".into()}.path(),"/v1/directs/b/statistics");
    }
    #[test]
    fn closed_dialogs_ignore_events_and_old_reads_cannot_replace_a_reopened_dialog() {
        let mut app=crate::tests::fixture();
        changed(&mut app,"a");
        assert!(!app.statistics.pending);
        let target=Target {kind:"intent",id:"a".into()};
        open(&mut app,target.clone());
        let old=app.statistics.request;
        open(&mut app,target.clone());
        receive(&mut app,target,old,Ok(Statistics::default()));
        assert!(app.statistics.pending);
        assert!(app.statistics.result.is_none());
        let before_reconnect=app.statistics.request;
        changed(&mut app,"");
        assert_ne!(app.statistics.request,before_reconnect);
        assert!(app.statistics.pending);
        assert!(!app.statistics.dirty);
    }
    #[test]
    fn statistics_dialogs_fit_both_sizes_and_closing_keeps_the_conversation() {
        for kind in ["intent","chat"] {
            for size in [egui::vec2(460.0,720.0),egui::vec2(1400.0,1000.0)] {
                let mut app=crate::tests::fixture();
                let ctx=app.backend.context().clone();
                let tabs=app.tabs.len();
                app.statistics=State {target:Some(Target {kind,id:"scope".into()}),
                    result:Some(Ok(Statistics {version:1,file_types_version:1,updated_unix_ms:Some(1),
                        rows:vec![StatisticRow {section:"tokens".into(),metric:"total".into(),dimension:"".into(),value:Some("0".into())}]})),
                    ..Default::default()};
                let frame=|app:&mut App,events|ctx.run(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),events,..Default::default()
                },|ctx|show(ctx,app));
                for _ in 0..3 {let _=frame(&mut app,vec![]);}
                let rect=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-statistics-dialog"))).unwrap();
                assert!(rect.width()<=size.x-60.0 && rect.height()<=size.y-60.0,"{kind}: {rect:?} in {size:?}");
                let close=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-statistics-close"))).unwrap();
                let _=frame(&mut app,crate::tests::click_events(close.center()));
                assert!(app.statistics.target.is_none());
                assert_eq!(app.tabs.len(),tabs);
            }
        }
    }
}
fn dimension(value:&str)->String {
    if let Ok((role,provider,model))=serde_json::from_str::<(String,String,String)>(value) {
        return format!("{role} · {model} / {provider}");
    }
    match value {
        "shell"=>crate::tr!("Shell").into(),
        "read_search"=>crate::tr!("Lesen/Suchen").into(),
        "write_edit"=>crate::tr!("Schreiben/Editieren").into(),
        "other"=>crate::tr!("Weitere Tools").into(),
        "binary"=>crate::tr!("Binärdateien").into(),
        "extensionless"=>crate::tr!("Endungslose Dateien").into(),
        _=>value.into(),
    }
}
