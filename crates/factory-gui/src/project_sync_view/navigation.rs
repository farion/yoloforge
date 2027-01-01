use super::*;

pub(super) fn summary(app: &App) -> Status {
    let Some(project) = app.settings.project else {
        return Status::Unknown;
    };
    let rows = rows(app, project);
    if !app.online {
        return Status::Offline;
    }
    let state = state(app, project);
    let targets: Vec<_> = state.map_or_else(Vec::new, |state| {
        local_targets(app, project)
            .iter()
            .map(|target| {
                target_view_status(app, project, target, state, target_connected(app, target))
            })
            .collect()
    });
    // Reduce only the statuses rendered by the detail view. Cached aggregate
    // counters and unregistered local reports are not additional hidden rows.
    if let Some(progress) = progress(app, project, &rows) {
        return if progress.working() {
            Status::Syncing
        } else {
            Status::Queued
        };
    }
    if rows.iter().any(|r| r.status == Status::Syncing) || targets.contains(&Status::Syncing) {
        return Status::Syncing;
    }
    if state.is_some_and(|s| !s.conflict.is_empty())
        || rows.iter().any(|r| r.status == Status::Retrying)
        || targets.contains(&Status::Retrying)
    {
        return Status::Retrying;
    }
    if rows
        .iter()
        .any(|row| row.status == Status::ConnectionWaiting)
    {
        return Status::ConnectionWaiting;
    }
    if rows
        .iter()
        .any(|row| row.connected && row.status == Status::Queued)
    {
        return Status::Queued;
    }
    // A concrete pending upload is more informative than a passive checkout wait.
    if targets.contains(&Status::LocalChanges)
        || rows.iter().any(|row| row.status == Status::LocalChanges)
    {
        return Status::LocalChanges;
    }
    if targets.contains(&Status::AutoSubmit)
        || rows.iter().any(|row| row.status == Status::AutoSubmit)
    {
        return Status::AutoSubmit;
    }
    if targets.contains(&Status::IntegrationWaiting)
        || rows
            .iter()
            .any(|row| row.status == Status::IntegrationWaiting)
    {
        return Status::IntegrationWaiting;
    }
    if targets.contains(&Status::CheckoutWaiting)
        || rows.iter().any(|row| row.status == Status::CheckoutWaiting)
    {
        return Status::CheckoutWaiting;
    }
    if rows
        .iter()
        .any(|row| row.connected && row.status == Status::Unknown)
    {
        return Status::Unknown;
    }
    if targets.contains(&Status::LocalBehind) {
        return Status::LocalBehind;
    }
    // Historical offline rows (including queued repairs) belong in the detail
    // view, not in the health of the checkouts that can currently sync.
    if state.is_some_and(|s| s.head.is_some())
        && rows
            .iter()
            .filter(|r| r.connected)
            .all(|r| r.status == Status::Current)
    {
        return Status::Current;
    }
    Status::Unknown
}

pub(crate) fn navigation(ui: &mut egui::Ui, app: &App, selected: bool) -> egui::Response {
    let status = summary(app);
    let hint = status.label().to_owned();
    if status == Status::Syncing {
        return design::navigation_row_with_activity(
            ui,
            Page::Synchronization.icon(),
            Page::Synchronization.title(),
            selected,
            app.factory_flow.animations_enabled(),
            status.color(),
            &hint,
        );
    }
    design::navigation_row_with_status_icon(
        ui,
        Page::Synchronization.icon(),
        Page::Synchronization.title(),
        selected,
        status.icon(),
        status.color(),
        &hint,
    )
}

pub(crate) fn rail_indicator(app: &App) -> design::RowIndicator {
    let status = summary(app);
    design::RowIndicator::Status(status.icon(), status.color(), status.label())
}
