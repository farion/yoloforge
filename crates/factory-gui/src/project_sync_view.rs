//! Project-scoped synchronization and explicit, recoverable Factory-wins repair.
use crate::{app::{App, ToastKind, BLUE, GREEN, MUTED, RED}, backend::Failure, design, model::{Page, server_supports}, persistence::PendingWrite};
use egui::{Color32, RichText};
use factory_core::*;
use factory_protocol::{project_sync as wire, Snapshot};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Details {
    pub project: Option<ProjectId>,
    generation: u64,
    request: u64,
    head: Option<String>,
    pub page: Option<wire::IntegrationPage>,
    pub loading: bool,
    pub writing: bool,
    pub refresh: bool,
}

impl Details {
    pub fn matches(&self, project: ProjectId, request: u64) -> bool {
        self.project == Some(project) && self.request == request
    }
}

fn request_details(app: &mut App, project: ProjectId, before: Option<u64>) {
    let details = &mut app.sync_details;
    details.request = details.request.wrapping_add(1);
    details.loading = true;
    app.backend.integrations(project, details.request, before);
}

#[derive(Default)]
pub(crate) struct PersonalDetails {
    generation: u64,
    scope: Option<(ProjectId, Option<String>)>,
    folders: Vec<(RunnerId, String)>,
    copies: Vec<crate::personal_checkout::Copy>,
    request: Option<u64>,
    in_flight: Option<u64>,
    checked: Option<Instant>,
    failed: bool,
    pub(crate) reveal: bool,
}

impl PersonalDetails {
    pub(crate) fn invalidate(&mut self) {
        self.request = None;
        self.checked = None;
        self.copies.clear();
        self.failed = false;
    }
}

pub(crate) fn refresh_personal(ctx: &egui::Context, app: &mut App) {
    let selected = app.snapshot.as_deref().zip(app.settings.project)
        .filter(|(snapshot, _)| app.online && server_supports(snapshot, wire::INTEGRATION_CAPABILITY));
    let mut folders = Vec::new();
    let scope = selected.map(|(snapshot, project)| {
        if let Some(config) = snapshot.projects.iter().find(|p| p.id == project) {
            for runner in app.local_runners.iter().filter(|r| r.visible(&app.server)) {
                let path = config.mirrors.get(&runner.id).map(|p| p.path.as_str())
                    .or_else(|| config.runner_bindings.get(&runner.id).map(|p| p.repository_path.as_str()))
                    .filter(|s| !s.is_empty());
                if let Some(path) = path { folders.push((runner.id, path.to_owned())); }
            }
        }
        (project, snapshot.project_sync.get(&project).and_then(|state| state.head.clone()))
    });
    let details = &mut app.personal_details;
    if details.generation != app.backend.generation {
        details.generation = app.backend.generation;
        details.in_flight = None;
        details.invalidate();
    }
    if details.scope != scope || details.folders != folders {
        details.scope = scope;
        details.folders = folders;
        details.invalidate();
    }
    let Some((project, Some(head))) = &details.scope else { return; };
    if details.folders.is_empty() || details.in_flight.is_some() { return; }
    const INTERVAL: Duration = Duration::from_secs(10);
    if let Some(wait) = details.checked.and_then(|checked| INTERVAL.checked_sub(checked.elapsed())) {
        ctx.request_repaint_after(wait);
        return;
    }
    // At most one background Git check at a time; no integration history or server request.
    let request = app.next_request;
    app.next_request += 1;
    details.request = Some(request);
    details.in_flight = Some(request);
    app.backend.inspect_personal(*project, request, details.folders.clone(), head.clone());
}

pub(crate) fn receive_personal(app: &mut App, project: ProjectId, request: u64, copies: Vec<crate::personal_checkout::Copy>, failed: bool) {
    let details = &mut app.personal_details;
    if details.in_flight != Some(request) { return; }
    details.in_flight = None;
    if details.request != Some(request) || app.settings.project != Some(project) { return; }
    details.checked = Some(Instant::now());
    details.copies = copies;
    details.failed = failed;
}

