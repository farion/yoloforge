//! Project-scoped synchronization and explicit, recoverable Factory-wins repair.
use crate::{app::{App, ToastKind, AMBER, BLUE, GREEN, MUTED, RED}, backend::Failure, design, model::{Page, server_supports}, persistence::PendingWrite};
use egui::{Color32, RichText};
use factory_core::*;
use factory_protocol::{project_sync as wire, RunnerView, Snapshot};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const DETAIL_POLL_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(crate) struct StatusRead {
    scope: Option<(u64, BootId, ProjectId)>,
    request: u64,
    loading: bool,
    failed: bool,
    polled: Option<std::time::Instant>,
    view: Option<wire::StatusView>,
}

fn scope(app: &App) -> Option<(u64, BootId, ProjectId)> {
    let snapshot = app.snapshot.as_deref()?;
    server_supports(snapshot, wire::STATUS_CAPABILITY)
        .then_some((app.backend.generation, snapshot.boot_id, app.settings.project?))
}

pub(crate) fn poll_status(app: &mut App, ctx: &egui::Context) {
    let scope = scope(app);
    let read = &mut app.sync_status;
    if read.scope != scope {
        *read = StatusRead { scope, request: read.request, ..Default::default() };
    }
    let Some((_, _, project)) = scope.filter(|_| app.online && app.backend.is_connected()) else { return; };
    let interval = std::time::Duration::from_secs(3);
    if !read.loading {
        let remaining = read.polled.map_or(std::time::Duration::ZERO, |t| interval.saturating_sub(t.elapsed()));
        if remaining.is_zero() {
            read.request = read.request.wrapping_add(1);
            read.loading = true;
            let compare = app.active_tab == 0 && app.settings.page == Page::Synchronization;
            app.backend.project_sync_status(project, read.request, compare);
        } else {
            ctx.request_repaint_after(remaining);
        }
    }
}

pub(crate) fn receive_status(app: &mut App, project: ProjectId, request: u64, view: Option<wire::StatusView>) {
    let active = scope(app);
    let read = &mut app.sync_status;
    if read.request != request || read.scope != active || !active.is_some_and(|(_, _, id)| id == project) { return; }
    read.loading = false;
    read.polled = Some(std::time::Instant::now());
    let view = view.filter(|view| active.is_some_and(|(_, boot, _)| view.boot_id == boot));
    read.failed=view.is_none();
    if let Some(mut view)=view {
        if let Some(newer) = read.view.as_ref().and_then(|old| old.state.as_ref()).filter(|old|
            view.state.as_ref().is_some_and(|state| old.revision > state.revision)) {
            view.state = Some(newer.clone());
        }
        read.view=Some(view);
    }
}

fn current_view(app: &App, project: ProjectId) -> Option<&wire::StatusView> {
    app.sync_status.view.as_ref().filter(|_| app.sync_status.scope == scope(app)
        && app.sync_status.scope.is_some_and(|(_, _, id)| id == project))
}

pub(crate) fn state(app: &App, project: ProjectId) -> Option<&wire::State> {
    let snapshot = app.snapshot.as_deref()?;
    if server_supports(snapshot, wire::STATUS_CAPABILITY) {
        current_view(app, project)?.state.as_ref()
    } else {
        snapshot.project_sync.get(&project)
    }
}

fn runner_rows(app: &App, project: ProjectId) -> &[RunnerView] {
    app.snapshot.as_deref().map_or(&[], |snapshot| {
        if server_supports(snapshot, wire::STATUS_CAPABILITY) {
            current_view(app, project).map_or(&[], |view| view.runners.as_slice())
        } else { &snapshot.runners }
    })
}

pub(crate) fn has_runner(app: &App, id: RunnerId) -> bool {
    app.settings.project.is_some_and(|project| runner_rows(app, project).iter().any(|runner| runner.id == id))
}

/// Existing mappings are retained on the server for older clients. Adopt only
/// this GUI's known local runner mapping, never a remote machine's path.
pub(crate) fn migrate_local_copy(app: &mut App) {
    let Some(project)=app.settings.project else {return;};
    let key=(app.server.clone(),project);
    if app.settings.local_copy_migrations.contains(&key) {return;}
    let Some(config)=app.snapshot.as_ref().and_then(|s|s.projects.iter().find(|p|p.id==project)) else {return;};
    if config.repository.is_empty() {return;}
    if !app.settings.local_copies.iter().any(|c|c.server==app.server && c.project==project) {
        let path=app.local_runners.iter().filter(|r|r.visible(&app.server))
            .find_map(|r|config.mirrors.get(&r.id).map(|m|m.path.clone()));
        if let Some(path)=path.filter(|p|!p.is_empty()) {
            app.settings.local_copies.push(crate::persistence::LocalCopy {import_existing: false,server:app.server.clone(),project,path});
        }
    }
    app.settings.local_copy_migrations.insert(key);
    app.backend.persist(app.settings.clone());
}

#[derive(Default)]
pub(crate) struct Details {
    pub project: Option<ProjectId>,
    generation: u64,
    boot: Option<BootId>,
    request: u64,
    head: Option<String>,
    pub page: Option<wire::IntegrationPage>,
    pub targets: Option<wire::TargetPage>,
    loading: bool,
    targets_loading: bool,
    integration_error: Option<String>,
    targets_error: Option<String>,
    pub writing: bool,
    pub refresh: bool,
    polled: Option<std::time::Instant>,
    target_after: Option<String>,
}

impl Details {
    fn matches(&self, project: ProjectId, request: u64) -> bool {
        self.project == Some(project) && self.request == request
    }

    fn pending(&self) -> bool {
        self.loading || self.targets_loading
    }

    fn poll_delay(&self, now: Instant) -> Option<Duration> {
        (!self.pending()).then(|| {
            if self.refresh { return Duration::ZERO; }
            self.polled.map_or(Duration::ZERO, |t| {
                DETAIL_POLL_INTERVAL.saturating_sub(now.saturating_duration_since(t))
            })
        })
    }
}

fn detail_endpoints(snapshot: &Snapshot) -> (bool, bool) {
    (server_supports(snapshot, wire::FACTORY_MERGER_CAPABILITY)
        && server_supports(snapshot, wire::MAIN_DELIVERY_CAPABILITY),
        server_supports(snapshot, wire::TARGETS_CAPABILITY))
}

fn request_details(app: &mut App, project: ProjectId, (integrations, targets): (bool, bool)) {
    let details = &mut app.sync_details;
    if details.pending() || !app.online || !app.backend.is_connected() || (!integrations && !targets) { return; }
    details.refresh = false;
    details.request = details.request.wrapping_add(1);
    details.loading = integrations;
    details.targets_loading = targets;
    if integrations { app.backend.integrations(project, details.request); }
    if targets {
        app.backend.local_targets(project,details.request,details.target_after.clone());
    }
}

fn accepts_details(app: &App, project: ProjectId, request: u64) -> bool {
    app.sync_details.generation == app.backend.generation
        && app.sync_details.boot == app.snapshot.as_ref().map(|s| s.boot_id)
        && app.sync_details.matches(project, request)
}

fn complete_read<T>(page: &mut Option<T>, error: &mut Option<String>, result: Result<T, Failure>) -> Option<String> {
    match result {
        Ok(value) => { *page = Some(value); *error = None; None }
        Err(failure) if error.as_ref() == Some(&failure.message) => None,
        Err(failure) => { *error = Some(failure.message.clone()); Some(failure.message) }
    }
}

fn finish_details(app: &mut App, project: ProjectId, endpoint: &str, error: Option<String>) {
    if !app.sync_details.pending() {
        app.sync_details.polled = Some(Instant::now());
    }
    if let Some(error) = error {
        app.action_errors.push((crate::overview::now_ms(), format!("GET /v1/projects/{project}/{endpoint}: {error}")));
        if app.action_errors.len() > 50 { app.action_errors.remove(0); }
    }
}

pub(crate) fn receive_integrations(app: &mut App, project: ProjectId, request: u64, result: Result<wire::IntegrationPage, Failure>) {
    if !accepts_details(app, project, request) || !app.sync_details.loading { return; }
    let details = &mut app.sync_details;
    details.loading = false;
    let error = complete_read(&mut details.page, &mut details.integration_error, result);
    finish_details(app, project, "integrations", error);
}

pub(crate) fn receive_targets(app: &mut App, project: ProjectId, request: u64, result: Result<wire::TargetPage, Failure>) {
    if !accepts_details(app, project, request) || !app.sync_details.targets_loading { return; }
    let details = &mut app.sync_details;
    details.targets_loading = false;
    let error = complete_read(&mut details.targets, &mut details.targets_error, result);
    finish_details(app, project, "local-targets", error);
}

fn show_read_error(ui: &mut egui::Ui, online: bool, label: &str, error: &str) {
    let next = if online { crate::tr!("Der Abruf wird wiederholt.") }
        else { crate::tr!("Offline · Warte auf Verbindung") };
    ui.colored_label(AMBER, format!("{label} {next}")).on_hover_text(error);
}

pub(crate) fn personal_status(app: &App, project: ProjectId) -> (crate::connection_info::SyncBar, &'static str) {
    use crate::connection_info::SyncBar;
    if !app.online { return (SyncBar::Unknown, crate::tr!("Offline · Warte auf Verbindung")); }
    app.settings.local_copies.iter()
        .find(|copy| copy.project == project && copy.server.trim_end_matches('/') == app.server.trim_end_matches('/'))
        .map_or((SyncBar::Unknown, crate::tr!("Keine lokale Kopie registriert")), |copy| personal_copy_status(app, copy))
}

fn personal_copy_status(app: &App, copy: &crate::persistence::LocalCopy) -> (crate::connection_info::SyncBar, &'static str) {
    use crate::connection_info::SyncBar;
    let state = app.header_presence.as_ref().and_then(|presence| presence.projects.as_ref())
        .and_then(|projects| projects.get(&copy.project));
    if state.is_some_and(|state| state.conflicted) {
        return (SyncBar::Action,crate::tr!("Zuerst den widersprüchlichen Factory-Stand in der Projektsynchronisierung klären."));
    }
    let Some(report)=app.local_copy_status.get(&copy.project).filter(|report|report.path==copy.path) else {
        return (SyncBar::Technical,crate::tr!("Abgleich ausstehend"));
    };
    match report.phase {
        wire::TargetPhase::Unavailable=>(SyncBar::Failed,crate::tr!("Arbeitskopie nicht verfügbar. Pfad und bestätigten Git-Stand prüfen.")),
        wire::TargetPhase::Syncing=>(SyncBar::Syncing,crate::tr!("Sync läuft")),
        wire::TargetPhase::LocalChanges if report.auto_submit_at_ms.is_some() =>
            (SyncBar::Technical,crate::tr!("Lokale Änderungen – warte auf automatische Übernahme")),
        wire::TargetPhase::LocalChanges=>(SyncBar::Action,crate::tr!("Lokale Änderungen einreichen")),
        wire::TargetPhase::Waiting if report.commit.is_some() => (SyncBar::Technical,crate::tr!("Warte auf Integration")),
        wire::TargetPhase::Current if report.commit.is_some()
            && report.commit.as_ref()==state.and_then(|state|state.head.as_ref())=>(SyncBar::Current,crate::tr!("Synchron")),
        wire::TargetPhase::Current if state.and_then(|state|state.head.as_ref()).is_none() =>
            (SyncBar::Technical, crate::tr!("Abgleich ausstehend")),
        _=>(SyncBar::Technical,crate::tr!("Lokale Kopie weicht vom Factory-Stand ab")),
    }
}

fn check_working(check:&wire::IntegrationCheck)->bool {
    check.state=="running" || matches!(check.state.as_str(),"failed"|"script_error")
        && check.repair_state.as_deref()==Some("accepted")
}

fn check_status(check: &wire::IntegrationCheck) -> Option<Status> {
    if check_working(check) {return Some(Status::Syncing);}
    match check.state.as_str() {
        "failed" | "script_error" if check.repair_state.as_deref()==Some("pending") => Some(Status::IntegrationWaiting),
        "failed" | "script_error" => Some(Status::CheckFailed),
        "queued" => Some(Status::IntegrationWaiting),
        _ => None,
    }
}

pub(crate) fn integrator_status(app: &App, project: ProjectId) -> Option<(&'static str, Color32)> {
    let state = state(app, project)?;
    let activity = &state.integration;
    if activity.is_empty() && !state.integrator.is_empty() {
        return Some(if state.integrator.working {
            (crate::tr!("Integrator arbeitet"), BLUE)
        } else {
            (crate::tr!("Integrator wartet"), AMBER)
        });
    }
    Some(integrator_activity_status(activity,
        current_view(app, project).is_some_and(|view| view.requires_input)))
}

fn integrator_activity_status(activity: &wire::IntegrationActivity, requires_input: bool) -> (&'static str, Color32) {
    if requires_input { return (crate::tr!("Eingabe erforderlich"), crate::app::PURPLE); }
    if let Some(status)=activity.check.as_ref().and_then(check_status) {
        if status!=Status::Syncing {return (status.label(),status.color());}
    }
    let repairing = activity.check.as_ref().is_some_and(|check|
        matches!(check.state.as_str(), "failed" | "script_error") && check_working(check));
    if repairing || activity.working && activity.blocked {
        return (crate::tr!("Sync-Reparatur läuft"), BLUE);
    }
    if activity.working || activity.check.as_ref().is_some_and(check_working) {
        return (crate::tr!("Synchronisieren"), BLUE);
    }
    if activity.blocked || activity.waiting > 0 {
        return (crate::tr!("Warte auf Sync"), AMBER);
    }
    (crate::tr!("Bereit"), GREEN)
}

