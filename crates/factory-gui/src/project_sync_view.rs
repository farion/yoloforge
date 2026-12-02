//! Project-scoped synchronization and explicit, recoverable Factory-wins repair.
use crate::{app::{App, BLUE, GREEN, MUTED, RED}, design, model::{Page, server_supports}};
use egui::{Color32, RichText};
use factory_core::*;
use factory_protocol::{project_sync as wire, Snapshot};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status { Failed, Syncing, Current, Offline, Queued, Unknown }

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Failed => crate::tr!("Sync fehlgeschlagen"),
            Self::Syncing => crate::tr!("Sync läuft"),
            Self::Current => crate::tr!("Synchron"),
            Self::Offline => crate::tr!("Offline · Sync nicht bestätigt"),
            Self::Queued => crate::tr!("Reparatur eingereiht"),
            Self::Unknown => crate::tr!("Abgleich ausstehend"),
        }
    }
    fn color(self) -> Color32 {
        match self { Self::Failed => RED, Self::Current => GREEN, Self::Syncing => BLUE, _ => MUTED }
    }
    fn icon(self) -> &'static str {
        use egui_phosphor::regular as icons;
        match self {
            Self::Failed => icons::WARNING, Self::Current => icons::CHECK,
            Self::Syncing => icons::GEAR, Self::Offline => icons::CLOUD_SLASH,
            _ => icons::CLOCK,
        }
    }
}

struct Row {
    id: RunnerId,
    name: String,
    status: Status,
    applied: Option<String>,
    error: Option<String>,
    supported: bool,
    pending: bool,
}

fn rows(app: &App, snapshot: &Snapshot, project: ProjectId) -> Vec<Row> {
    let state = snapshot.project_sync.get(&project);
    let mut result = BTreeMap::new();
    for runner in snapshot.runners.iter().filter(|r| !app.runner_removed(r.id)) {
        let evidence = runner.project_sync_status.get(&project);
        let error = state.and_then(|s| s.blocked.get(&runner.id.to_string())).cloned();
        let pending = state.is_some_and(|s| s.repairs.contains_key(&runner.id.to_string()));
        let status = if error.is_some() || state.is_some_and(|s| !s.conflict.is_empty()) {
            Status::Failed
        } else if !app.online || runner.connection != ConnectionState::Online {
            Status::Offline
        } else if evidence.is_some_and(|s| s.syncing) {
            Status::Syncing
        } else if pending {
            Status::Queued
        } else if evidence.is_some_and(|s| s.confirmed && s.applied.is_some()
            && s.applied.as_ref() == state.and_then(|s| s.head.as_ref())) {
            Status::Current
        } else { Status::Unknown };
        result.insert(runner.id, Row {
            id: runner.id, name: runner.name.clone(), status,
            applied: evidence.and_then(|s| s.applied.clone()), error, pending,
            supported: runner.capabilities.iter().any(|c| c == wire::REPAIR_CAPABILITY),
        });
    }
    // Keep an offline/expired source visible instead of turning its absence green.
    if let Some(state) = state {
        for raw in state.observed.keys().filter_map(|s| s.split_once('/').map(|(r, _)| r))
            .chain(state.blocked.keys().map(String::as_str)).chain(state.repairs.keys().map(String::as_str))
        {
            let Ok(id) = raw.parse::<RunnerId>() else { continue; };
            if app.runner_removed(id) { continue; }
            result.entry(id).or_insert_with(|| Row {
                id, name: format!("Runner {id}"), status: if state.blocked.contains_key(raw) || !state.conflict.is_empty() {
                    Status::Failed
                } else { Status::Offline },
                applied: None, error: state.blocked.get(raw).cloned(),
                supported: true, pending: state.repairs.contains_key(raw),
            });
        }
    }
    let mut result: Vec<_> = result.into_values().collect();
    result.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    result
}

fn summary(app: &App) -> Status {
    let Some((snapshot, project)) = app.snapshot.as_deref().zip(app.settings.project) else { return Status::Unknown; };
    let rows = rows(app, snapshot, project);
    if snapshot.project_sync.get(&project).is_some_and(|s| !s.conflict.is_empty() || !s.blocked.is_empty())
        || rows.iter().any(|r| r.status == Status::Failed) { return Status::Failed; }
    if !app.online { return Status::Offline; }
    if rows.iter().any(|r| r.status == Status::Syncing) { return Status::Syncing; }
    if !rows.is_empty() && rows.iter().all(|r| r.status == Status::Current) { return Status::Current; }
    Status::Unknown
}

