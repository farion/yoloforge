//! Project-scoped synchronization and explicit, recoverable Factory-wins repair.
mod targets;
use targets::*;
use crate::{app::{App, ToastKind, AMBER, BLUE, GREEN, MUTED, RED}, backend::Failure, design, model::{Page, server_supports}, persistence::PendingWrite};
use egui::{Color32, RichText};
use factory_core::*;
use factory_protocol::{project_sync as wire, RunnerView, Snapshot};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

mod reads;
use reads::*;
pub(crate) use reads::{StatusRead,Details,poll_status,receive_status,state,has_runner,migrate_local_copy,receive_integrations,receive_targets};
#[cfg(test)]
#[path = "../tests/unit/project_sync_view/event_reads_tests.rs"]
mod event_reads_tests;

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
            (SyncBar::AutoSubmit,crate::tr!("Lokale Änderungen – warte auf automatische Übernahme")),
        wire::TargetPhase::LocalChanges=>(SyncBar::Action,crate::tr!("Lokale Änderungen einreichen")),
        wire::TargetPhase::Waiting if report.commit.is_some() => (SyncBar::Technical,crate::tr!("Warte auf Bestätigung des Commits durch die Factory.")),
        wire::TargetPhase::Waiting => (SyncBar::Technical,crate::tr!("Warte auf Git-Rückmeldung der GUI.")),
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
        return (crate::tr!("Warte auf Integration"), AMBER);
    }
    (crate::tr!("Bereit"), GREEN)
}