fn show_factory_head(ui: &mut egui::Ui, app: &mut App, snapshot: &Snapshot, state: &wire::State) {
    let supports_integration = server_supports(snapshot, wire::INTEGRATION_CAPABILITY);
    // Candidates, preparation and validation do not change the current reference.
    let waiting = !state.conflict.is_empty();
    let color = if !app.online {MUTED} else if waiting {AMBER}
        else if state.head.is_some() {GREEN} else {MUTED};
    let status = if !app.online {Status::Offline.label()}
        else if waiting {Status::Retrying.label()}
        else if state.head.is_some() {crate::tr!("Im Factory-Stand bestätigt")}
        else {crate::tr!("Warte auf Sync")};
    design::sync_status_tile(ui, design::SyncTile {
        title: crate::tr!("Projektstand"), subtitle: None, status,
        icon: if app.online {design::status_icon(color)} else {Status::Offline.icon()}, color, working: false,
        clickable: false, commit: state.head.as_deref(), distance: Some(crate::tr!("Referenzstand")),
    }, |ui| {
        if let Some(check)=state.integration.check.as_ref().filter(|check|
            matches!(check.state.as_str(),"failed"|"script_error")) {
            let status=check_status(check).unwrap();
            ui.colored_label(RED, crate::tr!(
                "Integrationsprüfung #{} fehlgeschlagen (Exitcode {}).",
                check.integration,check.exit_code.map_or_else(||"—".into(),|code|code.to_string())));
            ui.colored_label(status.color(),status.label());
        }
        if let Some(error) = &app.sync_details.integration_error {
            show_read_error(ui, app.online, crate::tr!("Integrationsverlauf konnte nicht geladen werden."), error);
        }
        if waiting { ui.label(RichText::new(status).size(design::LIST_CARD_DETAIL_SIZE).color(color)); }
        if supports_integration && !server_supports(snapshot,wire::FACTORY_MERGER_CAPABILITY) {
            ui.label(RichText::new(crate::tr!("Factory und GUI für den Factory-internen Merger gemeinsam aktualisieren.")).size(design::LIST_CARD_DETAIL_SIZE));
        }
    });
}

fn target_label(phase: wire::TargetPhase, current: bool, connected: bool, has_commit: bool) -> &'static str {
    if !connected {return crate::tr!("Warte auf Sync · GUI offline");}
    match phase {
        wire::TargetPhase::Syncing=>crate::tr!("Synchronisieren"),
        wire::TargetPhase::LocalChanges=>crate::tr!("Lokale Änderungen vorhanden"),
        wire::TargetPhase::Unavailable=>crate::tr!("Warte auf Sync · Kopie nicht verfügbar"),
        wire::TargetPhase::Waiting if !current && has_commit=>crate::tr!("Warte auf Integration"),
        _ if current=>crate::tr!("Synchron"),
        _=>crate::tr!("Warte auf Sync"),
    }
}

fn show_local_targets(ui: &mut egui::Ui, app: &mut App, project: ProjectId, state: &wire::State) {
    let own=app.settings.local_copies.iter().find(|c|c.server==app.server && c.project==project).cloned();
    let mut targets=app.sync_details.targets.as_ref().map(|p|p.entries.clone()).unwrap_or_default();
    let comparison = app.sync_details.targets.as_ref().and_then(|page| page.comparison.clone());
    if let (Some(copy),Some(desktop))=(&own,app.backend.desktop_id) {
        let report=app.local_copy_status.get(&project).filter(|report| report.path == copy.path);
        targets.retain(|t|t.desktop!=desktop);
        targets.insert(0,wire::LocalTarget {auto_submit_at_ms:report.and_then(|r|r.auto_submit_at_ms),desktop,name:report.map_or_else(|| crate::tr!("Dieses Gerät").into(), |r| r.name.clone()),
            path:copy.path.clone(),commit:report.and_then(|r|r.commit.clone()),
            phase:report.map_or(wire::TargetPhase::Waiting,|r|r.phase),seen_ms:crate::overview::now_ms(),
            operating_system:Some(factory_protocol::client_operating_system().into())});
    }
    if let Some(error) = &app.sync_details.targets_error {
        show_read_error(ui, app.online, crate::tr!("Lokale Kopien konnten nicht geladen werden."), error);
    } else if app.sync_details.targets.is_none() && app.online && targets.is_empty() {
        crate::skeleton::show(ui, crate::skeleton::Kind::Rows);
    } else if targets.is_empty() && app.sync_details.targets.is_none() {
        ui.label(Status::Offline.label());
    } else if targets.is_empty() && app.sync_details.targets.is_some() && app.sync_details.target_after.is_none() {
        ui.label(crate::tr!("Im Projektmenü eine lokale Kopie einrichten."));
    }
    for target in targets {
        ui.push_id(target.desktop,|ui| {
            let current=target.commit.is_some() && target.commit==state.head;
            let connected=app.online && crate::overview::now_ms().saturating_sub(target.seen_ms)<=wire::LOCAL_TARGET_FRESHNESS_MS;
            let color=if !connected {MUTED} else {match target.phase {
                wire::TargetPhase::Syncing | wire::TargetPhase::Waiting=>BLUE,wire::TargetPhase::LocalChanges=>AMBER,
                wire::TargetPhase::Unavailable=>AMBER,_ if current=>GREEN,_=>AMBER,
            }};
            let working = connected && target.phase == wire::TargetPhase::Syncing;
            let os = target.operating_system.as_deref().unwrap_or(crate::tr!("OS nicht gemeldet"));
            let title = format!("{} ({os})", target.name);
            let distance = distance_label(state, target.commit.as_deref(), comparison.as_ref());
            let response = design::sync_status_tile(ui, design::SyncTile {
                title: &title, subtitle: Some(&target.path), status: target_label(target.phase, current, connected, target.commit.is_some()),
                icon: if !connected {Status::Offline.icon()}
                    else if target.phase==wire::TargetPhase::Waiting {egui_phosphor::regular::CLOCK}
                    else if target.phase == wire::TargetPhase::LocalChanges {Status::LocalChanges.icon()}
                    else {design::status_icon(color)}, color, working,
                clickable: true, commit: target.commit.as_deref(), distance: Some(&distance),
            }, |ui| {
            if connected && target.phase == wire::TargetPhase::LocalChanges {
                if let Some(due) = target.auto_submit_at_ms {
                    ui.colored_label(AMBER, local_countdown(due, crate::overview::now_ms()));
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
            }
            if matches!(target.phase,wire::TargetPhase::Syncing | wire::TargetPhase::Waiting) {
                ui.label(RichText::new(target_label(target.phase,current,connected,target.commit.is_some()))
                    .size(design::LIST_CARD_DETAIL_SIZE).color(color));
            }
            if app.backend.desktop_id==Some(target.desktop) {
                #[cfg(test)]
                ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("test-submit-local-copy"),(egui::Rect::NOTHING,false)));
                if own.as_ref().filter(|_| !current || target.phase != wire::TargetPhase::Current).is_some() {
                    if target.phase==wire::TargetPhase::Unavailable {
                        ui.label(RichText::new(crate::tr!("Pfad, Dateirechte und laufende Git-Vorgänge prüfen; der Abgleich wird automatisch erneut versucht.")).size(design::LIST_CARD_DETAIL_SIZE));
                        if design::action_link(ui, crate::tr!("Lokale Kopie"), None).is_some_and(|link| link.clicked()) {
                            app.dialog = Some(crate::dialogs::Dialog::local_copy(project));
                        }
                    }
                    if target.phase==wire::TargetPhase::LocalChanges {
                        let blocker=design::offline(app.online).or(design::pending(app.sync_details.writing))
                            .or((state.head.is_none() || !state.conflict.is_empty()).then_some(crate::tr!("Zuerst den Factory-Stand in Synchronisation klären.")));
                        let label = if target.auto_submit_at_ms.is_some() { crate::tr!("Jetzt direkt übernehmen") }
                            else { crate::tr!("Lokale Änderungen einreichen") };
                        let submit=design::action_link(ui,label,blocker);
                        #[cfg(test)]
                        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("test-submit-local-copy"),
                            submit.as_ref().map_or((egui::Rect::NOTHING,false), |link| (link.rect,link.enabled()))));
                        if submit.is_some_and(|link| link.clicked()) {
                            app.backend.take_over_local(project);
                        }
                    }
                }
            } else if target.phase==wire::TargetPhase::LocalChanges {
                ui.label(RichText::new(crate::tr!("Die zugehörige GUI reicht lokale Änderungen automatisch bei der Factory ein.")).size(design::LIST_CARD_DETAIL_SIZE));
            }
            });
            if response.clicked() {
                if app.backend.desktop_id == Some(target.desktop) && own.is_some() {
                    app.dialog = Some(crate::dialogs::Dialog::local_copy(project));
                } else {
                    app.dialog = Some(crate::dialogs::Dialog::form(crate::tr!("Lokale Kopie"),
                        &crate::tr!("{name} ({os})\n{path}\n\nEntfernt nur die Registrierung dieser lokalen Kopie aus diesem Projekt. Dateien bleiben erhalten. Eine aktive GUI kann die Kopie erneut registrieren.",
                            name=target.name, os=os, path=target.path),
                        "DELETE", format!("/v1/projects/{project}/local-targets/{}", target.desktop),
                        serde_json::json!({"request_id": RequestId::new()})));
                }
            }
        });
    }
    let next = app.sync_details.targets.as_ref().and_then(|p| p.next.clone());
    if app.sync_details.target_after.is_none() && next.is_none() { return; }
    let pagination_blocker = design::offline(app.online).or(design::pending(app.sync_details.pending()));
    ui.horizontal_wrapped(|ui| {
        if app.sync_details.target_after.is_some() && design::action_link(ui,
            crate::tr!("Erste lokale Kopien"), pagination_blocker).is_some_and(|link| link.clicked()) {
            app.sync_details.target_after = None;
            app.sync_details.targets = None;
            app.sync_details.refresh = true;
            ui.ctx().request_repaint();
        }
        if let Some(next) = next {
            if design::action_link(ui, crate::tr!("Weitere lokale Kopien"), pagination_blocker).is_some_and(|link| link.clicked()) {
                app.sync_details.target_after = Some(next);
                app.sync_details.targets = None;
                app.sync_details.refresh = true;
                ui.ctx().request_repaint();
            }
        }
    });
}

fn local_countdown(due: u64, now: u64) -> String {
    let seconds = due.saturating_sub(now).div_ceil(1000);
    crate::tr!("Lokale Änderungen – automatische Übernahme in {}, sofern keine weiteren Änderungen erfolgen.",
        format!("{}:{:02}", seconds / 60, seconds % 60))
}

pub(crate) fn local_target_removal(method: &str, path: &str) -> Option<(ProjectId, RequestId)> {
    if method != "DELETE" { return None; }
    let (project, desktop) = path.strip_prefix("/v1/projects/")?.split_once("/local-targets/")?;
    Some((project.parse().ok()?, desktop.parse().ok()?))
}

pub(crate) fn target_removed(app: &mut App, project: ProjectId, desktop: RequestId) {
    let details = &mut app.sync_details;
    if details.project != Some(project) { return; }
    if let Some(page) = &mut details.targets {
        page.entries.retain(|entry| entry.desktop != desktop);
    }
    // Fence older in-flight pages so they cannot resurrect the removed entry.
    details.request = details.request.wrapping_add(1);
    details.targets_loading = false;
    details.loading = false;
    details.refresh = true;
}

fn distance_label(state: &wire::State, commit: Option<&str>, comparison: Option<&wire::CommitComparison>) -> String {
    let Some(commit) = commit else { return crate::tr!("Kein Stand zum Vergleichen").into(); };
    let Some(head) = state.head.as_deref().filter(|_| state.conflict.is_empty()) else {
        return crate::tr!("Kein Factory-Referenzstand").into();
    };
    if commit == head { return crate::tr!("Aktuell").into(); }
    match comparison.filter(|c| c.head == head).and_then(|c| c.distances.get(commit)) {
        Some(wire::CommitDistance { ahead: 0, behind: 1 }) => crate::tr!("1 Commit zurück").into(),
        Some(wire::CommitDistance { ahead: 0, behind }) => crate::tr!("{count} Commits zurück", count=behind),
        Some(wire::CommitDistance { ahead, behind: 0 }) => crate::tr!("Voraus: {count}", count=ahead),
        Some(wire::CommitDistance { ahead, behind }) => crate::tr!("Abgezweigt: +{ahead} / −{behind}", ahead=ahead, behind=behind),
        None => match comparison.filter(|c|c.head==head).and_then(|c|c.observations.get(commit)) {
            Some(wire::ObservationStatus::Failed) => comparison.and_then(|c|c.errors.get(commit)).cloned()
                .unwrap_or_else(||crate::tr!("Git-Abstandsberechnung fehlgeschlagen").into()),
            Some(wire::ObservationStatus::Running) => crate::tr!("Berechne Git-Abstand").into(),
            _ => crate::tr!("Kein Git-Abstand vorhanden").into(),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status { NeedsInput, Retrying, CheckFailed, IntegrationWaiting, LocalChanges, LocalBehind, Syncing, Current, Offline, Queued, Unknown }

impl Status {
    fn runner_label(self) -> &'static str {
        if self == Self::Offline { crate::tr!("Synchronisation wartet auf Runner-Verbindung") }
        else { self.label() }
    }

    fn label(self) -> &'static str {
        match self {
            Self::NeedsInput => crate::tr!("Nutzeraktion für Sync erforderlich"),
            Self::Retrying => crate::tr!("Synchronisation blockiert"),
            Self::CheckFailed => crate::tr!("Integrationsprüfung fehlgeschlagen"),
            Self::IntegrationWaiting => crate::tr!("Warte auf Integration"),
            Self::LocalChanges => crate::tr!("Lokale Änderungen vorhanden"),
            Self::LocalBehind => crate::tr!("Lokale Kopie nicht synchron"),
            Self::Syncing => crate::tr!("Synchronisieren"),
            Self::Current => crate::tr!("Synchron"),
            Self::Offline => crate::tr!("Offline · Warte auf Verbindung"),
            Self::Queued => crate::tr!("Warte auf Runner-Start"),
            Self::Unknown => crate::tr!("Kein Sync-Status vorhanden"),
        }
    }
    fn color(self) -> Color32 {
        match self {
            Self::NeedsInput => crate::app::PURPLE,
            Self::Retrying | Self::CheckFailed => RED,
            Self::LocalChanges => AMBER,
            Self::Syncing => BLUE,
            Self::Queued | Self::IntegrationWaiting | Self::LocalBehind => AMBER,
            Self::Unknown | Self::Offline => MUTED,
            Self::Current => GREEN,
        }
    }
    fn icon(self) -> &'static str {
        use egui_phosphor::regular as icons;
        match self {
            Self::NeedsInput | Self::Retrying | Self::CheckFailed => icons::WARNING_CIRCLE, Self::Current => icons::CHECK_CIRCLE,
            Self::Syncing => icons::GEAR_SIX,
            Self::LocalChanges => icons::BOX_ARROW_UP,
            Self::Offline => icons::CLOUD_SLASH,
            _ => icons::CLOCK,
        }
    }
}