pub(crate) fn navigation(ui: &mut egui::Ui, app: &App, selected: bool) -> egui::Response {
    let status = summary(app);
    if status == Status::Syncing {
        design::navigation_row_with_activity(ui, Page::Synchronization.icon(), Page::Synchronization.title(),
            selected, true, status.label())
    } else {
        design::navigation_row_with_status_icon(ui, Page::Synchronization.icon(), Page::Synchronization.title(),
            selected, status.icon(), status.color(), status.label())
    }
}

fn short_commit(oid: Option<&str>) -> String {
    oid.map_or_else(|| crate::tr!("Nicht bestätigt").into(), |oid| {
        if oid.len() > 12 { format!("{}…", &oid[..12]) } else { oid.into() }
    })
}

fn request(app: &mut App, project: ProjectId, revision: u64, runners: Vec<RunnerId>) {
    app.write(crate::tr!("Sync-Reparatur einreihen"), "POST", format!("/v1/projects/{project}/sync-repair"),
        serde_json::json!(wire::Repair { request_id: RequestId::new(), revision, runners }));
}

pub(crate) fn show(ui: &mut egui::Ui, app: &mut App) {
    let Some((snapshot, project)) = app.snapshot.clone().zip(app.settings.project) else {
        ui.label(crate::tr!("Noch keine Sync-Daten vorhanden."));
        return;
    };
    let Some(state) = snapshot.project_sync.get(&project) else {
        ui.label(crate::tr!("Noch keine Sync-Daten vorhanden."));
        return;
    };
    let rows = rows(app, &snapshot, project);
    let target = short_commit(state.head.as_deref());
    ui.label(RichText::new(crate::tr!("Factory-Stand: {commit}", commit = target)).strong())
        .on_hover_text(state.head.as_deref().unwrap_or_default());
    ui.label(crate::tr!("Die Factory ist maßgeblich. Lokale Abweichungen werden vor dem Überschreiben automatisch wiederherstellbar gesichert."));
    let path = format!("/v1/projects/{project}/sync-repair");
    let writing = app.settings.pending.iter().any(|r| r.path == path && r.server == app.server);
    let common_blocker = design::offline(app.online)
        .or((!server_supports(&snapshot, wire::REPAIR_CAPABILITY)).then_some(crate::tr!("Server für sichere Sync-Reparaturen aktualisieren.")))
        .or(design::pending(writing))
        .or((state.head.is_none() && state.conflict.is_empty()).then_some(crate::tr!("Noch kein gespeicherter Projektstand vorhanden.")));
    let targets: Vec<_> = rows.iter().filter(|r| r.status != Status::Current && !r.pending && r.supported).map(|r| r.id).collect();
    let all_blocker = common_blocker
        .or(rows.iter().any(|r| r.status != Status::Current && !r.supported)
            .then_some(crate::tr!("Runner für sichere Sync-Reparaturen aktualisieren.")))
        .or((!rows.is_empty() && rows.iter().all(|r| r.status == Status::Current))
            .then_some(crate::tr!("Alle Runner sind bereits synchron.")))
        .or((targets.is_empty() && state.conflict.is_empty()).then_some(
            crate::tr!("Keine weiteren Syncprobleme behebbar. Ausstehende Reparaturen werden bei Verbindung zum Runner ausgeführt.")));
    let all = design::button(ui, egui::Button::new(crate::tr!("Alle Syncprobleme beheben")), all_blocker);
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-sync-repair-all"), (all.rect, all.enabled())));
    if all.clicked() { request(app, project, state.revision, targets); }
    ui.add_space(12.0);
    if !state.conflict.is_empty() {
        ui.colored_label(RED, crate::tr!("Widersprüchliche Projektstände"));
        ui.label(crate::tr!("„Factory-Stand übernehmen“ löst den Konflikt zugunsten der Factory. Die anderen Commits bleiben gesichert."));
    }
    if rows.is_empty() {
        ui.label(crate::tr!("Noch kein Runner für dieses Projekt bekannt."));
    }
    egui::ScrollArea::vertical().id_salt(("project-sync-runners", project)).show(ui, |ui| {
        for row in rows {
            let width = ui.available_width();
            let response = ui.push_id(row.id, |ui| {
                ui.set_width(width);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                    if row.status == Status::Syncing {
                        let angle = (ui.input(|i| i.time) % 2.4 / 2.4) as f32 * std::f32::consts::TAU;
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                        design::paint_gear(ui, rect.center(), 18.0, BLUE, angle);
                    } else {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, row.status.icon(),
                            egui::FontId::proportional(19.0), row.status.color());
                    }
                    ui.add(egui::Label::new(RichText::new(&row.name).strong()).truncate()).on_hover_text(&row.name);
                });
                ui.colored_label(row.status.color(), row.status.label());
                if let Some(error) = &row.error { ui.label(error); }
                if row.pending {
                    ui.label(crate::tr!("Reparatur gespeichert. Offline-Runner führen sie nach der Wiederverbindung aus."));
                }
                ui.colored_label(MUTED, crate::tr!("Bestätigter Stand: {commit}", commit = short_commit(row.applied.as_deref())))
                    .on_hover_text(row.applied.as_deref().unwrap_or_default());
                if row.status != Status::Current {
                    let blocked = common_blocker
                        .or((!row.supported).then_some(crate::tr!("Runner für sichere Sync-Reparaturen aktualisieren.")))
                        .or(row.pending.then_some(crate::tr!("Für diesen Runner ist bereits eine Reparatur eingereiht.")));
                    let button = design::button(ui, egui::Button::new(crate::tr!("Factory-Stand übernehmen")), blocked);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-repair-runner", row.id)), (button.rect, button.enabled())));
                    if button.clicked() { request(app, project, state.revision, vec![row.id]); }
                }
                ui.add_space(10.0);
            }).response;
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-runner-row", row.id)), response.rect));
            let _ = response;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn fixture() -> App {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        app.settings.page = Page::Synchronization;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.push(wire::REPAIR_CAPABILITY.into());
        s.questions.clear();
        s.project_sync.insert(project, wire::State { head: Some("a".repeat(40)), revision: 7, ..Default::default() });
        s.runners[0].capabilities.push(wire::REPAIR_CAPABILITY.into());
        s.runners[0].project_sync_status.insert(project, wire::ProjectStatus {
            applied: Some("a".repeat(40)), confirmed: true, ..Default::default()
        });
        app
    }

    fn frame(app: &mut App, size: egui::Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
        app.backend.context().clone().run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx))
    }

    #[test]
    fn project_sync_status_requires_receipts_and_prioritizes_errors_over_activity() {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        assert_eq!(summary(&app), Status::Current);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.insert(ProjectId::new(),
            wire::State { conflict: vec!["b".repeat(40)], ..Default::default() });
        assert_eq!(summary(&app), Status::Current, "Other projects must not change this project's menu status");
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap().confirmed = false;
        assert_eq!(summary(&app), Status::Unknown, "A matching observed tip is not a checkout receipt");
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap().syncing = true;
        assert_eq!(summary(&app), Status::Syncing);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "conflict".into());
        assert_eq!(summary(&app), Status::Failed);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().blocked.clear();
        app.online = false;
        assert_eq!(summary(&app), Status::Offline);
    }

    #[test]
    fn sync_view_is_last_project_item_and_repairs_all_in_one_request_without_render_side_effects() {
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
            let mut app = fixture();
            let project = app.settings.project.unwrap();
            let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
            let runner = s.runners[0].id;
            s.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "Lokaler Git-Konflikt".into());
            let mut other = s.runners[0].clone();
            other.id = RunnerId::new();
            other.name = "Ein deutlich längerer Runnername für dieselbe Listenbreite".into();
            other.connection = ConnectionState::Unreachable;
            other.project_sync_status.clear();
            let other_id = other.id;
            s.runners.push(other);
            for _ in 0..3 { frame(&mut app, size, vec![]); }
            assert!(app.settings.pending.is_empty(), "Rendering must not authorize overwrites");
            let ctx = app.backend.context();
            let nav = |page| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", page)))).unwrap();
            assert!(nav(Page::Synchronization).top() > nav(Page::ProjectActivity).bottom());
            let bounds = |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-runner-row", id)))).unwrap();
            assert!((bounds(runner).width() - bounds(other_id).width()).abs() < 1.0);
            let (button, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-sync-repair-all"))).unwrap();
            assert!(enabled && egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(button));
            frame(&mut app, size, crate::tests::click_events(button.center()));
            let [write] = app.settings.pending.as_slice() else { panic!("Expected exactly one repair request"); };
            assert_eq!(write.path, format!("/v1/projects/{project}/sync-repair"));
            assert_eq!(write.body["revision"], 7);
            let ids: Vec<RunnerId> = serde_json::from_value(write.body["runners"].clone()).unwrap();
            assert!(ids.contains(&runner) && ids.contains(&other_id));
            frame(&mut app, size, crate::tests::click_events(button.center()));
            assert_eq!(app.settings.pending.len(), 1, "Do not duplicate an in-flight bulk repair");
        }
    }

    #[test]
    fn single_runner_action_is_scoped_and_sync_view_requires_factory_connection() {
        let size = egui::vec2(1100.0, 760.0);
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner = s.runners[0].id;
        s.project_sync.get_mut(&project).unwrap().conflict = vec!["b".repeat(40), "c".repeat(40)];
        for _ in 0..3 { frame(&mut app, size, vec![]); }
        let (button, enabled) = app.backend.context().data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-sync-repair-runner", runner)))).unwrap();
        assert!(enabled);
        frame(&mut app, size, crate::tests::click_events(button.center()));
        assert_eq!(app.settings.pending[0].body["runners"], serde_json::json!([runner]));
        app.backend.emit_for_test(crate::backend::Event::Snapshot(Err("network gone".into())));
        app.receive();
        assert!(!app.online);
        assert_eq!(app.page(), Page::Tasks);
        frame(&mut app, size, vec![]);
        assert!(app.snapshot.as_ref().unwrap().project_sync.contains_key(&project));

        app.online = true;
        for _ in 0..3 { frame(&mut app, size, vec![]); }
        let nav: egui::Rect = app.backend.context().data(|d| d.get_temp(
            egui::Id::new(("test-project-navigation", Page::Synchronization)))).unwrap();
        frame(&mut app, size, crate::tests::click_events(nav.center()));
        assert_eq!(app.page(), Page::Synchronization);
    }

    #[test]
    fn old_runners_explain_disabled_repairs_without_sending_unsafe_fallbacks() {
        let size = egui::vec2(1100.0, 760.0);
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner = s.runners[0].id;
        s.runners[0].capabilities.clear();
        s.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "conflict".into());
        for _ in 0..3 { frame(&mut app, size, vec![]); }
        let ctx = app.backend.context().clone();
        let (button, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-sync-repair-runner", runner)))).unwrap();
        assert!(!enabled);
        crate::tests::assert_hover_tooltip(&ctx, button.center(),
            crate::tr!("Runner für sichere Sync-Reparaturen aktualisieren."),
            |events| frame(&mut app, size, events));
        frame(&mut app, size, crate::tests::click_events(button.center()));
        assert!(app.settings.pending.is_empty());
    }

    #[test]
    fn menu_uses_warning_check_and_rotating_gear_for_the_actual_project_status() {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let ctx = app.backend.context().clone();
        let draw = |app: &App, time| ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| { navigation(ui, app, false); });
        });
        let contains = |output: &egui::FullOutput, icon: &str, color| output.shapes.iter().any(|s|
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == icon && t.fallback_color == color));
        assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CHECK, GREEN));
        let evidence = Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap();
        evidence.confirmed = false;
        evidence.syncing = true;
        let first = draw(&app, 0.0);
        let second = draw(&app, 0.6);
        assert_ne!(format!("{:?}", first.shapes), format!("{:?}", second.shapes), "The gear must rotate during activity");
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "conflict".into());
        assert!(contains(&draw(&app, 0.6), egui_phosphor::regular::WARNING, RED));
    }
}