pub(crate) fn personal_status(app: &App) -> (crate::connection_info::SyncBar, &'static str) {
    use crate::connection_info::SyncBar;
    let details = &app.personal_details;
    if !app.online { return (SyncBar::Unknown, crate::tr!("Offline · Sync nicht bestätigt")); }
    if details.folders.is_empty() { return (SyncBar::Unknown, crate::tr!("Keine lokale Kopie registriert")); }
    if details.failed { return (SyncBar::Failed, crate::tr!("Arbeitskopie nicht verfügbar. Pfad und bestätigten Git-Stand prüfen.")); }
    if details.checked.is_none() {
        return (SyncBar::Unknown, crate::tr!("Abgleich ausstehend"));
    }
    let conflict = app.settings.project.and_then(|p| app.snapshot.as_ref()?.project_sync.get(&p))
        .is_some_and(|state| !state.conflict.is_empty());
    if conflict { return (SyncBar::Failed, crate::tr!("Zuerst den widersprüchlichen Factory-Stand in der Inbox klären.")); }
    if details.copies.iter().any(|copy| !copy.commits.is_empty()) {
        return (SyncBar::Action, crate::tr!("Commits können eingereicht werden"));
    }
    if !details.copies.is_empty() && details.copies.iter().all(|copy| copy.at_factory_head && !copy.dirty) {
        return (SyncBar::Current, crate::tr!("Synchron"));
    }
    (SyncBar::Unknown, crate::tr!("Lokale Kopie weicht vom Factory-Stand ab"))
}

