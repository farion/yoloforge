//! Synchronization read state and request lifecycle.
use super::*;

pub(super) const DETAIL_POLL_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(crate) struct StatusRead {
    pub(super) scope: Option<(u64, BootId, ProjectId)>,
    pub(super) request: u64,
    pub(super) loading: bool,
    pub(super) failed: bool,
    pub(super) polled: Option<std::time::Instant>,
    pub(super) view: Option<wire::StatusView>,
    pub(super) source: Option<(u64, bool)>,
}

impl StatusRead {
    pub(super) fn read_delay(&self, source: (u64, bool), now: Instant) -> Option<Duration> {
        if self.loading {
            return None;
        }
        if self.source != Some(source) || self.polled.is_none() {
            return Some(Duration::ZERO);
        }
        self.failed.then(|| {
            DETAIL_POLL_INTERVAL.saturating_sub(now.saturating_duration_since(self.polled.unwrap()))
        })
    }
}

pub(super) fn scope(app: &App) -> Option<(u64, BootId, ProjectId)> {
    let snapshot = app.snapshot.as_deref()?;
    server_supports(snapshot, wire::STATUS_CAPABILITY).then_some((
        app.backend.generation,
        snapshot.boot_id,
        app.settings.project?,
    ))
}

pub(super) fn sync_cursor(
    project: ProjectId,
    navigation: Option<&factory_protocol::desktop_reads::NavigationCounts>,
    fallback: u64,
) -> u64 {
    navigation
        .filter(|n| n.project_id == project)
        .and_then(|n| n.sync_revision)
        .unwrap_or(fallback)
}

pub(crate) fn poll_status(app: &mut App, ctx: &egui::Context) {
    let scope = scope(app);
    let revision = scope.map_or(0, |(_, _, project)| {
        sync_cursor(
            project,
            app.navigation_counts.as_ref(),
            app.snapshot
                .as_ref()
                .map_or(0, |snapshot| snapshot.event_cursor),
        )
    });
    let source = (
        revision,
        app.active_tab == 0 && app.settings.page == Page::Synchronization,
    );
    let read = &mut app.sync_status;
    if read.scope != scope {
        *read = StatusRead {
            scope,
            request: read.request,
            ..Default::default()
        };
    }
    let Some((_, _, project)) = scope.filter(|_| app.online && app.backend.is_connected()) else {
        return;
    };
    if let Some(remaining) = read.read_delay(source, Instant::now()) {
        if remaining.is_zero() {
            read.request = read.request.wrapping_add(1);
            read.loading = true;
            read.source = Some(source);
            app.backend
                .project_sync_status(project, read.request, source.1);
        } else {
            ctx.request_repaint_after(remaining);
        }
    }
}

pub(crate) fn receive_status(
    app: &mut App,
    project: ProjectId,
    request: u64,
    view: Option<wire::StatusView>,
) {
    let active = scope(app);
    let read = &mut app.sync_status;
    if read.request != request
        || read.scope != active
        || !active.is_some_and(|(_, _, id)| id == project)
    {
        return;
    }
    read.loading = false;
    read.polled = Some(std::time::Instant::now());
    let view = view.filter(|view| active.is_some_and(|(_, boot, _)| view.boot_id == boot));
    read.failed = view.is_none();
    if let Some(mut view) = view {
        if let Some(newer) = read
            .view
            .as_ref()
            .and_then(|old| old.state.as_ref())
            .filter(|old| {
                view.state
                    .as_ref()
                    .is_some_and(|state| old.revision > state.revision)
            })
        {
            view.state = Some(newer.clone());
        }
        read.view = Some(view);
    }
}

pub(super) fn current_view(app: &App, project: ProjectId) -> Option<&wire::StatusView> {
    app.sync_status.view.as_ref().filter(|_| {
        app.sync_status.scope == scope(app)
            && app
                .sync_status
                .scope
                .is_some_and(|(_, _, id)| id == project)
    })
}

pub(crate) fn state(app: &App, project: ProjectId) -> Option<&wire::State> {
    let snapshot = app.snapshot.as_deref()?;
    if server_supports(snapshot, wire::STATUS_CAPABILITY) {
        current_view(app, project)?.state.as_ref()
    } else {
        snapshot.project_sync.get(&project)
    }
}

pub(super) fn runner_rows(app: &App, project: ProjectId) -> &[RunnerView] {
    app.snapshot.as_deref().map_or(&[], |snapshot| {
        if server_supports(snapshot, wire::STATUS_CAPABILITY) {
            current_view(app, project).map_or(&[], |view| view.runners.as_slice())
        } else {
            &snapshot.runners
        }
    })
}

pub(crate) fn has_runner(app: &App, id: RunnerId) -> bool {
    app.settings.project.is_some_and(|project| {
        runner_rows(app, project)
            .iter()
            .any(|runner| runner.id == id)
    })
}

