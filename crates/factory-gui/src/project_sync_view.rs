//! Project-scoped synchronization and explicit, recoverable Factory-wins repair.
mod targets;
use crate::{
    app::{App, ToastKind, AMBER, BLUE, GREEN, MUTED, RED},
    backend::Failure,
    design,
    model::{server_supports, Page},
    persistence::PendingWrite,
};
use egui::{Color32, RichText};
use factory_core::*;
use factory_protocol::{project_sync as wire, RunnerView, Snapshot};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use targets::*;

mod reads;
use reads::*;
pub(crate) use reads::{
    has_runner, migrate_local_copy, poll_status, receive_integrations, receive_status,
    receive_targets, state, Details, StatusRead,
};
#[cfg(test)]
#[path = "../tests/unit/project_sync_view/event_reads_tests.rs"]
mod event_reads_tests;

fn show_read_error(ui: &mut egui::Ui, online: bool, label: &str, error: &str) {
    let next = if online {
        crate::tr!("Der Abruf wird wiederholt.")
    } else {
        crate::tr!("Offline · Warte auf Verbindung")
    };
    ui.colored_label(AMBER, format!("{label} {next}"))
        .on_hover_text(error);
}

pub(crate) fn personal_status(
    app: &App,
    project: ProjectId,
) -> (crate::connection_info::SyncBar, &'static str) {
    use crate::connection_info::SyncBar;
    if !app.online {
        return (
            SyncBar::Unknown,
            crate::tr!("Offline · Warte auf Verbindung"),
        );
    }
    app.settings
        .local_copies
        .iter()
        .find(|copy| {
            copy.project == project
                && copy.server.trim_end_matches('/') == app.server.trim_end_matches('/')
        })
        .map_or(
            (
                SyncBar::Unknown,
                crate::tr!("Keine lokale Kopie registriert"),
            ),
            |copy| personal_copy_status(app, copy),
        )
}

fn personal_copy_status(
    app: &App,
    copy: &crate::persistence::LocalCopy,
) -> (crate::connection_info::SyncBar, &'static str) {
    use crate::connection_info::SyncBar;
    let state = app
        .header_presence
        .as_ref()
        .and_then(|presence| presence.projects.as_ref())
        .and_then(|projects| projects.get(&copy.project));
    if state.is_some_and(|state| state.conflicted) {
        return (
            SyncBar::Action,
            crate::tr!(
                "Zuerst den widersprüchlichen Factory-Stand in der Projektsynchronisierung klären."
            ),
        );
    }
    let Some(report) = app
        .local_copy_status
        .get(&copy.project)
        .filter(|report| report.path == copy.path)
    else {
        return (SyncBar::Technical, crate::tr!("Abgleich ausstehend"));
    };
    match report.phase {
        wire::TargetPhase::Unavailable => (
            SyncBar::Failed,
            crate::tr!("Arbeitskopie nicht verfügbar. Pfad und bestätigten Git-Stand prüfen."),
        ),
        wire::TargetPhase::Syncing => (SyncBar::Syncing, crate::tr!("Sync läuft")),
        wire::TargetPhase::LocalChanges if report.auto_submit_at_ms.is_some() => (
            SyncBar::AutoSubmit,
            crate::tr!("Lokale Änderungen – warte auf automatische Übernahme"),
        ),
        wire::TargetPhase::LocalChanges => {
            (SyncBar::Action, crate::tr!("Lokale Änderungen einreichen"))
        }
        wire::TargetPhase::Waiting if report.commit.is_some() => (
            SyncBar::Technical,
            crate::tr!("Warte auf Bestätigung des Commits durch die Factory."),
        ),
        wire::TargetPhase::Waiting => (
            SyncBar::Technical,
            crate::tr!("Warte auf Git-Rückmeldung der GUI."),
        ),
        wire::TargetPhase::Current
            if report.commit.is_some()
                && report.commit.as_ref() == state.and_then(|state| state.head.as_ref()) =>
        {
            (SyncBar::Current, crate::tr!("Synchron"))
        }
        wire::TargetPhase::Current if state.and_then(|state| state.head.as_ref()).is_none() => {
            (SyncBar::Technical, crate::tr!("Abgleich ausstehend"))
        }
        _ => (
            SyncBar::Technical,
            crate::tr!("Lokale Kopie weicht vom Factory-Stand ab"),
        ),
    }
}