fn show_integrations(ui: &mut egui::Ui, app: &mut App, snapshot: &Snapshot, project: ProjectId, state: &wire::State) {
    if !server_supports(snapshot, wire::INTEGRATION_CAPABILITY) { return; }
    let changed = app.sync_details.project != Some(project) || app.sync_details.generation != app.backend.generation;
    if changed {
        app.sync_details = Details { project: Some(project), generation: app.backend.generation, refresh: true, ..Default::default() };
    }
    if app.sync_details.head != state.head {
        app.sync_details.head.clone_from(&state.head);
        app.sync_details.refresh = true;
    }
    if app.sync_details.refresh && app.online {
        app.sync_details.refresh = false;
        request_details(app, project, None);
    }

    let reveal = std::mem::take(&mut app.personal_details.reveal);
    egui::CollapsingHeader::new(crate::tr!("Persönliche Arbeitskopien"))
        .open(reveal.then_some(true)).show(ui, |ui| {
        if app.personal_details.folders.is_empty() {
            ui.label(crate::tr!("In den Projekteinstellungen eine persönliche Arbeitskopie registrieren."));
        }
        let mut submit = None;
        for copy in &app.personal_details.copies {
            ui.push_id(copy.runner, |ui| {
                ui.label(&copy.path);
                if copy.dirty { ui.label(crate::tr!("Uncommittete Änderungen werden nicht eingereicht.")); }
                for (oid, subject) in &copy.commits {
                    ui.push_id(oid, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{} · {subject}", short_commit(Some(oid)))).on_hover_text(oid);
                            let blocker = design::offline(app.online).or(design::pending(app.sync_details.writing))
                                .or((!state.conflict.is_empty()).then_some(crate::tr!("Zuerst den widersprüchlichen Factory-Stand in der Inbox klären.")));
                            if design::button(ui, egui::Button::new(crate::tr!("Commit einreichen")), blocker).clicked() {
                                submit = Some((copy.runner, copy.path.clone(), oid.clone()));
                            }
                        });
                    });
                }
            });
        }
        if let (Some((runner, path, oid)), Some(head)) = (submit, &state.head) {
            app.sync_details.writing = true;
            app.backend.submit_personal(project, runner, path, head.clone(), oid);
        }
    });

    ui.heading(crate::tr!("Projektintegration"));
    if design::button(ui, egui::Button::new(crate::tr!("Sync aktualisieren")), design::offline(app.online)
        .or(design::pending(app.sync_details.loading))).clicked() {
        app.personal_details.invalidate();
        request_details(app, project, None);
    }
    let Some(page) = &app.sync_details.page else { return; };
    if let Some(path) = &page.factory_git_path {
        ui.colored_label(MUTED, crate::tr!("Factory-Git-Pfad ({}): {}", filesystem_label(page.factory_filesystem), path));
    }
    let mut approval = None;
    let mut retry = None;
    for row in &page.entries {
        use wire::IntegrationStatus::*;
        let origin = if row.command.is_some() { crate::tr!("Intent") } else { crate::tr!("Persönliche Arbeitskopie") };
        let status = match row.status {
            Queued => crate::tr!("Wartet auf Integration"),
            Conflict => crate::tr!("Git-Konflikt · Commit bleibt gespeichert"),
            Proposed => crate::tr!("Merger-Vorschlag wartet auf Bestätigung"),
            Integrated => crate::tr!("Im Factory-Stand bestätigt"),
        };
        ui.push_id(row.sequence, |ui| {
            ui.separator();
            ui.label(format!("{origin} · {} · {status}", short_commit(Some(&row.oid)))).on_hover_text(&row.oid);
            if row.merger_retry_available {
                ui.label(crate::tr!("Der Merger hat keine Lösung gespeichert. Runner und Merger-Modell prüfen, dann erneut versuchen."));
                if design::button(ui, egui::Button::new(crate::tr!("Merge erneut starten")),
                    design::offline(app.online).or(design::pending(app.sync_details.writing))).clicked() { retry = Some(row.sequence); }
            } else if row.command.is_none() && row.status == Conflict {
                ui.label(crate::tr!("Für die Konfliktlösung braucht Factory einen synchronen Runner und ein konfiguriertes Merger-Modell."));
            }
            if let (Some(base), Some(resolution)) = (&row.base, &row.resolution) {
                ui.label(format!("{} → {}", short_commit(Some(base)), short_commit(Some(resolution))))
                    .on_hover_text(format!("{base} → {resolution}"));
                if design::button(ui, egui::Button::new(crate::tr!("Konfliktlösung bestätigen")),
                    design::offline(app.online).or(design::pending(app.sync_details.writing))).clicked() {
                    approval = Some((row.sequence, wire::ApproveResolution { base: base.clone(), resolution: resolution.clone() }));
                }
            }
        });
    }
    if let Some((id, input)) = approval {
        app.sync_details.writing = true;
        app.backend.approve_integration(project, id, input);
    }
    if let Some(id) = retry {
        app.sync_details.writing = true;
        app.backend.retry_personal_merger(project, id);
    }
    if let Some(before) = page.next_before {
        if design::button(ui, egui::Button::new(crate::tr!("Ältere Integrationen")), design::offline(app.online)
            .or(design::pending(app.sync_details.loading))).clicked() { request_details(app, project, Some(before)); }
    }
}

fn filesystem_label(scope: wire::FilesystemScope) -> &'static str {
    match scope {
        wire::FilesystemScope::Host => crate::tr!("Host-Dateisystem"),
        wire::FilesystemScope::Container => crate::tr!("Container-Dateisystem"),
        wire::FilesystemScope::Unknown => crate::tr!("Dateisystem nicht gemeldet"),
    }
}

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
    connected: bool,
}