struct Row {
    id: RunnerId,
    name: String,
    ip: Option<std::net::IpAddr>,
    status: Status,
    applied: Option<String>,
    error: Option<String>,
    supported: bool,
    pending: bool,
    connected: bool,
}

fn rows(app: &App, project: ProjectId) -> Vec<Row> {
    let state = state(app, project);
    let mut result = BTreeMap::new();
    for runner in runner_rows(app, project).iter().filter(|r| !app.runner_removed(r.id)) {
        if runner.capabilities.iter().any(|c|c==wire::MERGER_WORKER_CAPABILITY) {continue;}
        let evidence = runner.project_sync_status.get(&project);
        let error = state.and_then(|s| s.blocked.get(&runner.id.to_string())).cloned();
        let pending = state.is_some_and(|s| s.repairs.contains_key(&runner.id.to_string()));
        let connected = app.online && runner.connection == ConnectionState::Online;
        let syncing = connected && evidence.is_some_and(|s| s.syncing);
        let status = if !connected {
            Status::Offline
        } else if syncing {
            Status::Syncing
        } else if error.is_some() || state.is_some_and(|s| !s.conflict.is_empty()) {
            Status::Retrying
        } else if pending {
            Status::Queued
        } else if evidence.is_some_and(|s| s.confirmed && s.applied.is_some()
            && s.applied.as_ref() == state.and_then(|s| s.head.as_ref())) {
            Status::Current
        } else { Status::Unknown };
        result.insert(runner.id, Row {
            id: runner.id, name: runner.name.clone(), ip: runner.ip, status,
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
                id, name: format!("Runner {id}"), ip: None, status: Status::Offline,
                applied: None, error: state.blocked.get(raw).cloned(),
                supported: true, pending: state.repairs.contains_key(raw), connected: false,
            });
        }
    }
    if let Some(view) = current_view(app, project) {
        for checkout in &view.runner_checkouts {
            if app.runner_removed(checkout.runner) { continue; }
            result.entry(checkout.runner).or_insert_with(|| Row {
                id: checkout.runner, name: checkout.report.name.clone(), ip: None,
                status: Status::Offline, applied: None, error: None,
                supported: false, pending: false, connected: false,
            });
        }
        for row in result.values_mut() {
            row.status = runner_status(row, view.runner_checkouts.iter().find(|checkout|checkout.runner==row.id));
        }
    }
    let mut result: Vec<_> = result.into_values().collect();
    result.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    result
}

fn repair_path(project: ProjectId) -> String {
    format!("/v1/projects/{project}/sync-repair")
}

fn runner_status(row: &Row, checkout: Option<&wire::RunnerCheckout>) -> Status {
    let Some(checkout) = checkout else { return row.status; };
    if row.error.is_some() || checkout.error.is_some() { return Status::Retrying; }
    if !row.connected { return Status::Offline; }
    // Neither receipt may hide active work or an outstanding repair.
    if row.status == Status::Syncing || checkout.report.phase == wire::TargetPhase::Syncing {
        return Status::Syncing;
    }
    if row.pending { return Status::Queued; }
    if checkout.request.is_some() { return Status::Queued; }
    match checkout.report.phase {
        wire::TargetPhase::Current => row.status,
        wire::TargetPhase::LocalChanges => Status::LocalChanges,
        wire::TargetPhase::Waiting => Status::IntegrationWaiting,
        wire::TargetPhase::Unavailable => Status::Retrying,
        wire::TargetPhase::Syncing => Status::Syncing,
    }
}

fn checkout_takeover_available(checkout: &wire::RunnerCheckout) -> bool {
    checkout.request.is_none() && matches!(checkout.report.phase,
        wire::TargetPhase::LocalChanges | wire::TargetPhase::Unavailable)
}

fn checkout_path(project: ProjectId, runner: RunnerId) -> String {
    format!("/v1/projects/{project}/runner-checkouts/{runner}/integrate")
}

fn checkout_write<'a>(app: &'a App, project: ProjectId, runner: RunnerId) -> Option<&'a PendingWrite> {
    let path = checkout_path(project, runner);
    app.settings.pending.iter().find(|write| write.server == app.server && write.path == path)
}

fn checkout_write_reason(app: &App, write: &PendingWrite) -> &'static str {
    if app.in_flight.contains(&write.id) { crate::tr!("Die Übernahme wird an die Factory übermittelt.") }
    else { crate::tr!("Die gespeicherte Übernahme wartet auf die Verbindung zur Factory.") }
}

fn checkout_wait_reason(checkout: &wire::RunnerCheckout, connected: bool, head: Option<&str>) -> Option<&'static str> {
    if checkout.request.is_some() && checkout.report.phase != wire::TargetPhase::Syncing {
        return Some(if connected { crate::tr!("Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners.") }
            else { crate::tr!("Übernahme eingereiht; startet nach Wiederverbindung des Runners.") });
    }
    if checkout.report.phase == wire::TargetPhase::Waiting {
        return Some(if head.is_none() { crate::tr!("Wartet auf den ersten Factory-Referenzstand.") }
            else { crate::tr!("Lokaler Stand eingereicht; wartet auf Integration in den Factory-Stand.") });
    }
    None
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
    fn working(self) -> bool {
        matches!(self, Self::Submitting | Self::Runners { running: 1.., .. })
    }

    fn reason(self) -> &'static str {
        match self {
            Self::Submitting => crate::tr!("Die Factory reiht die Sync-Reparatur ein."),
            Self::Reconciling => crate::tr!("Warte auf Factory-Antwort zur Sync-Reparatur."),
            Self::Runners { running: 0, .. } => crate::tr!("Warte auf Runner-Start für Sync-Reparatur."),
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
    let Some(project) = app.settings.project else { return Status::Unknown; };
    let rows = rows(app, project);
    if !app.online { return Status::Offline; }
    let state = state(app, project);
    let local_phase = app.local_copy_status.get(&project).map(|copy| copy.phase);
    if let Some(status)=state.filter(|state|state.conflict.is_empty()
        && !rows.iter().any(|row|row.status==Status::Retrying))
        .and_then(|state|state.integration.check.as_ref()).and_then(check_status) {
        if current_view(app,project).is_some_and(|view|view.requires_input) {return Status::NeedsInput;}
        return status;
    }
    if state.is_some_and(|s| s.local_targets.blocked)
        || local_phase == Some(wire::TargetPhase::Unavailable) {
        return Status::NeedsInput;
    }
    if let Some(progress) = progress(app, project, &rows) {
        return if progress.working() { Status::Syncing } else { Status::Queued };
    }
    if state.is_some_and(|s| s.local_targets.working)
        || local_phase == Some(wire::TargetPhase::Syncing)
        || rows.iter().any(|r|r.status==Status::Syncing) { return Status::Syncing; }
    if state.is_some_and(|s| !s.conflict.is_empty())
        || rows.iter().any(|r| r.status == Status::Retrying) { return Status::Retrying; }
    if rows.iter().any(|row| row.connected && row.status == Status::Queued) { return Status::Queued; }
    // A concrete pending upload is more informative than a passive checkout wait.
    if state.is_some_and(|s| s.local_targets.local_changes)
        || local_phase == Some(wire::TargetPhase::LocalChanges) { return Status::LocalChanges; }
    if rows.iter().any(|row| row.connected && row.status == Status::Unknown) { return Status::Unknown; }
    if local_copy_behind(app,project) {return Status::LocalBehind;}
    if local_phase == Some(wire::TargetPhase::Current)
        && app.local_copy_status.get(&project).and_then(|copy| copy.commit.as_ref()) != state.and_then(|s| s.head.as_ref()) {
        return Status::Unknown;
    }
    if local_phase == Some(wire::TargetPhase::Waiting) { return Status::Unknown; }
    if local_phase.is_none() && app.settings.local_copies.iter().any(|copy|
        copy.server==app.server && copy.project==project) {return Status::Unknown;}
    // Historical offline rows (including queued repairs) belong in the detail
    // view, not in the health of the checkouts that can currently sync.
    if state.is_some_and(|s| s.head.is_some()) && rows.iter().filter(|r| r.connected).all(|r| r.status == Status::Current) {
        return Status::Current;
    }
    Status::Unknown
}

fn local_copy_behind(app: &App, project: ProjectId) -> bool {
    let Some(state)=state(app,project).filter(|s|s.head.is_some()) else {return false;};
    state.local_targets.waiting>0 || app.local_copy_status.get(&project).is_some_and(|copy|
        copy.commit.as_ref()!=state.head.as_ref())
}

pub(crate) fn navigation(ui: &mut egui::Ui, app: &App, selected: bool) -> egui::Response {
    let status = summary(app);
    let hint = status.label().to_owned();
    if status == Status::Syncing {
        return design::navigation_row_with_activity(ui, Page::Synchronization.icon(), Page::Synchronization.title(),
            selected, app.factory_flow.animations_enabled(), status.color(), &hint);
    }
    design::navigation_row_with_status_icon(ui, Page::Synchronization.icon(), Page::Synchronization.title(),
        selected, status.icon(), status.color(), &hint)
}

