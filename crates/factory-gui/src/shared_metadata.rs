//! Connection-local reuse, authorized explicitly by the server's event boundary.
use factory_core::{BootId, Project, ProjectId, RunnerId};
use factory_protocol::desktop_reads::*;
use std::collections::BTreeMap;

struct Cached {
    scope: ViewQuery,
    boot: BootId,
    cursor: u64,
    projects: Vec<Project>,
    names: BTreeMap<RunnerId, String>,
    picker: BTreeMap<ProjectId, ProjectPickerEntry>,
}
#[derive(Default)]
pub(super) struct Shared(Option<Cached>);
fn same_scope(a: &ViewQuery, b: &ViewQuery) -> bool {
    (
        a.project,
        a.navigation_project,
        a.overview_project,
        a.direct,
        a.view == "overview",
    ) == (
        b.project,
        b.navigation_project,
        b.overview_project,
        b.direct,
        b.view == "overview",
    )
}
impl Shared {
    pub(super) fn prepare(&self, query: &ViewQuery) -> ViewQuery {
        let mut request = query.clone();
        request.shared_since = None;
        request.shared_boot = None;
        if let Some(cached) = self
            .0
            .as_ref()
            .filter(|cached| same_scope(&cached.scope, query))
        {
            request.shared_since = Some(cached.cursor);
            request.shared_boot = Some(cached.boot);
        }
        request
    }
    pub(super) fn receive(&mut self, query: &ViewQuery, response: &mut ViewResponse) -> bool {
        let snapshot = &mut response.snapshot;
        if snapshot
            .server_capabilities
            .iter()
            .any(|c| c == SHARED_UNCHANGED)
        {
            let Some(cached) = self.0.as_ref().filter(|cached| {
                cached.boot == snapshot.boot_id
                    && cached.cursor <= snapshot.event_cursor
                    && same_scope(&cached.scope, query)
            }) else {
                self.0 = None;
                return false;
            };
            snapshot.projects = cached.projects.clone();
            snapshot.runner_names = cached.names.clone();
            let observations =
                std::mem::replace(&mut response.project_picker, cached.picker.clone());
            for (id, observation) in observations {
                if let Some(entry) = response.project_picker.get_mut(&id) {
                    entry.validation_script = observation.validation_script;
                    entry.validation_script_observation = observation.validation_script_observation;
                }
            }
        }
        self.0 = snapshot
            .server_capabilities
            .iter()
            .any(|c| c == SHARED_METADATA_CAPABILITY)
            .then(|| Cached {
                scope: query.clone(),
                boot: snapshot.boot_id,
                cursor: snapshot.event_cursor,
                projects: snapshot.projects.clone(),
                names: snapshot.runner_names.clone(),
                picker: response.project_picker.clone(),
            });
        true
    }
}

#[cfg(test)]
#[path = "../tests/unit/shared_metadata/tests.rs"]
mod tests;