fn rows(app: &App, snapshot: &Snapshot, project: ProjectId) -> Vec<Row> {
    let state = snapshot.project_sync.get(&project);
    let mut result = BTreeMap::new();
    for runner in snapshot.runners.iter().filter(|r| !app.runner_removed(r.id)) {
        let evidence = runner.project_sync_status.get(&project);
        let error = state.and_then(|s| s.blocked.get(&runner.id.to_string())).cloned();
        let pending = state.is_some_and(|s| s.repairs.contains_key(&runner.id.to_string()));
        let connected = app.online && runner.connection == ConnectionState::Online;
        let syncing = connected && evidence.is_some_and(|s| s.syncing);
        let status = if pending && syncing {
            Status::Syncing
        } else if error.is_some() || state.is_some_and(|s| !s.conflict.is_empty()) {
            Status::Failed
        } else if !connected {
            Status::Offline
        } else if syncing {
            Status::Syncing
        } else if pending {
            Status::Queued
        } else if evidence.is_some_and(|s| s.confirmed && s.applied.is_some()
            && s.applied.as_ref() == state.and_then(|s| s.head.as_ref())) {
            Status::Current
        } else { Status::Unknown };
        result.insert(runner.id, Row {
            id: runner.id, name: runner.name.clone(), status,
            applied: evidence.and_then(|s| s.applied.clone()), error, pending, connected,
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
                supported: true, pending: state.repairs.contains_key(raw), connected: false,
            });
        }
    }
    let mut result: Vec<_> = result.into_values().collect();
    result.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    result
}

fn repair_path(project: ProjectId) -> String {
    format!("/v1/projects/{project}/sync-repair")
}

fn pending_write(app: &App, project: ProjectId) -> Option<&PendingWrite> {
    let path = repair_path(project);
    app.settings.pending.iter().find(|r| r.path == path && r.server == app.server)
}

#[derive(Clone, Copy)]
enum Progress {
    Submitting,
    Reconciling,
    Runners { running: usize, waiting: usize },
}

impl Progress {
    fn reason(self) -> &'static str {
        match self {
            Self::Submitting => crate::tr!("Die Factory reiht die Sync-Reparatur ein."),
            Self::Reconciling => crate::tr!("Die Bestätigung fehlt. Die Anfrage wird automatisch erneut geprüft."),
            Self::Runners { .. } => crate::tr!("Die Sync-Reparatur läuft."),
        }
    }
}

fn progress(app: &App, project: ProjectId, rows: &[Row]) -> Option<Progress> {
    if let Some(write) = pending_write(app, project) {
        return Some(if app.in_flight.contains(&write.id) { Progress::Submitting } else { Progress::Reconciling });
    }
    let running = rows.iter().filter(|row| row.pending && row.status == Status::Syncing).count();
    let waiting = rows.iter().filter(|row| row.pending && row.status == Status::Queued).count();
    (running + waiting > 0).then_some(Progress::Runners { running, waiting })
}