fn check_working(check: &wire::IntegrationCheck) -> bool {
    check.state == "running"
        || matches!(check.state.as_str(), "failed" | "script_error")
            && check.repair_state.as_deref() == Some("accepted")
}

fn check_status(check: &wire::IntegrationCheck) -> Option<Status> {
    if check_working(check) {
        return Some(Status::Syncing);
    }
    match check.state.as_str() {
        "failed" | "script_error" if check.repair_state.as_deref() == Some("pending") => {
            Some(Status::IntegrationWaiting)
        }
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
    Some(integrator_activity_status(
        activity,
        current_view(app, project).is_some_and(|view| view.requires_input),
    ))
}

fn integrator_activity_status(
    activity: &wire::IntegrationActivity,
    requires_input: bool,
) -> (&'static str, Color32) {
    if requires_input {
        return (crate::tr!("Eingabe erforderlich"), crate::app::PURPLE);
    }
    if let Some(status) = activity.check.as_ref().and_then(check_status) {
        if status != Status::Syncing {
            return (status.label(), status.color());
        }
    }
    let repairing = activity.check.as_ref().is_some_and(|check| {
        matches!(check.state.as_str(), "failed" | "script_error") && check_working(check)
    });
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

fn show_factory_head(
    ui: &mut egui::Ui,
    app: &mut App,
    snapshot: &Snapshot,
    state: &wire::State,
    confirmations: Option<&str>,
) {
    let supports_integration = server_supports(snapshot, wire::INTEGRATION_CAPABILITY);
    // Candidates, preparation and validation do not change the current reference.
    let waiting = !state.conflict.is_empty();
    let color = if !app.online {
        MUTED
    } else if waiting {
        AMBER
    } else if state.head.is_some() {
        GREEN
    } else {
        MUTED
    };
    let status = if !app.online {
        Status::Offline.label()
    } else if waiting {
        Status::Retrying.label()
    } else if state.head.is_some() {
        crate::tr!("Im Factory-Stand bestätigt")
    } else {
        crate::tr!("Wartet auf den ersten Factory-Referenzstand.")
    };
    design::sync_status_tile(
        ui,
        design::SyncTile {
            title: crate::tr!("Projektstand"),
            subtitle: confirmations,
            status,
            icon: if app.online {
                design::status_icon(color)
            } else {
                Status::Offline.icon()
            },
            color,
            working: false,
            clickable: false,
            commit: state.head.as_deref(),
            distance: Some(crate::tr!("Referenzstand")),
        },
        |ui| {
            if let Some(check) = state
                .integration
                .check
                .as_ref()
                .filter(|check| matches!(check.state.as_str(), "failed" | "script_error"))
            {
                let status = check_status(check).unwrap();
                ui.colored_label(
                    RED,
                    crate::tr!(
                        "Integrationsprüfung #{} fehlgeschlagen (Exitcode {}).",
                        check.integration,
                        check
                            .exit_code
                            .map_or_else(|| "—".into(), |code| code.to_string())
                    ),
                );
                ui.colored_label(status.color(), status.label());
            }
            if let Some(error) = &app.sync_details.integration_error {
                show_read_error(
                    ui,
                    app.online,
                    crate::tr!("Integrationsverlauf konnte nicht geladen werden."),
                    error,
                );
            }
            if waiting {
                ui.label(
                    RichText::new(status)
                        .size(design::LIST_CARD_DETAIL_SIZE)
                        .color(color),
                );
            }
            if supports_integration && !server_supports(snapshot, wire::FACTORY_MERGER_CAPABILITY) {
                ui.label(
                    RichText::new(crate::tr!(
                        "Factory und GUI für den Factory-internen Merger gemeinsam aktualisieren."
                    ))
                    .size(design::LIST_CARD_DETAIL_SIZE),
                );
            }
        },
    );
}

pub(crate) fn local_target_removal(method: &str, path: &str) -> Option<(ProjectId, RequestId)> {
    if method != "DELETE" {
        return None;
    }
    let (project, desktop) = path
        .strip_prefix("/v1/projects/")?
        .split_once("/local-targets/")?;
    Some((project.parse().ok()?, desktop.parse().ok()?))
}

pub(crate) fn target_removed(app: &mut App, project: ProjectId, desktop: RequestId) {
    if let Some(page) = app
        .sync_status
        .view
        .as_mut()
        .filter(|_| {
            app.sync_status
                .scope
                .is_some_and(|(_, _, id)| id == project)
        })
        .and_then(|view| view.copies.as_mut())
    {
        page.entries.retain(|entry| entry.desktop != desktop);
    }
    let details = &mut app.sync_details;
    if details.project != Some(project) {
        return;
    }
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
enum Status {
    Retrying,
    CheckFailed,
    ConnectionWaiting,
    CheckoutWaiting,
    IntegrationWaiting,
    LocalChanges,
    AutoSubmit,
    LocalBehind,
    Syncing,
    Current,
    Offline,
    Queued,
    Unknown,
}

impl Status {
    fn runner_label(self) -> &'static str {
        if self == Self::Offline {
            crate::tr!("Offline")
        } else {
            self.label()
        }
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
            Self::AutoSubmit
            | Self::Syncing
            | Self::Queued
            | Self::CheckoutWaiting
            | Self::IntegrationWaiting
            | Self::LocalBehind
            | Self::ConnectionWaiting => BLUE,
            Self::Unknown | Self::Offline => MUTED,
            Self::Current => GREEN,
        }
    }
    fn icon(self) -> &'static str {
        use egui_phosphor::regular as icons;
        match self {
            Self::Retrying | Self::CheckFailed => icons::WARNING_CIRCLE,
            Self::Current => icons::CHECK_CIRCLE,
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
    for runner in runner_rows(app, project)
        .iter()
        .filter(|r| !app.runner_removed(r.id))
    {
        if runner
            .capabilities
            .iter()
            .any(|c| c == wire::MERGER_WORKER_CAPABILITY)
        {
            continue;
        }
        let evidence = runner.project_sync_status.get(&project);
        let error = state
            .and_then(|s| s.blocked.get(&runner.id.to_string()))
            .cloned();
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
        } else if evidence.is_some_and(|s| {
            s.confirmed
                && s.applied.is_some()
                && s.applied.as_ref() == state.and_then(|s| s.head.as_ref())
        }) {
            Status::Current
        } else {
            Status::Unknown
        };
        result.insert(
            runner.id,
            Row {
                id: runner.id,
                name: runner.name.clone(),
                ip: runner.ip,
                status,
                applied: evidence.and_then(|s| s.applied.clone()),
                error,
                pending,
                connected,
                supported: runner
                    .capabilities
                    .iter()
                    .any(|c| c == wire::REPAIR_CAPABILITY),
            },
        );
    }
    // Keep an offline/expired source visible instead of turning its absence green.
    if let Some(state) = state {
        for raw in state
            .observed
            .keys()
            .filter_map(|s| s.split_once('/').map(|(r, _)| r))
            .chain(state.blocked.keys().map(String::as_str))
            .chain(state.repairs.keys().map(String::as_str))
        {
            let Ok(id) = raw.parse::<RunnerId>() else {
                continue;
            };
            if app.runner_removed(id) {
                continue;
            }
            result.entry(id).or_insert_with(|| Row {
                id,
                name: format!("Runner {id}"),
                ip: None,
                status: Status::Offline,
                applied: state
                    .observed
                    .get(&format!("{raw}/cache"))
                    .cloned()
                    .or_else(|| {
                        state
                            .observed
                            .iter()
                            .find(|(source, _)| source.starts_with(&format!("{raw}/")))
                            .map(|(_, oid)| oid.clone())
                    }),
                error: state.blocked.get(raw).cloned(),
                supported: true,
                pending: state.repairs.contains_key(raw),
                connected: false,
            });
        }
    }
    if let Some(view) = current_view(app, project) {
        for checkout in &view.runner_checkouts {
            if app.runner_removed(checkout.runner) {
                continue;
            }
            result.entry(checkout.runner).or_insert_with(|| Row {
                id: checkout.runner,
                name: checkout.report.name.clone(),
                ip: None,
                status: Status::Offline,
                applied: None,
                error: None,
                supported: false,
                pending: false,
                connected: false,
            });
        }
        for row in result.values_mut() {
            row.status = runner_status(
                row,
                view.runner_checkouts
                    .iter()
                    .find(|checkout| checkout.runner == row.id),
            );
        }
    }
    let mut result: Vec<_> = result.into_values().collect();
    result.sort_by_cached_key(|r| {
        (
            r.name.to_lowercase().encode_utf16().collect::<Vec<_>>(),
            r.id,
        )
    });
    result
}

fn repair_path(project: ProjectId) -> String {
    format!("/v1/projects/{project}/sync-repair")
}

fn auto_submit_scheduled(checkout: &wire::RunnerCheckout) -> bool {
    checkout.report.phase == wire::TargetPhase::LocalChanges
        && checkout.report.auto_submit_at_ms.is_some()
        && checkout.request.is_none()
        && checkout.error.is_none()
}

pub(crate) fn runner_auto_submit(app: &App, project: ProjectId, runner: RunnerId) -> bool {
    current_view(app, project).is_some_and(|view| {
        view.runner_checkouts
            .iter()
            .any(|checkout| checkout.runner == runner && auto_submit_scheduled(checkout))
    })
}

fn runner_status(row: &Row, checkout: Option<&wire::RunnerCheckout>) -> Status {
    if !row.connected {
        return Status::Offline;
    }
    let Some(checkout) = checkout else {
        return row.status;
    };
    if row.error.is_none()
        && checkout.error.is_some()
        && checkout.report.phase == wire::TargetPhase::Waiting
    {
        return Status::ConnectionWaiting;
    }
    if row.error.is_some() || checkout.error.is_some() {
        return Status::Retrying;
    }
    // Neither receipt may hide active work or an outstanding repair.
    if row.status == Status::Syncing || checkout.report.phase == wire::TargetPhase::Syncing {
        return Status::Syncing;
    }
    if row.pending {
        return Status::Queued;
    }
    if checkout.request.is_some() {
        return Status::Queued;
    }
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
    checkout.request.is_none()
        && matches!(
            checkout.report.phase,
            wire::TargetPhase::LocalChanges | wire::TargetPhase::Unavailable
        )
}

fn checkout_path(project: ProjectId, runner: RunnerId) -> String {
    format!("/v1/projects/{project}/runner-checkouts/{runner}/integrate")
}

fn checkout_write<'a>(
    app: &'a App,
    project: ProjectId,
    runner: RunnerId,
) -> Option<&'a PendingWrite> {
    let path = checkout_path(project, runner);
    app.settings
        .pending
        .iter()
        .find(|write| write.server == app.server && write.path == path)
}