fn show_factory_head(ui: &mut egui::Ui, app: &mut App, snapshot: &Snapshot, state: &wire::State, confirmations: Option<&str>) {
    let supports_integration = server_supports(snapshot, wire::INTEGRATION_CAPABILITY);
    // Candidates, preparation and validation do not change the current reference.
    let waiting = !state.conflict.is_empty();
    let color = if !app.online {MUTED} else if waiting {AMBER}
        else if state.head.is_some() {GREEN} else {MUTED};
    let status = if !app.online {Status::Offline.label()}
        else if waiting {Status::Retrying.label()}
        else if state.head.is_some() {crate::tr!("Im Factory-Stand bestätigt")}
        else {crate::tr!("Wartet auf den ersten Factory-Referenzstand.")};
    design::sync_status_tile(ui, design::SyncTile {
        title: crate::tr!("Projektstand"), subtitle: confirmations, status,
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

pub(crate) fn local_target_removal(method: &str, path: &str) -> Option<(ProjectId, RequestId)> {
    if method != "DELETE" { return None; }
    let (project, desktop) = path.strip_prefix("/v1/projects/")?.split_once("/local-targets/")?;
    Some((project.parse().ok()?, desktop.parse().ok()?))
}

pub(crate) fn target_removed(app: &mut App, project: ProjectId, desktop: RequestId) {
    if let Some(page)=app.sync_status.view.as_mut()
        .filter(|_|app.sync_status.scope.is_some_and(|(_,_,id)|id==project)).and_then(|view|view.copies.as_mut()) {
        page.entries.retain(|entry|entry.desktop!=desktop);
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status { Retrying, CheckFailed, ConnectionWaiting, CheckoutWaiting, IntegrationWaiting, LocalChanges, AutoSubmit, LocalBehind, Syncing, Current, Offline, Queued, Unknown }

impl Status {
    fn runner_label(self) -> &'static str {
        if self == Self::Offline { crate::tr!("Offline") }
        else { self.label() }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Retrying => crate::tr!("Synchronisation blockiert"),
            Self::CheckFailed => crate::tr!("Integrationsprüfung fehlgeschlagen"),
            Self::IntegrationWaiting => crate::tr!("Warte auf Integration"),
            Self::CheckoutWaiting => crate::tr!("Warte auf Git-Rückmeldung"),
            Self::ConnectionWaiting => crate::tr!("Warte auf Verbindung"),
            Self::LocalChanges | Self::AutoSubmit => crate::tr!("Lokale Änderungen vorhanden"),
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
            Self::Retrying | Self::CheckFailed => RED,
            Self::LocalChanges => AMBER,
            Self::AutoSubmit | Self::Syncing | Self::Queued | Self::CheckoutWaiting | Self::IntegrationWaiting | Self::LocalBehind | Self::ConnectionWaiting => BLUE,
            Self::Unknown | Self::Offline => MUTED,
            Self::Current => GREEN,
        }
    }
    fn icon(self) -> &'static str {
        use egui_phosphor::regular as icons;
        match self {
            Self::Retrying | Self::CheckFailed => icons::WARNING_CIRCLE, Self::Current => icons::CHECK_CIRCLE,
            Self::Syncing => icons::GEAR_SIX,
            Self::LocalChanges | Self::AutoSubmit => icons::BOX_ARROW_UP,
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
                applied: state.observed.get(&format!("{raw}/cache")).cloned()
                    .or_else(||state.observed.iter().find(|(source,_)|source.starts_with(&format!("{raw}/")))
                        .map(|(_,oid)|oid.clone())),
                error: state.blocked.get(raw).cloned(),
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
    result.sort_by_cached_key(|r| (r.name.to_lowercase().encode_utf16().collect::<Vec<_>>(), r.id));
    result
}

fn repair_path(project: ProjectId) -> String {
    format!("/v1/projects/{project}/sync-repair")
}

fn auto_submit_scheduled(checkout: &wire::RunnerCheckout) -> bool {
    checkout.report.phase == wire::TargetPhase::LocalChanges && checkout.report.auto_submit_at_ms.is_some()
        && checkout.request.is_none() && checkout.error.is_none()
}

pub(crate) fn runner_auto_submit(app: &App, project: ProjectId, runner: RunnerId) -> bool {
    current_view(app, project).is_some_and(|view| view.runner_checkouts.iter()
        .any(|checkout| checkout.runner == runner && auto_submit_scheduled(checkout)))
}

fn runner_status(row: &Row, checkout: Option<&wire::RunnerCheckout>) -> Status {
    if !row.connected { return Status::Offline; }
    let Some(checkout) = checkout else { return row.status; };
    if row.error.is_none() && checkout.error.is_some() && checkout.report.phase==wire::TargetPhase::Waiting {
        return Status::ConnectionWaiting;
    }
    if row.error.is_some() || checkout.error.is_some() { return Status::Retrying; }
    // Neither receipt may hide active work or an outstanding repair.
    if row.status == Status::Syncing || checkout.report.phase == wire::TargetPhase::Syncing {
        return Status::Syncing;
    }
    if row.pending { return Status::Queued; }
    if checkout.request.is_some() { return Status::Queued; }
    match checkout.report.phase {
        wire::TargetPhase::Current => row.status,
        wire::TargetPhase::LocalChanges if auto_submit_scheduled(checkout) => Status::AutoSubmit,
        wire::TargetPhase::LocalChanges => Status::LocalChanges,
        wire::TargetPhase::Waiting => Status::CheckoutWaiting,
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
    if checkout.error.is_some() {return None;}
    if checkout.request.is_some() && checkout.report.phase != wire::TargetPhase::Syncing {
        return Some(if connected { crate::tr!("Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners.") }
            else { crate::tr!("Übernahme eingereiht; startet nach Wiederverbindung des Runners.") });
    }
    if checkout.report.phase == wire::TargetPhase::Waiting && head.is_none() {
        return Some(crate::tr!("Wartet auf den ersten Factory-Referenzstand."));
    }
    if checkout.report.phase == wire::TargetPhase::Waiting {
        return Some(if checkout.report.commit.is_some() {
            crate::tr!("Warte auf Bestätigung des Commits durch die Factory.")
        } else {
            crate::tr!("Warte auf Git-Rückmeldung des Runners.")
        });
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
    let targets: Vec<_> = state.map_or_else(Vec::new, |state| local_targets(app, project).iter()
        .map(|target| target_status(target, state, target_connected(app,target))).collect());
    // Reduce only the statuses rendered by the detail view. Cached aggregate
    // counters and unregistered local reports are not additional hidden rows.
    if let Some(progress) = progress(app, project, &rows) {
        return if progress.working() { Status::Syncing } else { Status::Queued };
    }
    if rows.iter().any(|r|r.status==Status::Syncing)
        || targets.contains(&Status::Syncing) { return Status::Syncing; }
    if state.is_some_and(|s| !s.conflict.is_empty())
        || rows.iter().any(|r| r.status == Status::Retrying)
          || targets.contains(&Status::Retrying) { return Status::Retrying; }
    if rows.iter().any(|row|row.status==Status::ConnectionWaiting) {return Status::ConnectionWaiting;}
    if rows.iter().any(|row| row.connected && row.status == Status::Queued) { return Status::Queued; }
    // A concrete pending upload is more informative than a passive checkout wait.
    if targets.contains(&Status::LocalChanges)
        || rows.iter().any(|row|row.status==Status::LocalChanges) { return Status::LocalChanges; }
    if targets.contains(&Status::AutoSubmit)
        || rows.iter().any(|row|row.status==Status::AutoSubmit) { return Status::AutoSubmit; }
    if targets.contains(&Status::CheckoutWaiting)
        || rows.iter().any(|row| row.status == Status::CheckoutWaiting) {
        return Status::CheckoutWaiting;
    }
    if rows.iter().any(|row| row.connected && row.status == Status::Unknown) { return Status::Unknown; }
    if targets.contains(&Status::LocalBehind) {return Status::LocalBehind;}
    // Historical offline rows (including queued repairs) belong in the detail
    // view, not in the health of the checkouts that can currently sync.
    if state.is_some_and(|s| s.head.is_some()) && rows.iter().filter(|r| r.connected).all(|r| r.status == Status::Current) {
        return Status::Current;
    }
    Status::Unknown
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
            ui.label(RichText::new(egui_phosphor::regular::CLOCK).color(BLUE));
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
    let (integrations,targets) = detail_endpoints(&snapshot);
    let endpoints=(integrations,targets && current_view(app,project).is_none_or(|view|view.copies.is_none()));
    if app.sync_details.source_cursor!=Some(sync_cursor(project,app.navigation_counts.as_ref(),snapshot.event_cursor)) {
        app.sync_details.refresh=true;
    }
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
    let targets: Vec<_> = rows.iter().filter(|r| r.connected && r.status != Status::Current && !r.pending && r.supported).map(|r| r.id).collect();
    let all_blocker = common_blocker
        .or((!state.conflict.is_empty()).then_some(crate::tr!("Zuerst einen Projektstand auswählen.")))
        .or(rows.iter().any(|r| r.connected && r.status != Status::Current && !r.supported)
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
        let confirmations = confirmation_progress(app, project, state, &rows);
        show_factory_head(ui, app, snapshot, state, confirmations.as_deref());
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
            let submitting = checkout_write(app, project, row.id).filter(|_|row.connected).map(|write|
                (checkout_write_reason(app, write), app.in_flight.contains(&write.id)));
            let status = if submitting.is_some() { Status::Syncing } else { runner_status(&row, checkout) };
            let commit = checkout.and_then(|checkout|checkout.report.commit.as_deref()).or(row.applied.as_deref());
            let distance = if row.connected {distance_label(state, commit, comparison.as_ref())} else {String::new()};
            let response = ui.push_id(row.id, |ui| design::sync_status_tile(ui, design::SyncTile {
                title: &row.name, subtitle: Some(&subtitle), status: submitting.map_or(status.runner_label(), |(reason, _)| reason),
                icon: if submitting.is_some_and(|(_, working)| !working) { egui_phosphor::regular::CLOCK } else { status.icon() },
                color: status.color(), working: submitting.map_or(status == Status::Syncing, |(_, working)| working), clickable: true,
                commit, distance: Some(&distance),
            }, |ui| {
                if let Some(checkout) = checkout.filter(|_|row.connected) {
                    if let Some(error) = &checkout.error {
                        ui.label(RichText::new(error).size(design::LIST_CARD_DETAIL_SIZE).color(RED));
                    }
                    let reason = submitting.map(|(reason, _)| reason)
                        .or_else(|| checkout_wait_reason(checkout, row.connected, state.head.as_deref()));
                    if let Some(reason) = reason {
                        ui.label(RichText::new(reason).size(design::LIST_CARD_DETAIL_SIZE));
                    }
                    if checkout.seen_ms > 0 && matches!(status, Status::CheckoutWaiting | Status::Syncing | Status::Queued) {
                        ui.label(RichText::new(crate::tr!("Letzte Git-Meldung: {}",crate::model::timestamp(checkout.seen_ms)))
                            .size(design::LIST_CARD_DETAIL_SIZE).color(MUTED));
                    }
                    if let Some(due) = checkout.report.auto_submit_at_ms.filter(|_| status == Status::AutoSubmit) {
                        ui.label(RichText::new(local_countdown(due, crate::overview::now_ms()))
                            .size(design::LIST_CARD_DETAIL_SIZE).color(status.color()));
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
                if row.connected {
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
#[path = "../tests/unit/project_sync_view/tests.rs"]
mod tests;