fn summary(app: &App) -> Status {
    let Some((snapshot, project)) = app.snapshot.as_deref().zip(app.settings.project) else { return Status::Unknown; };
    let rows = rows(app, snapshot, project);
    if app.online && progress(app, project, &rows).is_some() { return Status::Syncing; }
    if snapshot.project_sync.get(&project).is_some_and(|s| !s.conflict.is_empty() || !s.blocked.is_empty())
        || rows.iter().any(|r| r.status == Status::Failed) { return Status::Failed; }
    if !app.online { return Status::Offline; }
    if rows.iter().any(|r| r.status == Status::Syncing) { return Status::Syncing; }
    if !rows.is_empty() && rows.iter().all(|r| r.status == Status::Current) { return Status::Current; }
    if rows.iter().any(|r| r.pending) { return Status::Queued; }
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

fn request(app: &mut App, project: ProjectId, revision: u64, runners: Vec<RunnerId>, selected: Option<String>) {
    if pending_write(app, project).is_none() {
        app.write(crate::tr!("Sync-Reparatur einreihen"), "POST", repair_path(project),
            serde_json::json!(wire::Repair { request_id: RequestId::new(), revision, runners, selected }));
        let ctx = app.backend.context();
        ctx.request_discard("show sync repair progress in the click frame");
        ctx.request_repaint();
    }
}

pub(crate) fn write_response(app: &mut App, id: u64, project: Option<ProjectId>, result: &Result<serde_json::Value, Failure>) {
    let Some(project) = project.filter(|project| pending_write(app, *project).is_some_and(|write| write.id == id)) else { return; };
    match result {
        Ok(value) => {
            // The admission receipt can arrive before the polling snapshot.
            if let (Ok(state), Some(snapshot)) = (serde_json::from_value::<wire::State>(value.clone()), &mut app.snapshot) {
                if snapshot.project_sync.get(&project).is_none_or(|old| old.revision < state.revision) {
                    std::sync::Arc::make_mut(snapshot).project_sync.insert(project, state);
                }
            }
        }
        Err(error) if !error.uncertain => {
            app.action_errors.push((crate::overview::now_ms(), error.message.clone()));
            app.project_notice(ToastKind::Error, Some(project), crate::tr!("Sync-Reparatur konnte nicht eingereiht werden. Details stehen im Log."));
        }
        Err(_) => {} // The durable request remains queued for automatic reconciliation.
    }
}

fn show_progress(ui: &mut egui::Ui, progress: Progress) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Spinner::new().size(18.0).color(BLUE));
        ui.label(RichText::new(progress.reason()).strong());
    });
    if let Progress::Runners { running, waiting } = progress {
        ui.label(crate::tr!("Runner: {running} in Arbeit · {waiting} warten auf Start", running = running, waiting = waiting));
    }
    ui.add_space(12.0);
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
    let progress = progress(app, project, &rows);
    if let Some(progress) = progress {
        show_progress(ui, progress);
    }
    design::action_scope(ui, progress.map(Progress::reason), |ui| {
        show_details(ui, app, &snapshot, project, state, rows);
    });
}

