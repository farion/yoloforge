//! A single consumer, driven exclusively by committed project changes.
//! Taking a batch removes only queued work, never events arriving during it.
use factory_core::{ProjectId, RequestId};
use std::{collections::{BTreeMap, BTreeSet}, sync::Mutex, time::{Duration, Instant}};
use tokio::sync::{Notify, watch};

pub(crate) struct SyncWork {
    projects: Mutex<BTreeSet<ProjectId>>,
    changed: Notify,
    events: watch::Sender<RequestId>,
    desktops: Mutex<BTreeMap<RequestId, Instant>>,
    stopped: std::sync::atomic::AtomicBool,
}

impl Default for SyncWork {
    fn default() -> Self {
        Self { projects: Default::default(), changed: Notify::new(),
            events: watch::channel(RequestId::new()).0, desktops: Default::default(),
            stopped: Default::default() }
    }
}

impl SyncWork {
    pub(crate) fn enqueue(&self, projects: impl IntoIterator<Item = ProjectId>) {
        let mut pending = self.projects.lock().unwrap();
        let projects = projects.into_iter().collect::<BTreeSet<_>>();
        pending.extend(projects);
        if !pending.is_empty() { self.changed.notify_one(); }
    }

    /// Ends the consumer's wait at shutdown: a project event might never arrive after it.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, std::sync::atomic::Ordering::Relaxed);
        self.changed.notify_one();
    }

    pub(crate) fn signal(&self) { self.events.send_replace(RequestId::new()); }

    pub(crate) fn subscribe(&self) -> watch::Receiver<RequestId> { self.events.subscribe() }

    // Transport presence, not a Git receipt or a synchronization trigger.
    pub(crate) fn desktop_connected(&self, id: RequestId) {
        let mut desktops = self.desktops.lock().unwrap();
        desktops.retain(|_, seen| seen.elapsed() < Duration::from_secs(35));
        desktops.insert(id, Instant::now());
    }

    pub(crate) fn connected_desktops(&self) -> Vec<String> {
        self.desktops.lock().unwrap().iter()
            .filter(|(_, seen)| seen.elapsed() < Duration::from_secs(35))
            .map(|(id, _)| id.to_string()).collect()
    }

    pub(crate) async fn next(&self) -> BTreeSet<ProjectId> {
        loop {
            self.changed.notified().await;
            let batch = std::mem::take(&mut *self.projects.lock().unwrap());
            if !batch.is_empty() || self.stopped.load(std::sync::atomic::Ordering::Relaxed) { return batch; }
        }
    }
}

pub(crate) fn project_event(kind: &str) -> bool {
    matches!(kind, "project.created" | "project.updated" | "project.mirror" | "project.sync"
        | "project.deleted" | "project.paused" | "project.setup" | "project.automatic_setup")
}

#[tokio::test]
async fn stateless_sync_events_coalesce_and_survive_running_work() {
    use std::future::Future;
    let work = SyncWork::default();
    let project = ProjectId::new();
    work.enqueue([project, project]);
    assert_eq!(work.next().await, BTreeSet::from([project]));
    // The first batch is still being processed when new events arrive.
    work.enqueue([project, project]);
    assert_eq!(work.next().await, BTreeSet::from([project]));
    // Even arbitrarily elapsed time cannot manufacture another batch.
    let mut next = std::pin::pin!(work.next());
    assert!(std::future::poll_fn(|cx| std::task::Poll::Ready(next.as_mut().poll(cx).is_pending())).await);
    work.enqueue([project]);
    assert_eq!(next.await, BTreeSet::from([project]));
}

#[tokio::test]
async fn stateless_stop_ends_the_wait_without_a_project_event() {
    use std::future::Future;
    let work = SyncWork::default();
    let mut idle = std::pin::pin!(work.next());
    assert!(std::future::poll_fn(|cx| std::task::Poll::Ready(idle.as_mut().poll(cx).is_pending())).await);
    work.stop();
    assert!(idle.await.is_empty());
    // A consumer that was busy during the stop returns at its next wait.
    let busy = SyncWork::default();
    busy.stop();
    assert!(busy.next().await.is_empty());
}

#[test]
fn stateless_only_project_input_events_trigger_sync() {
    for kind in ["project.created", "project.updated", "project.mirror", "project.sync",
        "project.deleted", "project.paused", "project.setup", "project.automatic_setup"] {
        assert!(project_event(kind));
    }
    for kind in ["runner.heartbeat", "command.output", "project.session_limit", "archive.updated"] {
        assert!(!project_event(kind));
    }
}

#[tokio::test]
async fn stateless_restart_scan_runs_once_then_waits_for_an_event() {
    use std::future::Future;
    let projects = BTreeSet::from([ProjectId::new(), ProjectId::new()]);
    for _restart in 0..2 {
        let work = SyncWork::default();
        // The Store's startup scan seeds every project, not just the first page.
        work.enqueue(projects.clone());
        assert_eq!(work.next().await, projects);
        let mut idle = std::pin::pin!(work.next());
        for _ in 0..100 {
            assert!(std::future::poll_fn(|cx| std::task::Poll::Ready(idle.as_mut().poll(cx).is_pending())).await);
        }
    }
}

#[tokio::test]
async fn stateless_client_events_survive_running_work_and_presence_is_not_sync_work() {
    use std::future::Future;
    let work=SyncWork::default();
    let mut events=work.subscribe();
    let before=*events.borrow_and_update();
    work.desktop_connected(RequestId::new());
    assert!(!events.has_changed().unwrap());
    // Queue bookkeeping and checkout reports do not ask clients to recalculate.
    work.enqueue([ProjectId::new()]);
    let _=work.next().await;
    assert!(!events.has_changed().unwrap());
    // Commits during a client's processing coalesce, but remain observable.
    work.signal();
    work.signal();
    events.changed().await.unwrap();
    assert_ne!(*events.borrow_and_update(),before);
    assert!(!events.has_changed().unwrap());
    let mut idle=std::pin::pin!(work.next());
    assert!(std::future::poll_fn(|cx|std::task::Poll::Ready(idle.as_mut().poll(cx).is_pending())).await);
}
