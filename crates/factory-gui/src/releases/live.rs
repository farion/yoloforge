//! Project existing release events into every cached list, without history reads.
use super::*;

pub(crate) fn changed(app: &mut App, event: &factory_protocol::FactoryEvent) {
    if !matches!(event.kind.as_str(), "release.started" | "release.finished") {
        return;
    }
    let Some(run) = event
        .payload
        .get("release")
        .and_then(|value| serde_json::from_value::<Release>(value.clone()).ok())
        .filter(|run| run.id.to_string() == event.aggregate_id)
    else {
        return;
    };
    observe(app, run);
}

pub(super) fn observe(app: &mut App, mut run: Release) {
    if let Some(previous) = app.releases.live.get(&run.id) {
        // A read started before the finish event must not restore Running.
        if previous.status != Status::Running && run.status == Status::Running {
            return;
        }
        if run.tag.is_none() {
            run.tag.clone_from(&previous.tag);
        }
    }
    let project = run.project;
    app.releases.live.insert(run.id, run);
    let paused = paused(app, project);
    let updates = &app.releases.live;
    if let Some(overview) = app.releases.overviews.get_mut(&project) {
        merge(overview, project, updates, paused, true);
    }
    if let Some(overview) = app.releases.history_pages.get_mut(&project) {
        merge(overview, project, updates, paused, false);
    }
}

fn paused(app: &App, project: ProjectId) -> bool {
    app.snapshot
        .as_ref()
        .is_some_and(|s| s.projects.iter().any(|p| p.id == project && p.paused))
}

pub(super) fn reconcile(app: &mut App, project: ProjectId, overview: &mut Overview, insert: bool) {
    for run in overview
        .history
        .iter()
        .filter(|r| r.status != Status::Running)
    {
        if let Some(previous) = app.releases.live.get_mut(&run.id) {
            *previous = run.clone();
        }
    }
    merge(
        overview,
        project,
        &app.releases.live,
        paused(app, project),
        insert,
    );
}

fn merge(
    overview: &mut Overview,
    project: ProjectId,
    updates: &BTreeMap<RequestId, Release>,
    paused: bool,
    insert: bool,
) {
    let mut changed = false;
    for run in updates.values().filter(|run| run.project == project) {
        if let Some(existing) = overview.history.iter_mut().find(|r| r.id == run.id) {
            if existing.status != Status::Running && run.status == Status::Running {
                continue;
            }
            let tag = existing.tag.clone();
            *existing = run.clone();
            if existing.tag.is_none() {
                existing.tag = tag;
            }
            changed = true;
        } else if insert {
            overview.history.push(run.clone());
            changed = true;
        }
    }
    if changed {
        overview
            .history
            .sort_by_key(|r| std::cmp::Reverse((r.started_unix_ms, r.id)));
        overview.busy = paused || overview.history.iter().any(|r| r.status == Status::Running);
    }
}

#[cfg(test)]
#[path = "../../tests/unit/releases/live_tests.rs"]
mod tests;