fn show_details(ui: &mut egui::Ui, app: &mut App, snapshot: &Snapshot, project: ProjectId, state: &wire::State, rows: Vec<Row>) {
    let target = short_commit(state.head.as_deref());
    ui.label(RichText::new(crate::tr!("Factory-Stand: {commit}", commit = target)).strong())
        .on_hover_text(state.head.as_deref().unwrap_or_default());
    ui.label(crate::tr!("Sync-Reparaturen ändern nur den Git-Cache des Runners, keine persönlichen Arbeitskopien."));
    let common_blocker = design::offline(app.online)
        .or((!server_supports(snapshot, wire::REPAIR_CAPABILITY)).then_some(crate::tr!("Server für sichere Sync-Reparaturen aktualisieren.")))
        .or((state.head.is_none() && state.conflict.is_empty()).then_some(crate::tr!("Noch kein gespeicherter Projektstand vorhanden.")));
    let targets: Vec<_> = rows.iter().filter(|r| r.status != Status::Current && !r.pending && r.supported).map(|r| r.id).collect();
    let all_blocker = common_blocker
        .or((!state.conflict.is_empty()).then_some(crate::tr!("Zuerst einen Projektstand auswählen.")))
        .or(rows.iter().any(|r| r.status != Status::Current && !r.supported)
            .then_some(crate::tr!("Runner für sichere Sync-Reparaturen aktualisieren.")))
        .or((!rows.is_empty() && rows.iter().all(|r| r.status == Status::Current))
            .then_some(crate::tr!("Alle Runner sind bereits synchron.")))
        .or((targets.is_empty() && state.conflict.is_empty()).then_some(crate::tr!("Keine weiteren Syncprobleme behebbar.")));
    let all = design::button(ui, egui::Button::new(crate::tr!("Alle Syncprobleme beheben")), all_blocker);
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-sync-repair-all"), (all.rect, all.enabled())));
    if all.clicked() { request(app, project, state.revision, targets, None); }
    ui.add_space(12.0);
    if state.head.is_none() || !state.conflict.is_empty() {
        if !state.conflict.is_empty() {
            ui.colored_label(RED, crate::tr!("Widersprüchliche Projektstände"));
            ui.label(crate::tr!("Zuerst einen Projektstand auswählen. Andere Commits bleiben gespeichert."));
        } else {
            ui.label(crate::tr!("Kein Factory-Stand bestätigt. Ursprünglichen Runner verbinden und den alten Git-Pfad wieder bereitstellen oder eine bereits gespeicherte Quelle auswählen."));
        }
        let choices = if state.conflict.is_empty() {
            state.observed.values().collect::<std::collections::BTreeSet<_>>()
        } else {
            state.conflict.iter().collect()
        };
        for oid in choices {
            ui.push_id(oid, |ui| {
                let source = state.observed.iter().filter(|(_, tip)| *tip == oid)
                    .map(|(source, _)| source.as_str()).collect::<Vec<_>>().join(", ");
                ui.label(format!("{} · {source}", short_commit(Some(oid)))).on_hover_text(oid);
                if design::button(ui, egui::Button::new(crate::tr!("Als Factory-Stand übernehmen")), design::offline(app.online)
                    .or((!server_supports(snapshot, wire::INTEGRATION_CAPABILITY)).then_some(crate::tr!("Server für sichere Sync-Reparaturen aktualisieren.")))).clicked() {
                    request(app, project, state.revision, vec![], Some(oid.clone()));
                }
            });
        }
    }
    if rows.is_empty() {
        ui.label(crate::tr!("Noch kein Runner für dieses Projekt bekannt."));
    }
    egui::ScrollArea::vertical().id_salt(("project-sync-runners", project)).show(ui, |ui| {
        show_integrations(ui, app, snapshot, project, state);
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
                if row.pending && row.status != Status::Syncing {
                    ui.label(if !row.connected {
                        crate::tr!("Reparatur gespeichert. Der Runner führt sie nach der Wiederverbindung aus.")
                    } else if row.error.is_some() {
                        crate::tr!("Reparatur bleibt eingereiht und wird automatisch erneut versucht.")
                    } else {
                        crate::tr!("Reparatur gespeichert. Der Runner hat noch nicht begonnen.")
                    });
                }
                ui.colored_label(MUTED, crate::tr!("Bestätigter Stand: {commit}", commit = short_commit(row.applied.as_deref())))
                    .on_hover_text(row.applied.as_deref().unwrap_or_default());
                let storage = app.sync_details.page.as_ref().and_then(|page| page.runner_storage.get(&row.id));
                let scope = filesystem_label(storage.map_or(wire::FilesystemScope::Unknown, |storage| storage.filesystem));
                if let Some(storage) = storage {
                    ui.colored_label(MUTED, crate::tr!("Runner-Speicher ({}): {}", scope, storage.workspace_root));
                }
                for command in snapshot.commands.iter().filter(|c| c.runner_id == row.id
                    && c.workspace_spec.as_ref().is_some_and(|s| s.project_id == project)) {
                    if let Some(CommandOutput::Workspace { workspace }) = &command.result {
                        ui.colored_label(MUTED, crate::tr!("Worktree ({}): {}", scope, workspace.path));
                    }
                }
                if row.status != Status::Current {
                    let blocked = common_blocker
                        .or((!state.conflict.is_empty()).then_some(crate::tr!("Zuerst einen Projektstand auswählen.")))
                        .or((!row.supported).then_some(crate::tr!("Runner für sichere Sync-Reparaturen aktualisieren.")))
                        .or(row.pending.then_some(crate::tr!("Für diesen Runner ist bereits eine Reparatur eingereiht.")));
                    let button = design::button(ui, egui::Button::new(crate::tr!("Factory-Stand übernehmen")), blocked);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-repair-runner", row.id)), (button.rect, button.enabled())));
                    if button.clicked() { request(app, project, state.revision, vec![row.id], None); }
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

    fn occurrences(output: &egui::FullOutput, label: &str) -> usize {
        let mut text = vec![];
        for shape in &output.shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        text.iter().filter(|line| *line == label).count()
    }

    fn shows(output: &egui::FullOutput, label: &str) -> bool {
        occurrences(output, label) > 0
    }

    fn all_button(app: &App) -> (egui::Rect, bool) {
        app.backend.context().data(|d| d.get_temp(egui::Id::new("test-sync-repair-all"))).unwrap()
    }

    #[test]
    fn personal_header_distinguishes_commits_from_drafts_and_discards_stale_checks() {
        use crate::connection_info::SyncBar;
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        let mut copy = crate::personal_checkout::Copy {
            runner, path: "/checkout".into(), commits: vec![], dirty: false, at_factory_head: true,
        };
        app.personal_details.folders.push((runner, copy.path.clone()));
        assert_eq!(personal_status(&app).0, SyncBar::Unknown);
        let receive = |app: &mut App, request, copy, failed| {
            app.personal_details.request = Some(request);
            app.personal_details.in_flight = Some(request);
            receive_personal(app, project, request, vec![copy], failed);
        };
        receive(&mut app, 1, copy.clone(), false);
        assert_eq!(personal_status(&app).0, SyncBar::Current);
        copy.dirty = true;
        receive(&mut app, 2, copy.clone(), false);
        assert_eq!(personal_status(&app).0, SyncBar::Unknown);
        copy.at_factory_head = false;
        copy.commits.push(("b".repeat(40), "Change".into()));
        receive(&mut app, 3, copy.clone(), false);
        assert_eq!(personal_status(&app).0, SyncBar::Action);
        receive(&mut app, 4, copy.clone(), true);
        assert_eq!(personal_status(&app).0, SyncBar::Failed);
        app.personal_details.invalidate();
        app.personal_details.in_flight = Some(5);
        receive_personal(&mut app, project, 5, vec![copy], false);
        assert_eq!(personal_status(&app).0, SyncBar::Unknown);
        assert!(app.personal_details.in_flight.is_none());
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
            let loading = frame(&mut app, size, crate::tests::click_events(button.center()));
            let [write] = app.settings.pending.as_slice() else { panic!("Expected exactly one repair request"); };
            assert_eq!(write.path, format!("/v1/projects/{project}/sync-repair"));
            assert_eq!(write.body["revision"], 7);
            let ids: Vec<RunnerId> = serde_json::from_value(write.body["runners"].clone()).unwrap();
            assert!(ids.contains(&runner) && ids.contains(&other_id));
            assert!(shows(&loading, Progress::Submitting.reason()));
            let (blocked_button, enabled) = all_button(&app);
            assert!(!enabled);
            let ctx = app.backend.context().clone();
            crate::tests::assert_hover_tooltip(&ctx, blocked_button.center(), Progress::Submitting.reason(),
                |events| frame(&mut app, size, events));
            assert_eq!(occurrences(&frame(&mut app, size, vec![]), Progress::Submitting.reason()), 2,
                "Both the loading indicator and the disabled button tooltip explain the lock");
            frame(&mut app, size, crate::tests::click_events(blocked_button.center()));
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
        s.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "Sync blocked".into());
        for _ in 0..3 { frame(&mut app, size, vec![]); }
        let (button, enabled) = app.backend.context().data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-sync-repair-runner", runner)))).unwrap();
        assert!(enabled);
        let loading = frame(&mut app, size, crate::tests::click_events(button.center()));
        assert_eq!(app.settings.pending[0].body["runners"], serde_json::json!([runner]));
        assert!(shows(&loading, Progress::Submitting.reason()));
        let (_, enabled) = app.backend.context().data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-sync-repair-runner", runner)))).unwrap();
        assert!(!enabled && !all_button(&app).1);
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
    fn loading_follows_the_receipt_and_runner_activity_without_waiting_for_offline_runners() {
        use crate::backend::Event;
        let size = egui::vec2(1100.0, 760.0);
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner = snapshot.runners[0].id;
        let mut other = snapshot.runners[0].clone();
        other.id = RunnerId::new();
        other.connection = ConnectionState::Unreachable;
        let offline = other.id;
        snapshot.runners.push(other);
        let stale = snapshot.clone();

        request(&mut app, project, 7, vec![runner, offline], None);
        let write = &app.settings.pending[0];
        let id = write.id;
        let job: RequestId = serde_json::from_value(write.body["request_id"].clone()).unwrap();
        let mut queued = stale.project_sync[&project].clone();
        queued.revision += 1;
        queued.repairs = [(runner.to_string(), job), (offline.to_string(), job)].into();
        app.backend.emit_for_test(Event::Request(id, Ok(serde_json::json!(&queued))));
        app.backend.emit_for_test(Event::Snapshot(Ok(stale)));
        app.receive();
        assert!(app.settings.pending.is_empty());
        let output = frame(&mut app, size, vec![]);
        assert!(shows(&output, &crate::tr!("Runner: {running} in Arbeit · {waiting} warten auf Start", running = 0, waiting = 1)));
        assert!(!all_button(&app).1);

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].project_sync_status.get_mut(&project).unwrap().syncing = true;
        let output = frame(&mut app, size, vec![]);
        assert!(shows(&output, &crate::tr!("Runner: {running} in Arbeit · {waiting} warten auf Start", running = 1, waiting = 0)));
        assert!(!all_button(&app).1);

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].project_sync_status.get_mut(&project).unwrap().syncing = false;
        let state = snapshot.project_sync.get_mut(&project).unwrap();
        state.revision += 1;
        state.blocked.insert(runner.to_string(), "Check the runner's file permissions".into());
        let output = frame(&mut app, size, vec![]);
        assert!(!shows(&output, Progress::Runners { running: 1, waiting: 0 }.reason()));
        assert!(shows(&output, crate::tr!("Reparatur bleibt eingereiht und wird automatisch erneut versucht.")));

        let state = Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
        state.revision += 1;
        state.repairs.remove(&runner.to_string());
        state.blocked.clear();
        let output = frame(&mut app, size, vec![]);
        assert_eq!(summary(&app), Status::Queued);
        assert!(shows(&output, crate::tr!("Reparatur gespeichert. Der Runner führt sie nach der Wiederverbindung aus.")));

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut unrelated = snapshot.runners[0].clone();
        unrelated.id = RunnerId::new();
        unrelated.project_sync_status.clear();
        snapshot.runners.push(unrelated);
        frame(&mut app, size, vec![]);
        assert!(all_button(&app).1, "A repair queued for an offline runner must not lock other repairs");
    }

    #[test]
    fn uncertain_delivery_keeps_loading_but_a_definitive_error_unlocks_the_view() {
        use crate::backend::Event;
        let size = egui::vec2(1100.0, 760.0);
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner = snapshot.runners[0].id;
        snapshot.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "Conflict".into());
        request(&mut app, project, 7, vec![runner], None);
        let id = app.settings.pending[0].id;
        app.backend.emit_for_test(Event::Request(id, Err(Failure { message: "timeout".into(), uncertain: true })));
        app.receive();
        let output = frame(&mut app, size, vec![]);
        assert!(shows(&output, Progress::Reconciling.reason()));
        assert!(!all_button(&app).1);

        app.backend.emit_for_test(Event::Request(id, Err(Failure { message: "HTTP 409".into(), uncertain: false })));
        app.receive();
        assert!(app.notices.iter().any(|toast| toast.2 == ToastKind::Error));
        let output = frame(&mut app, size, vec![]);
        assert!(!shows(&output, "HTTP 409"));
        assert!(all_button(&app).1);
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