fn checkout_write_reason(app: &App, write: &PendingWrite) -> &'static str {
    if app.in_flight.contains(&write.id) {
        crate::tr!("Die Übernahme wird an die Factory übermittelt.")
    } else {
        crate::tr!("Die gespeicherte Übernahme wartet auf die Verbindung zur Factory.")
    }
}

fn checkout_wait_reason(
    checkout: &wire::RunnerCheckout,
    connected: bool,
    head: Option<&str>,
) -> Option<&'static str> {
    if checkout.error.is_some() {
        return None;
    }
    if checkout.request.is_some() && checkout.report.phase != wire::TargetPhase::Syncing {
        return Some(if connected {
            crate::tr!("Übernahme eingereiht; wartet auf den Hintergrund-Sync des Runners.")
        } else {
            crate::tr!("Übernahme eingereiht; startet nach Wiederverbindung des Runners.")
        });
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
    app.settings
        .pending
        .iter()
        .find(|r| r.path == path && r.server == app.server)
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
            Self::Runners { running: 0, .. } => {
                crate::tr!("Warte auf Runner-Start für Sync-Reparatur.")
            }
            Self::Runners { .. } => crate::tr!("Die Sync-Reparatur läuft."),
        }
    }
}

fn progress(app: &App, project: ProjectId, rows: &[Row]) -> Option<Progress> {
    if let Some(write) = pending_write(app, project) {
        return Some(if app.in_flight.contains(&write.id) {
            Progress::Submitting
        } else {
            Progress::Reconciling
        });
    }
    let running = rows
        .iter()
        .filter(|row| row.pending && row.status == Status::Syncing)
        .count();
    let waiting = rows
        .iter()
        .filter(|row| row.pending && row.status == Status::Queued)
        .count();
    (running + waiting > 0).then_some(Progress::Runners { running, waiting })
}

