//! A single consumer, driven exclusively by committed project changes.
//! Taking a batch removes only queued work, never events arriving during it.
use factory_core::{ProjectId, RequestId};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::{watch, Notify};

pub(crate) struct SyncWork {
    projects: Mutex<BTreeSet<ProjectId>>,
    changed: Notify,
    events: watch::Sender<RequestId>,
    desktops: Mutex<BTreeMap<RequestId, Instant>>,
}

impl Default for SyncWork {
    fn default() -> Self {
        Self {
            projects: Default::default(),
            changed: Notify::new(),
            events: watch::channel(RequestId::new()).0,
            desktops: Default::default(),
        }
    }
}

impl SyncWork {
    pub(crate) fn enqueue(&self, projects: impl IntoIterator<Item = ProjectId>) {
        let mut pending = self.projects.lock().unwrap();
        let projects = projects.into_iter().collect::<BTreeSet<_>>();
        pending.extend(projects);
        if !pending.is_empty() {
            self.changed.notify_one();
        }
    }

    pub(crate) fn signal(&self) {
        self.events.send_replace(RequestId::new());
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<RequestId> {
        self.events.subscribe()
    }

    // Transport presence, not a Git receipt or a synchronization trigger.
    pub(crate) fn desktop_connected(&self, id: RequestId) {
        let mut desktops = self.desktops.lock().unwrap();
        desktops.retain(|_, seen| seen.elapsed() < Duration::from_secs(35));
        desktops.insert(id, Instant::now());
    }

    pub(crate) fn connected_desktops(&self) -> Vec<String> {
        self.desktops
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, seen)| seen.elapsed() < Duration::from_secs(35))
            .map(|(id, _)| id.to_string())
            .collect()
    }

    pub(crate) async fn next(&self) -> BTreeSet<ProjectId> {
        loop {
            self.changed.notified().await;
            let batch = std::mem::take(&mut *self.projects.lock().unwrap());
            if !batch.is_empty() {
                return batch;
            }
        }
    }
}

pub(crate) fn project_event(kind: &str) -> bool {
    // project.sync also carries passive checkout and integration telemetry.
    // Its actual Git inputs are scheduled by the corresponding writer.
    matches!(
        kind,
        "project.created"
            | "project.updated"
            | "project.mirror"
            | "project.deleted"
            | "project.paused"
            | "project.setup"
            | "project.automatic_setup"
    )
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/sync_work/support/stateless_sync_events_coalesce_and_survive_running_work.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/sync_work/support/stateless_only_project_input_events_trigger_sync.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/sync_work/support/stateless_restart_scan_runs_once_then_waits_for_an_event.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/sync_work/support/stateless_client_events_survive_running_work_and_presence_is_not_sync_work.rs"));