pub(crate) fn rail_indicator(app: &App) -> design::RowIndicator {
    let status = summary(app);
    design::RowIndicator::Status(status.icon(), status.color(), status.label())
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
    if let Some((project, runner, request)) = app.settings.pending.iter()
        .find(|write| write.id == id && write.server == app.server && write.method == "POST")
        .and_then(|write| {
            let parts: Vec<_> = write.path.split('/').collect();
            if parts.len() != 7 || parts[1] != "v1" || parts[2] != "projects"
                || parts[4] != "runner-checkouts" || parts[6] != "integrate" { return None; }
            Some((parts[3].parse::<ProjectId>().ok()?, parts[5].parse::<RunnerId>().ok()?,
                serde_json::from_value::<wire::CheckoutRequest>(write.body.clone()).ok()?.request_id))
        })
    {
        if result.is_ok() && app.sync_status.scope == scope(app)
            && app.sync_status.scope.is_some_and(|(_, _, selected)| selected == project) {
            // Admission confirms the durable request, not completion of the sync.
            if let Some(checkout) = app.sync_status.view.as_mut()
                .and_then(|view| view.runner_checkouts.iter_mut().find(|checkout| checkout.runner == runner)) {
                checkout.request = Some(request);
            }
            // A read started before admission must not restore the old action.
            app.sync_status.request = app.sync_status.request.wrapping_add(1);
            app.sync_status.loading = false;
            app.sync_status.polled = None;
        }
        return;
    }
    let Some(project) = project.filter(|project| pending_write(app, *project).is_some_and(|write| write.id == id)) else { return; };
    match result {
        Ok(value) => {
            // Pull fresh receipts through the independent read after a write.
            app.sync_status.polled = None;
            // The admission receipt can arrive before the polling snapshot.
            if let Ok(state) = serde_json::from_value::<wire::State>(value.clone()) {
                if current_view(app, project).is_some() {
                    let view = app.sync_status.view.as_mut().unwrap();
                    if view.state.as_ref().is_none_or(|old| old.revision < state.revision) { view.state = Some(state); }
                    return;
                }
                let Some(snapshot) = &mut app.snapshot else { return; };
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
        if progress.working() {
            ui.add(egui::Spinner::new().size(18.0).color(BLUE));
        } else {
            ui.label(RichText::new(egui_phosphor::regular::CLOCK).color(AMBER));
        }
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
    if app.online && server_supports(&snapshot,wire::STATUS_CAPABILITY) && current_view(app,project).is_none() {
        if app.sync_status.scope==scope(app) && app.sync_status.failed {
            ui.colored_label(RED,crate::tr!("Sync-Status konnte nicht geladen werden. Der Abruf wird wiederholt."));
        } else {
            crate::skeleton::show(ui,crate::skeleton::Kind::Cards);
        }
        return;
    }
    let details = &mut app.sync_details;
    if details.project != Some(project) || details.generation != app.backend.generation
        || details.boot != Some(snapshot.boot_id) {
        *details = Details { project: Some(project), generation: app.backend.generation,
            boot: Some(snapshot.boot_id), request: details.request, ..Default::default() };
    }
    let state = state(app, project).cloned();
    if let Some(state) = &state {
        if app.sync_details.head != state.head {
            app.sync_details.head.clone_from(&state.head);
            app.sync_details.refresh = true;
        }
    }
    let endpoints = detail_endpoints(&snapshot);
    let can_read = app.online && app.backend.is_connected() && (endpoints.0 || endpoints.1);
    if can_read {
        match app.sync_details.poll_delay(Instant::now()) {
            Some(delay) if delay.is_zero() => request_details(app, project, endpoints),
            Some(delay) => ui.ctx().request_repaint_after(delay),
            None => {}
        }
    }
    let Some(state) = state else {
        ui.label(crate::tr!("Noch keine Sync-Daten vorhanden."));
        return;
    };
    let rows = rows(app, project);
    let progress = progress(app, project, &rows);
    if let Some(progress) = progress {
        show_progress(ui, progress);
    }
    design::action_scope(ui, progress.map(Progress::reason), |ui| {
        show_details(ui, app, &snapshot, project, &state, rows);
    });
}

fn sync_heading(ui: &mut egui::Ui, title: &str) {
    let response = ui.label(RichText::new(title).size(design::SYNC_HEADING_SIZE).strong());
    #[cfg(test)]
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-heading", title)), response.rect));
    let _ = response;
}

fn show_details(ui: &mut egui::Ui, app: &mut App, snapshot: &Snapshot, project: ProjectId, state: &wire::State, rows: Vec<Row>) {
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
    if state.head.is_none() || !state.conflict.is_empty() || pending_write(app,project).is_some()
        || rows.iter().any(|r|r.status==Status::Retrying || r.pending) {
        let all = design::action_link(ui, crate::tr!("Alle Syncprobleme beheben"), all_blocker);
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-sync-repair-all"),
            all.as_ref().map_or((egui::Rect::NOTHING,false), |link| (link.rect,link.enabled()))));
        if all.is_some_and(|link| link.clicked()) { request(app, project, state.revision, targets, None); }
    }
    if state.head.is_none() || !state.conflict.is_empty() {
        if !state.conflict.is_empty() {
            ui.colored_label(AMBER, crate::tr!("Widersprüchliche Projektstände"));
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
                if design::action_link(ui, crate::tr!("Als Factory-Stand übernehmen"), design::offline(app.online)
                    .or((!server_supports(snapshot, wire::INTEGRATION_CAPABILITY)).then_some(crate::tr!("Server für sichere Sync-Reparaturen aktualisieren."))))
                    .is_some_and(|link| link.clicked()) {
                    request(app, project, state.revision, vec![], Some(oid.clone()));
                }
            });
        }
    }
    let comparison = current_view(app, project).and_then(|view| view.comparison.clone());
    egui::ScrollArea::vertical().id_salt(("project-sync-runners", project)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = design::SYNC_ITEM_GAP;
        sync_heading(ui, crate::tr!("Factory"));
        show_factory_head(ui, app, snapshot, state);
        if server_supports(snapshot, wire::TARGETS_CAPABILITY) {
            ui.add_space(design::SYNC_SECTION_GAP - design::SYNC_ITEM_GAP);
            sync_heading(ui, crate::tr!("Lokale Kopien"));
            show_local_targets(ui, app, project, state);
        }
        ui.add_space(design::SYNC_SECTION_GAP - design::SYNC_ITEM_GAP);
        sync_heading(ui, crate::tr!("Runner"));
        let checkouts=current_view(app,project).map(|view|view.runner_checkouts.clone()).unwrap_or_default();
        if rows.is_empty() {
            ui.label(crate::tr!("Noch kein Runner für dieses Projekt bekannt."));
        }
        for row in rows {
            let checkout = checkouts.iter().find(|checkout| checkout.runner == row.id);
            let ip = row.ip.map(|ip| ip.to_string());
            let address = ip.as_deref().unwrap_or(crate::tr!("IP nicht gemeldet"));
            let subtitle = checkout.map_or_else(|| address.to_owned(),
                |checkout| format!("{address} · {}", checkout.report.path));
            let submitting = checkout_write(app, project, row.id).map(|write|
                (checkout_write_reason(app, write), app.in_flight.contains(&write.id)));
            let status = if submitting.is_some() { Status::Syncing } else { runner_status(&row, checkout) };
            let commit = checkout.map_or(row.applied.as_deref(), |checkout| checkout.report.commit.as_deref());
            let distance = distance_label(state, commit, comparison.as_ref());
            let response = ui.push_id(row.id, |ui| design::sync_status_tile(ui, design::SyncTile {
                title: &row.name, subtitle: Some(&subtitle), status: submitting.map_or(status.runner_label(), |(reason, _)| reason),
                icon: if submitting.is_some_and(|(_, working)| !working) { egui_phosphor::regular::CLOCK } else { status.icon() },
                color: status.color(), working: submitting.map_or(status == Status::Syncing, |(_, working)| working), clickable: true,
                commit, distance: Some(&distance),
            }, |ui| {
                if let Some(checkout) = checkout {
                    if let Some(error) = &checkout.error {
                        ui.label(RichText::new(error).size(design::LIST_CARD_DETAIL_SIZE).color(RED));
                    }
                    let reason = submitting.map(|(reason, _)| reason)
                        .or_else(|| checkout_wait_reason(checkout, row.connected, state.head.as_deref()));
                    if let Some(reason) = reason {
                        ui.label(RichText::new(reason).size(design::LIST_CARD_DETAIL_SIZE));
                    }
                    if let Some(due) = checkout.report.auto_submit_at_ms.filter(|_|row.connected
                        && submitting.is_none() && checkout.request.is_none() && checkout.report.phase == wire::TargetPhase::LocalChanges) {
                        ui.label(RichText::new(local_countdown(due, crate::overview::now_ms()))
                            .size(design::LIST_CARD_DETAIL_SIZE).color(AMBER));
                        ui.ctx().request_repaint_after(Duration::from_secs(1));
                    }
                    let label = if checkout.report.phase == wire::TargetPhase::Unavailable { crate::tr!("Übernahme erneut versuchen") }
                        else if checkout.report.auto_submit_at_ms.is_some() { crate::tr!("Jetzt direkt übernehmen") }
                        else { crate::tr!("Lokale Änderungen einreichen") };
                    let integrate = if submitting.is_none() && checkout_takeover_available(checkout) {
                        design::action_link(ui,label,design::offline(app.online).or(design::pending(app.sync_details.writing)))
                    } else { None };
                    #[cfg(test)]
                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-runner-checkout-integrate",checkout.runner)),
                        integrate.as_ref().map_or((egui::Rect::NOTHING,false),|link|(link.rect,link.enabled()))));
                    if integrate.is_some_and(|link|link.clicked()) {
                        app.write(label,"POST",
                            checkout_path(project, checkout.runner),
                            serde_json::json!(wire::CheckoutRequest {request_id:RequestId::new()}));
                        ui.ctx().request_discard("show checkout submission in the click frame");
                        ui.ctx().request_repaint();
                    }
                }
                if row.status == Status::Offline {
                    ui.label(RichText::new(row.status.runner_label()).size(design::LIST_CARD_DETAIL_SIZE).color(MUTED));
                }
                if let Some(error) = &row.error { ui.label(RichText::new(error).size(design::LIST_CARD_DETAIL_SIZE)); }
                if row.pending && row.status != Status::Syncing {
                    ui.label(RichText::new(if !row.connected {
                        crate::tr!("Reparatur gespeichert. Der Runner führt sie nach der Wiederverbindung aus.")
                    } else if row.error.is_some() {
                        crate::tr!("Reparatur bleibt eingereiht und wird automatisch erneut versucht.")
                    } else {
                        crate::tr!("Reparatur gespeichert. Der Runner hat noch nicht begonnen.")
                    }).size(design::LIST_CARD_DETAIL_SIZE));
                }
                if row.status == Status::Retrying || row.pending {
                    let blocked = common_blocker
                        .or((!state.conflict.is_empty()).then_some(crate::tr!("Zuerst einen Projektstand auswählen.")))
                        .or((!row.supported).then_some(crate::tr!("Runner für sichere Sync-Reparaturen aktualisieren.")))
                        .or(row.pending.then_some(crate::tr!("Für diesen Runner ist bereits eine Reparatur eingereiht.")));
                    let button = design::action_link(ui, crate::tr!("Factory-Stand übernehmen"), blocked);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-repair-runner", row.id)),
                        button.as_ref().map_or((egui::Rect::NOTHING,false), |link| (link.rect,link.enabled()))));
                    if button.is_some_and(|link| link.clicked()) { request(app, project, state.revision, vec![row.id], None); }
                }
            })).inner;
            if response.clicked() {
                crate::dialogs::RunnerEditor::open(app, row.id, row.name, format!("{} · {address}", status.runner_label()));
            }
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-runner-row", row.id)), response.rect));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::RED;
    use std::sync::Arc;

    #[test]
    fn runner_checkout_and_registration_render_once_with_errors_and_both_actions() {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
        let runner = snapshot.runners[0].id;
        let name = snapshot.runners[0].name.clone();
        let mut state = snapshot.project_sync[&project].clone();
        state.blocked.insert(runner.to_string(), "cache repair failed".into());
        let view = wire::StatusView {
            boot_id: snapshot.boot_id, state: Some(state), runners: snapshot.runners.clone(),
            requires_input: false, comparison: None,
            runner_checkouts: vec![wire::RunnerCheckout {
                project, runner, seen_ms: 0, request: None, error: Some("index.lock already exists".into()),
                report: wire::TargetReport {
                    name: "Old checkout name".into(), path: "/runner/project".into(), commit: Some("b".repeat(40)),
                    phase: wire::TargetPhase::Unavailable, auto_submit_at_ms: None,
                },
            }],
        };
        app.sync_status.scope = scope(&app);
        receive_status(&mut app,project,0,Some(view));
        assert_eq!(rows(&app,project).iter().filter(|row|row.id==runner).count(),1);
        let output = frame(&mut app,egui::vec2(1440.0,1200.0),vec![]);
        let heading = app.backend.context().data(|d|d.get_temp::<egui::Rect>(
            egui::Id::new(("test-sync-heading",crate::tr!("Runner"))))).unwrap();
        assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape,egui::Shape::Text(text)
            if text.pos.y > heading.bottom() && text.galley.job.text==name)).count(),1);
        assert!(shows(&output,"index.lock already exists"));
        assert!(shows(&output,"cache repair failed"));
        assert!(shows(&output,crate::tr!("Übernahme erneut versuchen")));
        assert!(shows(&output,crate::tr!("Factory-Stand übernehmen")));
        assert!(!shows(&output,"Old checkout name"));
    }

    #[test]
    fn local_changes_are_named_even_when_commit_differs_from_factory() {
        assert_eq!(target_label(wire::TargetPhase::LocalChanges,false,true,true),
            crate::tr!("Lokale Änderungen vorhanden"));
        assert_eq!(local_countdown(301_000,1_000),crate::tr!(
            "Lokale Änderungen – automatische Übernahme in {}, sofern keine weiteren Änderungen erfolgen.", "5:00"));
    }

    #[test]
    fn runner_checkout_states_render_takeover_only_for_pending_local_work() {
        for (phase, pending, connected, error, expected) in [
            (wire::TargetPhase::Current, false, true, None, Status::Current),
            (wire::TargetPhase::LocalChanges, false, true, None, Status::LocalChanges),
            (wire::TargetPhase::LocalChanges, true, true, None, Status::Queued),
            (wire::TargetPhase::Syncing, true, true, None, Status::Syncing),
            (wire::TargetPhase::Waiting, false, true, None, Status::IntegrationWaiting),
            (wire::TargetPhase::LocalChanges, true, false, None, Status::Offline),
            (wire::TargetPhase::Unavailable, false, true, Some("fatal: index.lock"), Status::Retrying),
        ] {
            let mut app = fixture();
            let project = app.settings.project.unwrap();
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
            let runner = snapshot.runners[0].id;
            snapshot.runners[0].connection = if connected { ConnectionState::Online } else { ConnectionState::Unreachable };
            let head = snapshot.project_sync[&project].head.clone();
            let checkout = wire::RunnerCheckout {
                project, runner, seen_ms: 0, request: pending.then(RequestId::new),
                error: error.map(str::to_owned),
                report: wire::TargetReport { name: "Runner checkout".into(), path: "/runner/project".into(),
                    commit: head, phase,
                    auto_submit_at_ms: (phase == wire::TargetPhase::LocalChanges)
                        .then(|| crate::overview::now_ms() + 300_000) },
            };
            let available = checkout_takeover_available(&checkout);
            let reason = checkout_wait_reason(&checkout, connected, Some("head"));
            let view = wire::StatusView {
                boot_id: snapshot.boot_id, state: snapshot.project_sync.get(&project).cloned(),
                runners: snapshot.runners.clone(), runner_checkouts: vec![checkout],
                requires_input: false, comparison: None,
            };
            app.sync_status.scope = scope(&app);
            receive_status(&mut app, project, 0, Some(view));
            let row = rows(&app, project).into_iter().find(|row|row.id == runner).unwrap();
            assert_eq!(row.status, expected, "{phase:?}, pending={pending}");
            let output = frame(&mut app, egui::vec2(1440.0,1200.0), vec![]);
            let (button, enabled) = app.backend.context().data(|d| d.get_temp::<(egui::Rect,bool)>(
                egui::Id::new(("test-runner-checkout-integrate",runner)))).unwrap();
            assert_eq!(enabled, available);
            assert_eq!(button == egui::Rect::NOTHING, !available);
            if let Some(reason) = reason { assert_detail_text(&output, reason); }
            if let Some(error) = error { assert_detail_text(&output, error); }
            if phase == wire::TargetPhase::LocalChanges && connected && !pending {
                assert!(shows(&output,crate::tr!("Jetzt direkt übernehmen")));
                assert!(shows(&output, &local_countdown(crate::overview::now_ms()+300_000,crate::overview::now_ms())));
            }
            assert!(!shows(&output,crate::tr!("Jetzt integrieren")));
        }
    }

    #[test]
    fn remote_runner_checkout_action_does_not_depend_on_a_local_runner_or_connection() {
        for size in [egui::vec2(820.0,720.0),egui::vec2(1440.0,1000.0)] {
            let mut app=fixture();
            let project=app.settings.project.unwrap();
            let runner=RunnerId::new();
            let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
            let view=wire::StatusView {boot_id:snapshot.boot_id,state:snapshot.project_sync.get(&project).cloned(),
                runners:vec![],requires_input:false,comparison:None,runner_checkouts:vec![wire::RunnerCheckout {
                    project,runner,seen_ms:0,request:None,error:None,
                    report:wire::TargetReport {name:"Remote Runner".into(),path:"/runner/project".into(),commit:Some("b".repeat(40)),
                        phase:wire::TargetPhase::LocalChanges,auto_submit_at_ms:Some(crate::overview::now_ms()+300_000)},
                }]};
            app.sync_status.scope=scope(&app);
            receive_status(&mut app,project,0,Some(view));
            frame(&mut app,size,vec![]);
            let (button,enabled)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,bool)>(
                egui::Id::new(("test-runner-checkout-integrate",runner)))).unwrap();
            assert!(enabled);
            let output=frame(&mut app,size,crate::tests::click_events(button.center()));
            let pending=app.settings.pending.last().unwrap().clone();
            assert_eq!(pending.path,format!("/v1/projects/{project}/runner-checkouts/{runner}/integrate"));
            assert_eq!(pending.method,"POST");
            assert!(pending.body.get("request_id").is_some());
            assert_detail_text(&output, crate::tr!("Die Übernahme wird an die Factory übermittelt."));
            assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));
            frame(&mut app,size,crate::tests::click_events(button.center()));
            assert_eq!(app.settings.pending.len(),1,"Repeated clicks must not enqueue duplicate takeovers");

            app.in_flight.remove(&pending.id);
            let output=frame(&mut app,size,vec![]);
            assert_detail_text(&output, crate::tr!("Die gespeicherte Übernahme wartet auf die Verbindung zur Factory."));
            assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));

            // A definite rejection removes the outbox entry; the original action is available again.
            write_response(&mut app,pending.id,Some(project),&Err(Failure {
                message:"request rejected".into(),uncertain:false,
            }));
            app.settings.pending.retain(|write|write.id!=pending.id);
            let output=frame(&mut app,size,vec![]);
            assert!(shows(&output, crate::tr!("Jetzt direkt übernehmen")));
            frame(&mut app,size,crate::tests::click_events(button.center()));
            let pending=app.settings.pending.last().unwrap().clone();
            let old_read=app.sync_status.request;
            let stale=app.sync_status.view.clone().unwrap();
            write_response(&mut app,pending.id,Some(project),&Ok(serde_json::Value::Null));
            app.settings.pending.retain(|write|write.id!=pending.id);
            receive_status(&mut app,project,old_read,Some(stale));
            let output=frame(&mut app,size,vec![]);
            assert_detail_text(&output, crate::tr!("Übernahme eingereiht; startet nach Wiederverbindung des Runners."));
            assert!(!shows(&output, crate::tr!("Jetzt direkt übernehmen")));
            assert!(app.sync_status.view.as_ref().unwrap().runner_checkouts[0].request.is_some());
        }
    }

    fn assert_detail_text(output: &egui::FullOutput, label: &str) {
        let text = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing detail text: {label}"));
        assert!(text.galley.job.sections.iter().all(|section|
            section.format.font_id.size == design::LIST_CARD_DETAIL_SIZE), "{label}");
    }

    #[test]
    fn integrator_header_distinguishes_automatic_repair_from_user_input() {
        let mut activity = wire::IntegrationActivity { working: true, blocked: true, ..Default::default() };
        assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Sync-Reparatur läuft"), BLUE));
        activity.check = Some(wire::IntegrationCheck {
            integration: 1096, state: "script_error".into(), exit_code: Some(127),
            repair_command: Some(CommandId::new()), repair_role: Some("merger".into()),
            repair_state: Some("accepted".into()),
        });
        // Repair metadata also identifies ongoing work without the aggregate flags.
        activity.working = false;
        activity.blocked = false;
        assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Sync-Reparatur läuft"), BLUE));
        assert_eq!(integrator_activity_status(&activity, true), (crate::tr!("Eingabe erforderlich"), crate::app::PURPLE));
        activity.check.as_mut().unwrap().state = "running".into();
        assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Synchronisieren"), BLUE));
        activity.check = None;
        activity.blocked = true;
        assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Warte auf Sync"), AMBER));
        activity.blocked = false;
        activity.waiting = 1;
        assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Warte auf Sync"), AMBER));
        activity.waiting = 0;
        assert_eq!(integrator_activity_status(&activity, false), (crate::tr!("Bereit"), GREEN));
    }

    #[test]
    fn sync_skeleton_stops_on_failure_and_preserves_a_matching_background_view() {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
        let view=wire::StatusView {boot_id:snapshot.boot_id,state:snapshot.project_sync.get(&project).cloned(),
            runners:vec![],runner_checkouts:vec![],requires_input:false,comparison:None};
        app.sync_status.scope=scope(&app);
        receive_status(&mut app,project,0,None);
        assert!(app.sync_status.failed);
        assert!(current_view(&app,project).is_none());
        receive_status(&mut app,project,0,Some(view));
        assert!(!app.sync_status.failed);
        assert!(current_view(&app,project).is_some());
        receive_status(&mut app,project,0,None);
        assert!(app.sync_status.failed);
        assert!(current_view(&app,project).is_some(),"background errors must not replace matching content");
        receive_status(&mut app,ProjectId::new(),0,None);
        assert!(current_view(&app,project).is_some(),"a late response cannot clear the current project");
    }

    #[test]
    fn integrator_header_uses_authoritative_input_requirement() {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
        let mut state = snapshot.project_sync.remove(&project).unwrap();
        state.integration.working = true;
        state.integration.blocked = true;
        let mut view = wire::StatusView { boot_id: snapshot.boot_id, state: Some(state),
            runners: vec![], runner_checkouts:vec![], requires_input: false, comparison: None };
        app.sync_status.scope = scope(&app);
        receive_status(&mut app, project, 0, Some(view.clone()));
        assert_eq!(integrator_status(&app, project), Some((crate::tr!("Sync-Reparatur läuft"), BLUE)));
        view.requires_input = true;
        receive_status(&mut app, project, 0, Some(view));
        assert_eq!(integrator_status(&app, project), Some((crate::tr!("Eingabe erforderlich"), crate::app::PURPLE)));
    }

    #[test]
    fn sync_read_failures_are_inline_preserve_data_and_clear_after_retry() {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.extend([wire::TARGETS_CAPABILITY.into(),
            wire::FACTORY_MERGER_CAPABILITY.into(), wire::MAIN_DELIVERY_CAPABILITY.into()]);
        app.sync_details = Details {
            project: Some(project), generation: app.backend.generation, boot: Some(snapshot.boot_id),
            request: 1, loading: true, targets_loading: true, head: Some("a".repeat(40)),
            page: Some(serde_json::from_value(serde_json::json!({"entries": [], "next_before": 42})).unwrap()),
            targets: Some(wire::TargetPage { entries: vec![wire::LocalTarget {auto_submit_at_ms:None,
                desktop: RequestId::new(), name: "My PC".into(), path: r"C:\work\repo".into(),
                commit: None, phase: wire::TargetPhase::Waiting, seen_ms: 0, operating_system: Some("Windows".into()),
            }], next: None, comparison: None }),
            ..Default::default()
        };
        let failure = || Err(Failure { message: "Factory HTTP 500".into(), uncertain: true });
        let targets_failure = || Err(Failure { message: "Invalid target response".into(), uncertain: false });
        receive_integrations(&mut app, project, 1, failure());
        assert_eq!(app.sync_details.poll_delay(Instant::now()), None, "Wait for the other request");
        receive_targets(&mut app, project, 1, targets_failure());
        assert_eq!(app.sync_details.poll_delay(app.sync_details.polled.unwrap()), Some(DETAIL_POLL_INTERVAL));
        assert_eq!(app.sync_details.poll_delay(app.sync_details.polled.unwrap() + DETAIL_POLL_INTERVAL), Some(Duration::ZERO));
        assert_eq!(app.sync_details.page.as_ref().unwrap().next_before, Some(42));
        assert_eq!(app.action_errors.len(), 2);
        assert!(app.action_errors[0].1.ends_with("/integrations: Factory HTTP 500"));
        assert!(app.action_errors[1].1.ends_with("/local-targets: Invalid target response"));

        let size = egui::vec2(1440.0, 900.0);
        frame(&mut app, size, vec![]);
        let output = frame(&mut app, size, vec![]);
        let retry = crate::tr!("Der Abruf wird wiederholt.");
        let integrations_status = format!("{} {retry}", crate::tr!("Integrationsverlauf konnte nicht geladen werden."));
        let targets_status = format!("{} {retry}", crate::tr!("Lokale Kopien konnten nicht geladen werden."));
        assert!(shows(&output, &integrations_status));
        assert!(shows(&output, &targets_status));
        assert!(shows(&output, r"C:\work\repo"));

        app.sync_details.request = 2;
        app.sync_details.loading = true;
        app.sync_details.targets_loading = true;
        receive_targets(&mut app, project, 1, targets_failure());
        assert!(app.sync_details.targets_loading, "A response from the previous request cannot finish the retry");
        receive_integrations(&mut app, project, 2, failure());
        receive_targets(&mut app, project, 2, targets_failure());
        assert_eq!(app.action_errors.len(), 2, "Repeated failures do not spam diagnostics");

        app.sync_details.request = 3;
        app.sync_details.loading = true;
        app.sync_details.targets_loading = true;
        receive_integrations(&mut app, project, 3, Ok(serde_json::from_value(serde_json::json!({"entries": []})).unwrap()));
        receive_targets(&mut app, project, 3, Ok(wire::TargetPage { entries: vec![], next: None, comparison: None }));
        let output = frame(&mut app, size, vec![]);
        assert!(!shows(&output, &integrations_status));
        assert!(!shows(&output, &targets_status));
        assert!(shows(&output, crate::tr!("Im Projektmenü eine lokale Kopie einrichten.")));
    }

    #[test]
    fn comparison_belongs_to_the_current_factory_head_and_copy() {
        let state = wire::State { head: Some("head".into()), ..Default::default() };
        let mut comparison = wire::CommitComparison { head: "head".into(), distances: BTreeMap::from([
            ("copy".into(), wire::CommitDistance { ahead: 0, behind: 3 }),
            ("fork".into(), wire::CommitDistance { ahead: 2, behind: 1 }),
        ]), ..Default::default() };
        assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("{count} Commits zurück", count=3));
        assert_eq!(distance_label(&state, Some("fork"), Some(&comparison)), crate::tr!("Abgezweigt: +{ahead} / −{behind}", ahead=2, behind=1));
        assert_eq!(distance_label(&state, Some("head"), None), crate::tr!("Aktuell"));
        comparison.head = "old".into();
        assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Kein Git-Abstand vorhanden"));
    }

    #[test]
    fn distance_status_describes_only_observed_work_and_concrete_errors() {
        let state = wire::State { head: Some("head".into()), ..Default::default() };
        let mut comparison = wire::CommitComparison { head: "head".into(), ..Default::default() };
        assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Kein Git-Abstand vorhanden"));
        comparison.observations.insert("copy".into(),wire::ObservationStatus::Pending);
        assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Kein Git-Abstand vorhanden"));
        comparison.observations.insert("copy".into(),wire::ObservationStatus::Running);
        assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Berechne Git-Abstand"));
        comparison.observations.insert("copy".into(),wire::ObservationStatus::Failed);
        comparison.errors.insert("copy".into(),"fatal: bad object copy".into());
        assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)),"fatal: bad object copy");
        comparison.head = "old".into();
        assert_eq!(distance_label(&state, Some("copy"), Some(&comparison)), crate::tr!("Kein Git-Abstand vorhanden"));
        assert_eq!(Status::Unknown.color(), MUTED);
        assert_eq!(Status::Retrying.color(), RED);
    }

    #[test]
    fn local_copy_details_remove_only_the_selected_registration_after_confirmation() {
        for language in [crate::i18n::Language::German, crate::i18n::Language::English] {
            for (size, supported, online) in [
                (egui::vec2(820.0,560.0),true,true),
                (egui::vec2(1440.0,900.0),true,true),
                (egui::vec2(820.0,560.0),false,true),
                (egui::vec2(820.0,560.0),true,false),
            ] {
                let mut app=fixture();
                crate::i18n::set_language(language);
                let project=app.settings.project.unwrap();
                let old=RequestId::new();
                let current=RequestId::new();
                let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
                snapshot.server_capabilities.push(wire::TARGETS_CAPABILITY.into());
                if supported {snapshot.server_capabilities.push(wire::REMOVE_TARGET_CAPABILITY.into());}
                app.sync_details=Details {project:Some(project),generation:app.backend.generation,
                    boot:Some(app.snapshot.as_ref().unwrap().boot_id),
                    targets:Some(wire::TargetPage {entries:vec![
                        wire::LocalTarget {auto_submit_at_ms:None,desktop:old,name:"Old desktop".into(),path:"/old/checkout".into(),
                            commit:Some("b".repeat(40)),phase:wire::TargetPhase::Current,seen_ms:0,operating_system:None},
                        wire::LocalTarget {auto_submit_at_ms:None,desktop:current,name:"Current desktop".into(),path:"/current/checkout".into(),
                            commit:Some("a".repeat(40)),phase:wire::TargetPhase::Current,seen_ms:0,operating_system:Some("Linux".into())},
                    ],next:None,comparison:None}),..Default::default()};
                for _ in 0..3 {frame(&mut app,size,vec![]);}
                let ctx=app.backend.context().clone();
                let title=format!("Old desktop ({})",crate::tr!("OS nicht gemeldet"));
                let tile=ctx.data(|d| d.get_temp::<(egui::Rect,Color32)>(
                    egui::Id::new(("test-sync-tile",title.as_str())))).unwrap().0;
                frame(&mut app,size,crate::tests::click_events(tile.center()));
                let Some(crate::dialogs::Dialog::Form(form))=&app.dialog else {panic!("Copy click must open details")};
                assert!(form.help.contains("/old/checkout"));
                assert_eq!(local_target_removal(&form.method,&form.path),Some((project,old)));
                assert!(app.settings.pending.is_empty(),"Opening details must not delete");
                let modal=egui::Id::new(("factory-form",form.id));
                app.online=online;
                let detail_frame=|app:&mut App,events| {
                    app.receive();
                    ctx.run(egui::RawInput {
                        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                        events,..Default::default()
                    },|ctx| app.draw_dialog(ctx))
                };
                detail_frame(&mut app,vec![]);
                let (body,_) = ctx.data(|d| d.get_temp::<(egui::Rect,bool)>(
                    modal.with("test-confirmation-body"))).unwrap_or_else(||
                        panic!("Missing details body: {language:?} {size:?} supported={supported} online={online} dialog={}",
                            app.dialog.is_some()));
                let confirm=ctx.data(|d| d.get_temp::<egui::Rect>(
                    egui::Id::new("test-local-target-remove-confirm"))).unwrap();
                assert!(body.bottom()<=confirm.top());
                assert!(confirm.top()-body.bottom()<64.0,"Footer must follow content");
                assert!(confirm.bottom()<size.y-24.0,"Actions must fit the viewport");
                detail_frame(&mut app,vec![]);
                let confirm=ctx.data(|d| d.get_temp::<egui::Rect>(
                    egui::Id::new("test-local-target-remove-confirm"))).unwrap();
                detail_frame(&mut app,crate::tests::click_events(confirm.center()));
                if !supported || !online {
                    assert!(app.settings.pending.is_empty());
                    continue;
                }
                assert_eq!(app.settings.pending.len(),1);
                let request=app.settings.pending[0].clone();
                assert_eq!(local_target_removal(&request.method,&request.path),Some((project,old)));
                app.backend.emit_for_test(crate::backend::Event::Request(request.id,Ok(serde_json::Value::Null)));
                detail_frame(&mut app,vec![]);
                let remaining=&app.sync_details.targets.as_ref().unwrap().entries;
                assert_eq!(remaining.iter().map(|t|t.desktop).collect::<Vec<_>>(),vec![current]);
                assert!(app.dialog.is_none());
            }
        }
        crate::i18n::set_language(crate::i18n::Language::German);
    }

    #[test]
    fn local_target_removal_path_requires_exact_project_and_desktop_ids() {
        let project=ProjectId::new();
        let desktop=RequestId::new();
        let path=format!("/v1/projects/{project}/local-targets/{desktop}");
        assert_eq!(local_target_removal("DELETE",&path),Some((project,desktop)));
        assert!(local_target_removal("GET",&path).is_none());
        for path in [format!("{path}/extra"),format!("/v1/projects/{project}/local-targets"),
            format!("/v1/projects/not-a-project/local-targets/{desktop}"),
            format!("/v1/projects/{project}/local-targets/not-a-desktop")] {
            assert!(local_target_removal("DELETE",&path).is_none());
        }
    }

    #[test]
    fn factory_then_local_copy_then_runner_with_ip_and_normal_runner_click() {
        let size = egui::vec2(1250.0, 900.0);
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::TARGETS_CAPABILITY.into());
        snapshot.runners[0].ip = Some("192.0.2.14".parse().unwrap());
        let runner = snapshot.runners[0].id;
        let desktop = RequestId::new();
        app.backend.desktop_id = Some(desktop);
        app.settings.local_copies.push(crate::persistence::LocalCopy { import_existing: false, server: app.server.clone(), project, path: "/my/checkout".into() });
        app.local_copy_status.insert(project, wire::TargetReport {auto_submit_at_ms:None,
            name: "Laptop".into(), path: "/my/checkout".into(), commit: Some("b".repeat(40)), phase: wire::TargetPhase::Syncing,
        });
        app.sync_details = Details {
            project: Some(project), generation: app.backend.generation,
            boot: Some(app.snapshot.as_ref().unwrap().boot_id),
            targets: Some(wire::TargetPage {
                entries: vec![wire::LocalTarget {auto_submit_at_ms:None,
                    desktop: RequestId::new(), name: "Other PC".into(), path: "/other/checkout".into(),
                    commit: None, phase: wire::TargetPhase::Waiting, seen_ms: 0, operating_system: Some("Linux".into()),
                }], next: None, comparison: None,
            }),
            ..Default::default()
        };
        frame(&mut app, size, vec![]);
        let earlier = frame(&mut app, size, vec![]);
        let output = frame(&mut app, size, vec![]);
        let ctx = app.backend.context().clone();
        let tile = |title: &str| ctx.data(|d| d.get_temp::<(egui::Rect, Color32)>(egui::Id::new(("test-sync-tile", title)))).unwrap();
        let (factory, _) = tile(crate::tr!("Projektstand"));
        let (local, color) = tile(&format!("Laptop ({})", factory_protocol::client_operating_system()));
        let (other, _) = tile("Other PC (Linux)");
        let bounds = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-runner-row", runner)))).unwrap();
        assert_eq!(color, BLUE);
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
            if r.rect == local && r.fill == design::FLOW_TASK_FILL.lerp_to_gamma(BLUE, 0.19).gamma_multiply(0.8))));
        let heading = |title: &str| {
            assert!(shows(&output, title));
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-sync-heading", title)))).unwrap()
        };
        let stack = [heading(crate::tr!("Factory")), factory, heading(crate::tr!("Lokale Kopien")),
            local, other, heading(crate::tr!("Runner")), bounds];
        for (index, pair) in stack.windows(2).enumerate() {
            let gap = pair[1].top() - pair[0].bottom();
            let expected = if index == 1 || index == 4 { design::SYNC_SECTION_GAP } else { design::SYNC_ITEM_GAP };
            assert!((gap - expected).abs() < 1.0, "Expected gap {expected}, got {gap} between {pair:?}");
        }
        assert!(shows(&output, "/my/checkout") && shows(&output, "192.0.2.14"));
        for (area, label, size) in [
            (stack[0], crate::tr!("Factory"), design::SYNC_HEADING_SIZE),
            (stack[2], crate::tr!("Lokale Kopien"), design::SYNC_HEADING_SIZE),
            (stack[5], crate::tr!("Runner"), design::SYNC_HEADING_SIZE),
            (factory, crate::tr!("Projektstand"), design::LIST_CARD_TITLE_SIZE),
            (factory, "aaaaaaaa…", design::LIST_CARD_DETAIL_SIZE),
            (factory, crate::tr!("Referenzstand"), design::LIST_CARD_DETAIL_SIZE),
            (local, "/my/checkout", design::LIST_CARD_DETAIL_SIZE),
            (bounds, "192.0.2.14", design::LIST_CARD_DETAIL_SIZE),
        ] {
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if area.contains(text.pos) && text.galley.job.text == label
                    && text.galley.job.sections[0].format.font_id.size == size)),
                "{label} must use the shared list-card font size {size}");
        }
        let gear_angle = |output: &egui::FullOutput| output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(text) if local.contains(text.pos)
                && text.galley.job.text == egui_phosphor::regular::GEAR_SIX => Some(text.angle),
            _ => None,
        }).unwrap();
        assert_ne!(gear_angle(&earlier), gear_angle(&output));
        frame(&mut app, size, crate::tests::click_events(bounds.center()));
        assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::RunnerDetails(_))));
        app.dialog=None;
        frame(&mut app,size,vec![]);
        frame(&mut app,size,crate::tests::click_events(local.center()));
        assert!(matches!(app.dialog,Some(crate::dialogs::Dialog::LocalCopy {project:id,..}) if id==project));
        assert!(app.settings.pending.is_empty());
    }

    #[test]
    fn sync_tiles_fill_the_width_with_integrator_only_in_the_header() {
        for (size,target_confirmed) in [egui::vec2(820.0,560.0),egui::vec2(1440.0,900.0)]
            .into_iter().flat_map(|size|[false,true].map(move |confirmed|(size,confirmed))) {
            let mut app=fixture();
            let project=app.settings.project.unwrap();
            Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities
                .extend([wire::INTEGRATION_CAPABILITY.into(),wire::TARGETS_CAPABILITY.into(),wire::MAIN_DELIVERY_CAPABILITY.into()]);
            app.sync_details=Details {project:Some(project),generation:app.backend.generation,
                boot:Some(app.snapshot.as_ref().unwrap().boot_id),
                head:Some("a".repeat(40)),page:Some(wire::IntegrationPage {
                    entries:vec![wire::Integration {
                        target_confirmed,delivery_reason:(!target_confirmed).then(||
                            "Die Arbeitskopie wird gerade abgeglichen. Der Zielbranch-Abgleich wird automatisch fortgesetzt.".into()),
                        sequence:1,source:"desktop/previous".into(),command:None,oid:"d".repeat(40),
                        status:wire::IntegrationStatus::Integrated,base:None,resolution:None,result:Some("d".repeat(40)),
                        merger_retry_available:false,working:false,blocker:None,
                    }],next_before:Some(1),factory_git_path:None,factory_filesystem:Default::default(),runner_storage:Default::default(),
                }),..Default::default()};
            let mut output=frame(&mut app,size,vec![]);
            for _ in 0..2 {output=frame(&mut app,size,vec![]);}
            let ctx=app.backend.context();
            let (tile,color)=ctx.data(|d|d.get_temp::<(egui::Rect,Color32)>(egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
            let button=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-header-integrator"))).unwrap();
            let header=ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-page-header"))).unwrap();
            assert!(header.contains_rect(button),"{header:?} must contain {button:?}");
            assert!(button.center().x>header.center().x,"Integrator must be on the right");
            assert!(button.bottom()<tile.top(),"Integrator must stay above the scrollable tiles");
            assert_eq!(button.height(),design::ICON_BUTTON_SIZE);
            assert_eq!(button.width(),design::ICON_BUTTON_SIZE);
            let caption=egui_phosphor::regular::PLUGS_CONNECTED;
            assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.text() == caption
                    && button.contains(text.pos))).count(),1);
            assert!(!shows(&output,crate::tr!("Zum Integrator")));
            assert!(!shows(&output,crate::tr!("Integrator")));
            assert_eq!(occurrences(&output, crate::tr!("Integrator öffnen")), 0);
            assert!(!output.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t)
                if t.pos.y < tile.top() && t.pos.x >= tile.left() && t.galley.job.text == summary(&app).label())));
            assert_eq!(color,GREEN,"Personal checkout state must not change Factory status");
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
                if r.rect == tile && r.fill == design::FLOW_TASK_FILL.gamma_multiply(0.8))),
                "Idle Sync tiles must use the shared 80% opacity background");
            assert_eq!(occurrences(&output,crate::tr!("Zielbranch wird abgeglichen")),0);
            let width=ctx.data(|d|d.get_temp::<f32>(egui::Id::new(("test-sync-tile-width",crate::tr!("Projektstand"))))).unwrap();
            assert!((tile.width()-width).abs()<1.0,"Tile must occupy the content width: {tile:?}, {width}");
            assert_eq!(occurrences(&output,&"d".repeat(8)),0,"Local-copy commit history must not be rendered");
            assert_eq!(occurrences(&output,crate::tr!("Ältere Integrationen")),0);
            frame(&mut app,size,crate::tests::click_events(button.center()));
            assert!(app.active_tab>0);
            assert!(app.tabs[app.active_tab-1].merger);
            assert_eq!(app.tabs[app.active_tab-1].project,project);
            app.active_tab=0;
            frame(&mut app,size,vec![]);
            frame(&mut app,size,crate::tests::click_events(button.center()));
            assert_eq!(app.tabs.iter().filter(|tab|tab.merger&&tab.project==project).count(),1);
        }
    }

    #[test]
    fn sync_header_integrator_uses_factory_agent_activity_not_sync_work() {
        use factory_protocol::project_agents::{AgentSession, ProjectAgents};
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap()
            .integration.working = true;
        app.factory_flow.motion = false;
        for state in ["accepted", "finalizing", "waiting_input", "pending", "failed", "completed"] {
            crate::project_agents::set_test_data(&mut app, ProjectAgents {
                sessions: vec![AgentSession { role: "merger".into(), root: CommandId::new(),
                    latest: CommandId::new(), state: state.into(), created_unix_ms: 0 }],
                ..Default::default()
            });
            let output = frame(&mut app, egui::vec2(820.0, 560.0), vec![]);
            let ctx = app.backend.context();
            let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-integrator"))).unwrap();
            let colors: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if button.contains(text.pos)
                    && text.galley.text() == egui_phosphor::regular::PLUGS_CONNECTED =>
                    Some(text.galley.job.sections[0].format.color),
                _ => None,
            }).collect();
            assert_eq!(colors.len(), 1);
            assert_eq!(colors[0] == BLUE, matches!(state, "accepted" | "finalizing"), "{state}");
            assert!(!crate::project_agents::navigation_role_working(&app, ProjectId::new(), "merger"));
            app.online = false;
            assert!(!crate::project_agents::navigation_role_working(&app, project, "merger"));
            app.online = true;
        }
    }

    #[test]
    fn general_integrator_and_stale_history_never_animate_confirmed_sync() {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.project_sync.get_mut(&project).unwrap().local_targets=wire::LocalTargetActivity::default();
        let activity=&mut snapshot.project_sync.get_mut(&project).unwrap().integrator;
        *activity=wire::IntegrationActivity {waiting:1,working:true,blocked:false,..Default::default()};
        app.sync_details=Details {project:Some(project),generation:app.backend.generation,
            boot:Some(app.snapshot.as_ref().unwrap().boot_id),head:Some("a".repeat(40)),
            page:Some(wire::IntegrationPage {
                entries:vec![wire::Integration {
                    sequence:1,source:"intent".into(),command:None,oid:"a".repeat(40),
                    status:wire::IntegrationStatus::Proposed,base:None,resolution:None,result:None,
                    merger_retry_available:false,working:true,blocker:None,delivery_reason:None,target_confirmed:false,
                }],next_before:None,factory_git_path:None,factory_filesystem:Default::default(),runner_storage:Default::default(),
            }),..Default::default()};
        assert_eq!(integrator_status(&app,project),Some((crate::tr!("Integrator arbeitet"),BLUE)));
        let size=egui::vec2(1000.0,800.0);
        for working in [true,false] {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integrator.working=working;
            assert_eq!(summary(&app),Status::Current);
            let output=frame(&mut app,size,vec![]);
            let (tile,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
                egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
            assert_eq!(color,GREEN);
            assert!(!shows(&output,crate::tr!("Git-Projektabgleich läuft")));
            assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(text)
                if tile.contains(text.pos) && text.galley.job.text==egui_phosphor::regular::GEAR_SIX)));
        }
        // Candidate adoption is Integrator work, not checkout synchronization.
        let state=Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
        state.integration.waiting=1;
        assert_eq!(summary(&app),Status::Current);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integration.working=true;
        assert_eq!(summary(&app),Status::Current);
        frame(&mut app,size,vec![]);
        let (_,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
            egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
        assert_eq!(color,GREEN);
    }

    #[test]
    fn merger_activity_does_not_drive_navigation_but_local_blockers_do() {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        let state=Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
        state.integration=wire::IntegrationActivity {waiting:1,working:true,blocked:false,..Default::default()};
        assert_eq!(summary(&app),Status::Current);
        let state=Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
        state.integration.working=false;
        assert_eq!(summary(&app),Status::Current);
        let state=Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
        state.integration=Default::default();
        state.local_targets=wire::LocalTargetActivity {waiting:1,blocked:true,..Default::default()};
        assert_eq!(summary(&app),Status::NeedsInput);
        assert!(app.sync_details.page.is_none(),"Navigation does not fetch integration history");
    }

    #[test]
    fn merger_input_and_pause_do_not_hide_actual_transfers_or_sync_errors() {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
        snapshot.projects.iter_mut().find(|p|p.id==project).unwrap().paused=true;
        let mut state=snapshot.project_sync.remove(&project).unwrap();
        state.integration=wire::IntegrationActivity {waiting:1,working:true,blocked:true,..Default::default()};
        let mut view=wire::StatusView {boot_id:snapshot.boot_id,state:Some(state),
            runners:snapshot.runners.clone(),runner_checkouts:vec![],requires_input:true,comparison:None};
        app.sync_status.scope=scope(&app);
        receive_status(&mut app,project,0,Some(view.clone()));
        assert_eq!(summary(&app),Status::Current);
        view.runners[0].project_sync_status.get_mut(&project).unwrap().syncing=true;
        receive_status(&mut app,project,0,Some(view.clone()));
        assert_eq!(summary(&app),Status::Syncing);
        view.runners[0].project_sync_status.get_mut(&project).unwrap().syncing=false;
        view.state.as_mut().unwrap().blocked.insert(view.runners[0].id.to_string(),"Git fetch failed".into());
        receive_status(&mut app,project,0,Some(view.clone()));
        assert_eq!(summary(&app),Status::Retrying);
        view.state.as_mut().unwrap().blocked.clear();
        view.state.as_mut().unwrap().local_targets.working=true;
        receive_status(&mut app,project,0,Some(view.clone()));
        assert_eq!(summary(&app),Status::Syncing);
        view.state.as_mut().unwrap().local_targets.working=false;
        view.state.as_mut().unwrap().local_targets.blocked=true;
        receive_status(&mut app,project,0,Some(view.clone()));
        assert_eq!(summary(&app),Status::NeedsInput);
        view.state.as_mut().unwrap().local_targets.blocked=false;
        view.state.as_mut().unwrap().head=Some("b".repeat(40));
        receive_status(&mut app,project,0,Some(view));
        assert_eq!(summary(&app),Status::Unknown,"New Factory heads still require new runner receipts");
    }

    #[test]
    fn local_copy_is_one_target_with_one_submit_action_in_small_and_large_windows() {
        for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,900.0)] {
            let mut app=fixture();let project=app.settings.project.unwrap();
            let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_capabilities.extend([wire::INTEGRATION_CAPABILITY.into(),wire::TARGETS_CAPABILITY.into(),wire::FACTORY_MERGER_CAPABILITY.into(),wire::MAIN_DELIVERY_CAPABILITY.into()]);
            let desktop=app.backend.desktop_id.unwrap_or_else(RequestId::new);
            app.backend.desktop_id=Some(desktop);
            app.settings.local_copies.push(crate::persistence::LocalCopy {
                import_existing: false,
                server:app.server.clone(),project,path:"/local/project".into(),
            });
            app.local_copy_status.insert(project,wire::TargetReport {auto_submit_at_ms:None,
                name:"Desktop".into(),path:"/local/project".into(),commit:Some("b".repeat(40)),phase:wire::TargetPhase::LocalChanges,
            });
            app.sync_details=Details {project:Some(project),generation:app.backend.generation,
                boot:Some(app.snapshot.as_ref().unwrap().boot_id),
                head:Some("a".repeat(40)),..Default::default()};
            let mut output=frame(&mut app,size,vec![]);
            for _ in 0..2 {output=frame(&mut app,size,vec![]);}
            assert_eq!(occurrences(&output,crate::tr!("Lokale Änderungen einreichen")),1);
            assert!(shows(&output,egui_phosphor::regular::BOX_ARROW_UP));
            assert_eq!(occurrences(&output,crate::tr!("Commit einreichen")),0);
            assert!(!shows(&output,crate::tr!("Abnahme bezieht sich auf den Factory-Stand, nicht auf die lokale Kopie.")));
            let (button,enabled)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,bool)>(
                egui::Id::new("test-submit-local-copy"))).unwrap();
            assert!(enabled);
            assert!(egui::Rect::from_min_size(egui::Pos2::ZERO,size).contains_rect(button));
            let due = crate::overview::now_ms() + 272_000;
            app.local_copy_status.get_mut(&project).unwrap().auto_submit_at_ms = Some(due);
            let output=frame(&mut app,size,vec![]);
            assert!(shows(&output,crate::tr!("Jetzt direkt übernehmen")));
            assert!(shows(&output,egui_phosphor::regular::BOX_ARROW_UP),
                "Automatic takeover countdown must not hide uploadable local changes");
            assert!(shows(&output,&local_countdown(due, due - 272_000)));
            assert_eq!(personal_status(&app,project).0,crate::connection_info::SyncBar::Technical);
            app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Syncing;
            let output=frame(&mut app,size,vec![]);
            assert!(!shows(&output,crate::tr!("Lokale Änderungen einreichen")),
                "Do not show unavailable actions during automatic sync");
            let (rect,enabled)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,bool)>(
                egui::Id::new("test-submit-local-copy"))).unwrap();
            assert!(!enabled);
            assert_eq!(rect,egui::Rect::NOTHING);
            // Upload completion is not a new local edit. Repeated Factory
            // observations must keep the integration wait instead of offering
            // another submission, including between subsequent transfers.
            app.local_copy_status.get_mut(&project).unwrap().auto_submit_at_ms=None;
            for phase in [wire::TargetPhase::Waiting,wire::TargetPhase::Waiting,
                wire::TargetPhase::Syncing,wire::TargetPhase::Waiting] {
                app.local_copy_status.get_mut(&project).unwrap().phase=phase;
                let output=frame(&mut app,size,vec![]);
                if phase==wire::TargetPhase::Waiting {
                    assert!(shows(&output,egui_phosphor::regular::CLOCK));
                    assert!(!shows(&output,egui_phosphor::regular::BOX_ARROW_UP));
                }
                assert!(shows(&output,if phase==wire::TargetPhase::Waiting {
                    crate::tr!("Warte auf Integration")
                } else {crate::tr!("Synchronisieren")}));
                assert!(!shows(&output,crate::tr!("Lokale Änderungen einreichen")));
                assert!(!shows(&output,crate::tr!("Jetzt direkt übernehmen")));
                let (rect,enabled)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,bool)>(
                    egui::Id::new("test-submit-local-copy"))).unwrap();
                assert_eq!((rect,enabled),(egui::Rect::NOTHING,false));
                let title=format!("Desktop ({})",factory_protocol::client_operating_system());
                let (_,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
                    egui::Id::new(("test-sync-tile",title.as_str())))).unwrap();
                assert_eq!(color,BLUE);
            }
            Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().head=Some("b".repeat(40));
            app.local_copy_status.get_mut(&project).unwrap().phase=wire::TargetPhase::Current;
            let output=frame(&mut app,size,vec![]);
            assert!(!shows(&output,crate::tr!("Warte auf Integration")));
            assert!(!shows(&output,crate::tr!("Lokale Änderungen einreichen")));
            // Only a genuinely new edit makes the submission action available.
            app.local_copy_status.get_mut(&project).unwrap().phase=wire::TargetPhase::LocalChanges;
            let output=frame(&mut app,size,vec![]);
            assert!(shows(&output,crate::tr!("Lokale Änderungen einreichen")));
        }
    }

    #[test]
    fn reintegration_is_the_same_intent_state_in_list_and_overview_even_if_source_runner_is_offline() {
        let mut app=fixture();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        // The reviewed source is historical, not a live execution waiting for
        // its offline Runner. Integration is queued independently of it.
        snapshot.commands[0].state=CommandState::Succeeded;
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
        let mut ticket=snapshot.tickets[0].clone();
        ticket.routing_note=INTEGRATION_WAITING_NOTE.into();
        ticket.status = TicketState::IntegrationQueued;
        for runner in &mut snapshot.runners {runner.connection=ConnectionState::Unreachable;}
        assert_eq!(crate::model::task_display_status(snapshot,&ticket),crate::tr!("Wartet auf Integration"));
        assert_eq!(crate::overview::intent_status_label(snapshot,&ticket),crate::tr!("Wartet auf Integration"));
    }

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

    #[test]
    fn validation_and_repairs_report_actual_work_wait_or_failure_without_changing_factory_reference() {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        for phase in ["queued","running","failed","script_error","interrupted","succeeded"] {
            for repair in ["pending","accepted","failed","succeeded",""] {
                let activity=&mut Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integration;
                *activity=wire::IntegrationActivity {waiting:7,working:true,blocked:true,
                    check:Some(wire::IntegrationCheck {integration:380,state:phase.into(),exit_code:Some(1),
                        repair_command:Some(CommandId::new()),repair_role:Some("merger".into()),repair_state:Some(repair.into())})};
                let expected=match (phase,repair) {
                    ("running",_) | ("failed"|"script_error","accepted")=>Status::Syncing,
                    ("queued",_) | ("failed"|"script_error","pending")=>Status::IntegrationWaiting,
                    ("failed"|"script_error",_)=>Status::CheckFailed,
                    _=>Status::Current,
                };
                assert_eq!(summary(&app),expected,"{phase}/{repair}");
                for size in [egui::vec2(820.0,720.0),egui::vec2(1440.0,1000.0)] {
                    let output=frame(&mut app,size,vec![]);
                    let (tile,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
                        egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
                    assert_eq!(color,GREEN,"{phase}/{repair}");
                    assert!(!shows(&output,crate::tr!("Git-Projektabgleich läuft")));
                    assert!(!shows(&output,crate::tr!("Projektprüfung läuft")));
                    assert!(!shows(&output,crate::tr!("Projektprüfung fehlgeschlagen")));
                    assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(text)
                        if tile.contains(text.pos) && text.galley.job.text==egui_phosphor::regular::GEAR_SIX)));
                }
            }
        }
        // The Integrator still provides access to validation and its log.
        let button=app.backend.context().data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-header-integrator"))).unwrap();
        frame(&mut app,egui::vec2(820.0,720.0),crate::tests::click_events(button.center()));
        assert!(app.active_tab>0);
        assert!(app.tabs[app.active_tab-1].merger);
        assert_eq!(app.tabs[app.active_tab-1].project,project);
        assert_eq!(app.backend.context().data(|d| d.get_temp::<(ProjectId, u64)>(egui::Id::new("validation-log-project"))),
            Some((project, 380)));
    }

    #[test]
    fn pending_local_checkout_keeps_navigation_status_without_the_top_warning() {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        app.local_copy_status.insert(project,wire::TargetReport {auto_submit_at_ms:None,
            name:"Desktop".into(),path:"/checkout".into(),commit:Some("b".repeat(40)),
            phase:wire::TargetPhase::LocalChanges,
        });
        assert_eq!(summary(&app),Status::LocalChanges);
        for size in [egui::vec2(820.0,720.0),egui::vec2(1440.0,1000.0)] {
            for page in [Page::Tasks,Page::Synchronization] {
                app.set_page(page);
                app.query="kein Treffer".into();
                let output=frame(&mut app,size,vec![]);
                assert!(!shows(&output,crate::tr!("Abnahme bezieht sich auf den Factory-Stand, nicht auf die lokale Kopie.")));
                let menu=app.backend.context().data(|d|d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-project-navigation",Page::Synchronization)))).unwrap();
                assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                    if t.galley.job.text==crate::tr!("Lokale Kopie nicht synchron") && menu.contains(t.pos))));
                assert!(!shows(&output,crate::tr!("Lokale Kopie nicht synchron")));
                assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                    if t.galley.job.text==egui_phosphor::regular::BOX_ARROW_UP && menu.contains(t.pos))));
            }
        }
        app.local_copy_status.get_mut(&project).unwrap().commit=Some("a".repeat(40));
        assert_eq!(summary(&app),Status::LocalChanges);
        app.local_copy_status.get_mut(&project).unwrap().phase=wire::TargetPhase::Current;
        assert_eq!(summary(&app),Status::Current);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap()
            .local_targets=wire::LocalTargetActivity {waiting:1,local_changes:true,..Default::default()};
        assert_eq!(summary(&app),Status::LocalChanges,"Other desktops must also report the pending upload");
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
    fn personal_header_requires_a_matching_checkout_and_confirmed_factory_commit() {
        use crate::connection_info::SyncBar;
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        app.settings.local_copies.push(crate::persistence::LocalCopy {
            import_existing: false,
            server:format!("{}/", app.server.trim_end_matches('/')),project,path:"/checkout".into(),
        });
        assert_eq!(personal_status(&app, project).0, SyncBar::Technical);
        let head=app.snapshot.as_ref().unwrap().project_sync[&project].head.clone();
        app.header_presence = Some(crate::connection_info::HeaderPresence {
            activity: None,
            work: None,
            runners: vec![],
            projects: Some([(project, wire::HeaderProject { head: head.clone(), ..Default::default() })].into()),
        });
        let report=wire::TargetReport {auto_submit_at_ms:None,
            name:"Local".into(),path:"/checkout".into(),commit:head,phase:wire::TargetPhase::Current,
        };
        app.local_copy_status.insert(project,report.clone());
        assert_eq!(personal_status(&app, project).0, SyncBar::Current);
        assert_eq!(personal_status(&app, ProjectId::new()).0, SyncBar::Unknown);
        for (phase,expected) in [(wire::TargetPhase::LocalChanges,SyncBar::Action),
            (wire::TargetPhase::Syncing,SyncBar::Syncing),(wire::TargetPhase::Unavailable,SyncBar::Failed)] {
            app.local_copy_status.get_mut(&project).unwrap().phase=phase;
            assert_eq!(personal_status(&app, project).0,expected);
        }
        app.local_copy_status.insert(project,wire::TargetReport {path:"/stale".into(),..report.clone()});
        assert_eq!(personal_status(&app, project).0, SyncBar::Technical);
        app.local_copy_status.insert(project,wire::TargetReport {commit:Some("f".repeat(40)),..report});
        assert_eq!(personal_status(&app, project).0, SyncBar::Technical);
    }

    #[test]
    fn project_sync_status_requires_receipts_and_prioritizes_live_recovery_over_old_errors() {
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
        assert_eq!(summary(&app), Status::Syncing);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap().syncing=false;
        assert_eq!(summary(&app), Status::Retrying);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().blocked.clear();
        app.online = false;
        assert_eq!(summary(&app), Status::Offline);
    }

    #[test]
    fn sync_view_precedes_agents_and_repairs_all_in_one_request_without_render_side_effects() {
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
            assert!(nav(Page::ProjectActivity).top() > nav(Page::Synchronization).bottom());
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
            assert_eq!(blocked_button, egui::Rect::NOTHING);
            assert_eq!(occurrences(&frame(&mut app, size, vec![]), Progress::Submitting.reason()), 1,
                "Only the progress message remains; unavailable actions are hidden");
            assert_eq!(app.settings.pending.len(), 1, "Do not duplicate an in-flight bulk repair");
        }
    }

    #[test]
    fn offline_runner_waits_for_runner_initiated_connection_without_connect_action() {
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
            for pending in [false, true] {
                let mut app = fixture();
                let project = app.settings.project.unwrap();
                let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
                let runner = snapshot.runners[0].id;
                snapshot.runners[0].connection = ConnectionState::Unreachable;
                if pending {
                    snapshot.project_sync.get_mut(&project).unwrap().repairs
                        .insert(runner.to_string(), RequestId::new());
                }
                for _ in 0..3 {
                    let output = frame(&mut app, size, vec![]);
                    assert!(shows(&output, Status::Offline.runner_label()));
                    assert!(!shows(&output, "Runner verbinden"));
                    assert!(!shows(&output, "Connect runner"));
                }
                assert_eq!(app.page(), Page::Synchronization);
                assert!(app.settings.pending.is_empty(), "Waiting for a runner must not send requests");
            }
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
        assert_eq!(summary(&app), Status::Current);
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
    fn old_runners_hide_unavailable_repairs_without_sending_unsafe_fallbacks() {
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
        assert_eq!(button,egui::Rect::NOTHING);
        let output=frame(&mut app,size,vec![]);
        assert!(!shows(&output,crate::tr!("Factory-Stand übernehmen")));
        assert!(app.settings.pending.is_empty());
    }

    #[test]
    fn sync_menu_stays_green_in_intents_and_sync_with_offline_runner_history() {
        assert_eq!(Status::Offline.runner_label(),crate::tr!("Synchronisation wartet auf Runner-Verbindung"));
        assert_eq!(Status::Offline.color(), MUTED);
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let offline = RunnerId::new();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
        let mut state = snapshot.project_sync.remove(&project).unwrap();
        state.blocked.insert(offline.to_string(), "Earlier Git attempt".into());
        state.repairs.insert(offline.to_string(), RequestId::new());
        let mut view = wire::StatusView { boot_id: snapshot.boot_id, state: Some(state), runners: snapshot.runners.clone(), runner_checkouts:vec![], requires_input: false, comparison: None };
        for runner in &mut snapshot.runners { runner.project_sync_status.clear(); }
        app.sync_status.scope = scope(&app);
        receive_status(&mut app, project, 0, Some(view.clone()));
        assert!(rows(&app, project).iter().any(|r|
            r.id == offline && r.pending && r.status == Status::Offline));

        for (page, filter) in [(Page::Tasks, 0), (Page::Tasks, 2), (Page::Synchronization, 0)] {
            app.set_page(page);
            app.task_filter = filter;
            let output = frame(&mut app, egui::vec2(1440.0, 1000.0), vec![]);
            if page == Page::Synchronization {
                assert!(shows(&output,crate::tr!("Synchronisation wartet auf Runner-Verbindung")));
                assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                    if t.galley.job.text == egui_phosphor::regular::CLOUD_SLASH
                        && t.fallback_color == MUTED)));
            }
            let menu = app.backend.context().data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-project-navigation", Page::Synchronization)))).unwrap();
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.job.text == egui_phosphor::regular::CHECK_CIRCLE && t.fallback_color == GREEN
                    && menu.contains(t.pos))), "{page:?}, filter {filter}");
        }

        view.runners[0].project_sync_status.get_mut(&project).unwrap().confirmed = false;
        receive_status(&mut app, project, 0, Some(view.clone()));
        assert_eq!(summary(&app), Status::Unknown, "Online runners need a current receipt");
        view.requires_input = true;
        view.state.as_mut().unwrap().integration.working = true;
        receive_status(&mut app, project, 0, Some(view.clone()));
        assert_eq!(summary(&app), Status::Unknown, "Merger input must not override checkout status");
        view.requires_input = false;
        view.state.as_mut().unwrap().integration.working = false;
        view.runners.clear();
        view.state.as_mut().unwrap().head = None;
        receive_status(&mut app, project, 0, Some(view));
        assert_eq!(summary(&app), Status::Unknown, "A missing Factory head is not green");
    }

    #[test]
    fn menu_uses_check_clock_warning_and_upload_for_the_actual_project_status() {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let ctx = app.backend.context().clone();
        let draw = |app: &App, time| {
            let output = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(navigation(ui, app, false).rect.height(), design::LIST_ROW_HEIGHT);
                });
            });
            assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.job.text == summary(app).label())));
            output
        };
        let contains = |output: &egui::FullOutput, icon: &str, color| output.shapes.iter().any(|s|
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text == icon && t.fallback_color == color));
        assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CHECK_CIRCLE, GREEN));
        let warning = egui_phosphor::regular::WARNING_CIRCLE;
        app.local_copy_status.insert(project, wire::TargetReport {auto_submit_at_ms:None,
            name: "Desktop".into(), path: "/checkout".into(), commit: Some("b".repeat(40)),
            phase: wire::TargetPhase::LocalChanges,
        });
        assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::BOX_ARROW_UP, AMBER));
        app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Unavailable;
        assert!(contains(&draw(&app, 0.0), warning, crate::app::PURPLE));
        app.local_copy_status.remove(&project);

        let targets = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets;
        *targets = wire::LocalTargetActivity {waiting: 1, ..Default::default()};
        assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CLOCK, AMBER));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets = Default::default();
        assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::CHECK_CIRCLE, GREEN));

        let targets = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets;
        *targets = wire::LocalTargetActivity {waiting: 1, local_changes: true, ..Default::default()};
        assert!(contains(&draw(&app, 0.0), egui_phosphor::regular::BOX_ARROW_UP, AMBER));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets.blocked = true;
        assert!(contains(&draw(&app, 0.0), warning, crate::app::PURPLE));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets = Default::default();

        let evidence = Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap();
        evidence.confirmed = false;
        evidence.syncing = true;
        let first = draw(&app, 0.0);
        assert!(contains(&first, egui_phosphor::regular::GEAR_SIX, BLUE));
        assert!(!contains(&first, egui_phosphor::regular::CLOCK, crate::app::PURPLE));
        let angle = |output: &egui::FullOutput| output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::GEAR_SIX => Some(t.angle),
            _ => None,
        });
        app.factory_flow.motion = true;
        let earlier = angle(&draw(&app, 0.2)).unwrap();
        assert!(angle(&draw(&app, 0.4)).unwrap() > earlier);
        app.factory_flow.motion = false;
        assert_eq!(angle(&draw(&app, 0.5)), Some(0.0));
        let runner = app.snapshot.as_ref().unwrap().runners[0].id;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(), "conflict".into());
        assert_eq!(summary(&app),Status::Syncing,"Live automatic work takes priority over an old retry diagnostic");
        assert!(!contains(&draw(&app, 0.6), egui_phosphor::regular::WARNING, RED));
    }

    #[test]
    fn sync_conflict_remains_an_error_while_unrelated_integration_work_runs() {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(wire::STATUS_CAPABILITY.into());
        let mut state = snapshot.project_sync.remove(&project).unwrap();
        state.conflict.push("b".repeat(40));
        state.integration.blocked = true;
        let mut view = wire::StatusView {
            boot_id: snapshot.boot_id, state: Some(state), runners: snapshot.runners.clone(),
            runner_checkouts:vec![], requires_input: false, comparison: None,
        };
        app.sync_status.scope = scope(&app);
        receive_status(&mut app, project, 0, Some(view.clone()));
        assert_eq!(summary(&app), Status::Retrying);
        for (phase, repair) in [("running", None), ("failed", Some("accepted"))] {
            view.state.as_mut().unwrap().integration.check = Some(wire::IntegrationCheck {
                integration: 1143, state: phase.into(), exit_code: None,
                repair_command: None, repair_role: None, repair_state: repair.map(str::to_owned),
            });
            receive_status(&mut app, project, 0, Some(view.clone()));
            assert_eq!(summary(&app), Status::Retrying);
            let ctx = app.backend.context().clone();
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| { navigation(ui, &app, false); });
            });
            assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.job.text == egui_phosphor::regular::WARNING_CIRCLE && t.fallback_color == RED)));
        }
        view.requires_input = true;
        receive_status(&mut app, project, 0, Some(view));
        assert_eq!(summary(&app), Status::Retrying);
    }

    #[test]
    fn user_blockers_take_priority_but_automatic_retries_do_not_hide_sync() {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        app.local_copy_status.insert(project, wire::TargetReport {auto_submit_at_ms:None,
            name: "Desktop".into(), path: "/checkout".into(), commit: Some("b".repeat(40)),
            phase: wire::TargetPhase::LocalChanges,
        });
        assert_eq!(summary(&app), Status::LocalChanges);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integration.waiting = 1;
        assert_eq!(summary(&app), Status::LocalChanges);
        let state = Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap();
        state.integration.working = true;
        assert_eq!(summary(&app), Status::LocalChanges);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().integration.blocked = true;
        assert_eq!(summary(&app), Status::LocalChanges);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).project_sync.get_mut(&project).unwrap().local_targets.blocked = true;
        assert_eq!(summary(&app), Status::NeedsInput);
        assert_eq!(Status::NeedsInput.color(), crate::app::PURPLE);
        assert_eq!(Status::Retrying.color(), RED);
        assert_eq!(Status::Syncing.color(), BLUE);
        assert_eq!(Status::LocalChanges.icon(), egui_phosphor::regular::BOX_ARROW_UP);
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.project_sync.get_mut(&project).unwrap().local_targets.blocked = false;
        snapshot.project_sync.get_mut(&project).unwrap().integration = Default::default();
        snapshot.runners[0].project_sync_status.get_mut(&project).unwrap().confirmed = false;
        assert_eq!(summary(&app), Status::LocalChanges, "A pending upload is more informative than a missing runner receipt");
        app.local_copy_status.get_mut(&project).unwrap().phase = wire::TargetPhase::Current;
        assert_eq!(summary(&app), Status::Unknown);
    }

    #[test]
    fn waiting_integration_is_not_sync_work_but_runner_errors_are_red() {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.extend([
            wire::INTEGRATION_CAPABILITY.into(),wire::FACTORY_MERGER_CAPABILITY.into(),wire::MAIN_DELIVERY_CAPABILITY.into()]);
        snapshot.project_sync.get_mut(&project).unwrap().integration=
            wire::IntegrationActivity {waiting:1,working:false,blocked:true,..Default::default()};
        let output=frame(&mut app,egui::vec2(1100.0,760.0),vec![]);
        let (_,color)=app.backend.context().data(|d|d.get_temp::<(egui::Rect,Color32)>(
            egui::Id::new(("test-sync-tile",crate::tr!("Projektstand"))))).unwrap();
        assert_eq!(color,GREEN);
        assert!(!shows(&output,crate::tr!("Wartet auf Integration")));
        assert_eq!(Status::Retrying.color(),RED);
        assert_eq!(Status::Queued.color(),AMBER);
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner=snapshot.runners[0].id;
        snapshot.project_sync.get_mut(&project).unwrap().blocked.insert(runner.to_string(),"Earlier Git attempt".into());
        assert_eq!(rows(&app,project)[0].status,Status::Retrying);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection=ConnectionState::Unreachable;
        assert_eq!(rows(&app,project)[0].status,Status::Offline);
    }

    #[test]
    fn queued_repair_does_not_claim_running_sync_work() {
        let mut app=fixture();
        let project=app.settings.project.unwrap();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner=snapshot.runners[0].id;
        snapshot.project_sync.get_mut(&project).unwrap().repairs.insert(runner.to_string(),RequestId::new());
        assert_eq!(summary(&app),Status::Queued);
        assert!(!progress(&app,project,&rows(&app,project)).unwrap().working());
        assert!(!Progress::Reconciling.working());
        assert_eq!(Progress::Runners {running:0,waiting:1}.reason(),crate::tr!("Warte auf Runner-Start für Sync-Reparatur."));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].project_sync_status.get_mut(&project).unwrap().syncing=true;
        assert_eq!(summary(&app),Status::Syncing);
        assert!(progress(&app,project,&rows(&app,project)).unwrap().working());
    }
}