mod navigation;
#[cfg(test)]
use navigation::summary;
pub(crate) use navigation::{navigation, rail_indicator};

fn request(
    app: &mut App,
    project: ProjectId,
    revision: u64,
    runners: Vec<RunnerId>,
    selected: Option<String>,
) {
    if pending_write(app, project).is_none() {
        app.write(
            crate::tr!("Sync-Reparatur einreihen"),
            "POST",
            repair_path(project),
            serde_json::json!(wire::Repair {
                request_id: RequestId::new(),
                revision,
                runners,
                selected
            }),
        );
        let ctx = app.backend.context();
        ctx.request_discard("show sync repair progress in the click frame");
        ctx.request_repaint();
    }
}

pub(crate) fn write_response(
    app: &mut App,
    id: u64,
    project: Option<ProjectId>,
    result: &Result<serde_json::Value, Failure>,
) {
    if let Some((project, runner, request)) = app
        .settings
        .pending
        .iter()
        .find(|write| write.id == id && write.server == app.server && write.method == "POST")
        .and_then(|write| {
            let parts: Vec<_> = write.path.split('/').collect();
            if parts.len() != 7
                || parts[1] != "v1"
                || parts[2] != "projects"
                || parts[4] != "runner-checkouts"
                || parts[6] != "integrate"
            {
                return None;
            }
            Some((
                parts[3].parse::<ProjectId>().ok()?,
                parts[5].parse::<RunnerId>().ok()?,
                serde_json::from_value::<wire::CheckoutRequest>(write.body.clone())
                    .ok()?
                    .request_id,
            ))
        })
    {
        if result.is_ok()
            && app.sync_status.scope == scope(app)
            && app
                .sync_status
                .scope
                .is_some_and(|(_, _, selected)| selected == project)
        {
            // Admission confirms the durable request, not completion of the sync.
            if let Some(checkout) = app.sync_status.view.as_mut().and_then(|view| {
                view.runner_checkouts
                    .iter_mut()
                    .find(|checkout| checkout.runner == runner)
            }) {
                checkout.request = Some(request);
            }
            // A read started before admission must not restore the old action.
            app.sync_status.request = app.sync_status.request.wrapping_add(1);
            app.sync_status.loading = false;
            app.sync_status.polled = None;
        }
        return;
    }
    let Some(project) =
        project.filter(|project| pending_write(app, *project).is_some_and(|write| write.id == id))
    else {
        return;
    };
    match result {
        Ok(value) => {
            // Pull fresh receipts through the independent read after a write.
            app.sync_status.polled = None;
            // The admission receipt can arrive before the polling snapshot.
            if let Ok(state) = serde_json::from_value::<wire::State>(value.clone()) {
                if current_view(app, project).is_some() {
                    let view = app.sync_status.view.as_mut().unwrap();
                    if view
                        .state
                        .as_ref()
                        .is_none_or(|old| old.revision < state.revision)
                    {
                        view.state = Some(state);
                    }
                    return;
                }
                let Some(snapshot) = &mut app.snapshot else {
                    return;
                };
                if snapshot
                    .project_sync
                    .get(&project)
                    .is_none_or(|old| old.revision < state.revision)
                {
                    std::sync::Arc::make_mut(snapshot)
                        .project_sync
                        .insert(project, state);
                }
            }
        }
        Err(error) if !error.uncertain => {
            app.action_errors
                .push((crate::overview::now_ms(), error.message.clone()));
            app.project_notice(
                ToastKind::Error,
                Some(project),
                crate::tr!("Sync-Reparatur konnte nicht eingereiht werden. Details stehen im Log."),
            );
        }
        Err(_) => {} // The durable request remains queued for automatic reconciliation.
    }
}

mod panel;
pub(crate) use panel::show;

#[cfg(test)]
#[path = "../tests/unit/project_sync_view/tests.rs"]
mod tests;