/// Existing mappings are retained on the server for older clients. Adopt only
/// this GUI's known local runner mapping, never a remote machine's path.
pub(crate) fn migrate_local_copy(app: &mut App) {
    let Some(project) = app.settings.project else {
        return;
    };
    let key = (app.server.clone(), project);
    if app.settings.local_copy_migrations.contains(&key) {
        return;
    }
    let Some(config) = app
        .snapshot
        .as_ref()
        .and_then(|s| s.projects.iter().find(|p| p.id == project))
    else {
        return;
    };
    if config.repository.is_empty() {
        return;
    }
    if !app
        .settings
        .local_copies
        .iter()
        .any(|c| c.server == app.server && c.project == project)
    {
        let path = app
            .local_runners
            .iter()
            .filter(|r| r.visible(&app.server))
            .find_map(|r| config.mirrors.get(&r.id).map(|m| m.path.clone()));
        if let Some(path) = path.filter(|p| !p.is_empty()) {
            app.settings
                .local_copies
                .push(crate::persistence::LocalCopy {
                    import_existing: false,
                    server: app.server.clone(),
                    project,
                    path,
                });
        }
    }
    app.settings.local_copy_migrations.insert(key);
    app.backend.persist(app.settings.clone());
}

#[derive(Default)]
pub(crate) struct Details {
    pub project: Option<ProjectId>,
    pub(super) generation: u64,
    pub(super) boot: Option<BootId>,
    pub(super) request: u64,
    pub(super) head: Option<String>,
    pub page: Option<wire::IntegrationPage>,
    pub targets: Option<wire::TargetPage>,
    pub(super) loading: bool,
    pub(super) targets_loading: bool,
    pub(super) integration_error: Option<String>,
    pub(super) targets_error: Option<String>,
    pub writing: bool,
    pub refresh: bool,
    pub(super) polled: Option<std::time::Instant>,
    pub(super) target_after: Option<String>,
    pub(super) source_cursor: Option<u64>,
}

impl Details {
    pub(super) fn matches(&self, project: ProjectId, request: u64) -> bool {
        self.project == Some(project) && self.request == request
    }

    pub(super) fn pending(&self) -> bool {
        self.loading || self.targets_loading
    }

    pub(super) fn poll_delay(&self, now: Instant) -> Option<Duration> {
        if self.pending() {
            return None;
        }
        if self.refresh || self.polled.is_none() {
            return Some(Duration::ZERO);
        }
        (self.integration_error.is_some() || self.targets_error.is_some()).then(|| {
            DETAIL_POLL_INTERVAL.saturating_sub(now.saturating_duration_since(self.polled.unwrap()))
        })
    }
}

pub(super) fn detail_endpoints(snapshot: &Snapshot) -> (bool, bool) {
    (
        server_supports(snapshot, wire::FACTORY_MERGER_CAPABILITY)
            && server_supports(snapshot, wire::MAIN_DELIVERY_CAPABILITY),
        server_supports(snapshot, wire::TARGETS_CAPABILITY),
    )
}

pub(super) fn request_details(
    app: &mut App,
    project: ProjectId,
    (integrations, targets): (bool, bool),
) {
    let targets = targets && current_view(app, project).is_none_or(|view| view.copies.is_none());
    let details = &mut app.sync_details;
    if details.pending()
        || !app.online
        || !app.backend.is_connected()
        || (!integrations && !targets)
    {
        return;
    }
    details.refresh = false;
    details.source_cursor = app.snapshot.as_ref().map(|snapshot| {
        sync_cursor(
            project,
            app.navigation_counts.as_ref(),
            snapshot.event_cursor,
        )
    });
    details.request = details.request.wrapping_add(1);
    details.loading = integrations;
    details.targets_loading = targets;
    if integrations {
        app.backend.integrations(project, details.request);
    }
    if targets {
        app.backend
            .local_targets(project, details.request, details.target_after.clone());
    }
}

pub(super) fn accepts_details(app: &App, project: ProjectId, request: u64) -> bool {
    app.sync_details.generation == app.backend.generation
        && app.sync_details.boot == app.snapshot.as_ref().map(|s| s.boot_id)
        && app.sync_details.matches(project, request)
}

pub(super) fn complete_read<T>(
    page: &mut Option<T>,
    error: &mut Option<String>,
    result: Result<T, Failure>,
) -> Option<String> {
    match result {
        Ok(value) => {
            *page = Some(value);
            *error = None;
            None
        }
        Err(failure) if error.as_ref() == Some(&failure.message) => None,
        Err(failure) => {
            *error = Some(failure.message.clone());
            Some(failure.message)
        }
    }
}

pub(super) fn finish_details(
    app: &mut App,
    project: ProjectId,
    endpoint: &str,
    error: Option<String>,
) {
    if !app.sync_details.pending() {
        app.sync_details.polled = Some(Instant::now());
    }
    if let Some(error) = error {
        app.action_errors.push((
            crate::overview::now_ms(),
            format!("GET /v1/projects/{project}/{endpoint}: {error}"),
        ));
        if app.action_errors.len() > 50 {
            app.action_errors.remove(0);
        }
    }
}

pub(crate) fn receive_integrations(
    app: &mut App,
    project: ProjectId,
    request: u64,
    result: Result<wire::IntegrationPage, Failure>,
) {
    if !accepts_details(app, project, request) || !app.sync_details.loading {
        return;
    }
    let details = &mut app.sync_details;
    details.loading = false;
    let error = complete_read(&mut details.page, &mut details.integration_error, result);
    finish_details(app, project, "integrations", error);
}

pub(crate) fn receive_targets(
    app: &mut App,
    project: ProjectId,
    request: u64,
    result: Result<wire::TargetPage, Failure>,
) {
    if !accepts_details(app, project, request) || !app.sync_details.targets_loading {
        return;
    }
    let details = &mut app.sync_details;
    details.targets_loading = false;
    let error = complete_read(&mut details.targets, &mut details.targets_error, result);
    finish_details(app, project, "local-targets", error);
}
