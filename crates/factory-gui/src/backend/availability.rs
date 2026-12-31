use super::*;
use std::sync::Arc;

pub(super) fn presence_interval(state: &DesktopPresence) -> u64 {
    let working = state.runners.iter().any(|runner| {
        runner.connection == ConnectionState::Online
            && (runner.release_running
                || runner.syncing()
                || runner
                    .project_sync
                    .is_some_and(|sync| sync.behind > sync.blocked))
    });
    // Command transitions wake this reader through SSE. Only transfer and
    // release progress needs frequent samples between transitions.
    if working {
        2
    } else {
        10
    }
}

impl CommonReadCache {
    // The event stream can reconnect beyond a head change. Reconcile against
    // the existing presence snapshot without polling Git or resetting quiet time.
    pub(super) fn observe_heads(&self, state: &DesktopPresence, sync: &local_copies::SyncWake) {
        let Some(projects) = &state.project_sync else {
            return;
        };
        let previous = self.presence.as_ref().and_then(|p| p.project_sync.as_ref());
        for (project, report) in &self.local_targets {
            let Some(target) = projects.get(project) else {
                continue;
            };
            if target.conflicted || target.head.is_none() || target.head == report.commit {
                continue;
            }
            if previous
                .and_then(|p| p.get(project))
                .is_some_and(|old| !old.conflicted && old.head == target.head)
            {
                continue;
            }
            if matches!(
                report.phase,
                project_sync::TargetPhase::Current | project_sync::TargetPhase::Waiting
            ) {
                sync.project(*project);
            }
        }
    }
}

impl CommonReads {
    // One authenticated connection probe for the entire desktop. It must
    // outlive the boot-specific readers that it suspends on connection loss.
    pub(super) fn start_presence(self: &Arc<Self>, client: &FactoryClient) {
        let mut task = self.presence.lock().unwrap();
        if task.as_ref().is_some_and(|task| !task.0.is_finished()) {
            return;
        }
        let weak = Arc::downgrade(self);
        let mut changed = self.presence_changed.subscribe();
        let mut activity = self.activity_changed.subscribe();
        let client = client.clone();
        *task = Some(AbortTask(tokio::spawn(async move {
            loop {
                let result = client.desktop_presence().await;
                let Some(common) = weak.upgrade() else { return };
                let seconds = match result {
                    Ok(state) => {
                        let mut cache = common.cached.lock().unwrap();
                        cache.observe_heads(&state, &common.sync);
                        cache.presence = Some(state.clone());
                        cache.presence_error = None;
                        common
                            .online
                            .send_if_modified(|online| !std::mem::replace(online, true));
                        each_reader(&common.subscribers, |reader| {
                            reader.sender.send(Event::Presence(state.clone()))
                        });
                        presence_interval(&state)
                    }
                    Err(error) => {
                        // Failed peer reads in this same outage are covered by
                        // this probe. Reconnect signals after loss still wake it.
                        common.lost(&error, &mut changed, &mut activity);
                        3
                    }
                };
                drop(common);
                tokio::select! {
                    result = changed.changed() => if result.is_err() {return;},
                    _ = wait_for_snapshot(&mut activity,Some(Duration::from_secs(seconds)),Duration::from_millis(250)) => {},
                }
                activity.borrow_and_update();
            }
        })));
    }

    fn lost(
        &self,
        error: &ClientError,
        changed: &mut tokio::sync::watch::Receiver<()>,
        activity: &mut tokio::sync::watch::Receiver<u64>,
    ) {
        let mut tasks = self.tasks.lock().unwrap();
        let mut cache = self.cached.lock().unwrap();
        self.online
            .send_if_modified(|online| std::mem::take(online));
        changed.borrow_and_update();
        activity.borrow_and_update();
        tasks.feed = None;
        tasks.metadata = None;
        tasks.models = None;
        tasks.usage = None;
        cache.presence = None;
        let message = snapshot_error(error);
        let rejected =
            matches!(error, ClientError::Http {status, ..} if matches!(status.as_u16(), 401 | 403));
        if !rejected && cache.presence_error.is_some() {
            return;
        }
        cache.presence_error = Some(message.clone());
        each_reader(&self.subscribers, |reader| {
            reader.sender.send(if rejected {
                Event::SnapshotAuthRejected(message.clone())
            } else {
                Event::PresenceFailure(message.clone())
            });
        });
    }
}

impl Backend {
    /// Keep a pending read (and its caller's loading state) until presence
    /// returns. Replacing the connection closes the old watch instead.
    pub(super) fn spawn_connected(
        &self,
        work: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> tokio::task::JoinHandle<()> {
        let mut online = self.shared.borrow().reads.online.subscribe();
        self.runtime.spawn(async move {
            tokio::pin!(work);
            while online.wait_for(|ready| *ready).await.is_ok() {
                tokio::select! {
                    biased;
                    change = online.changed() => if change.is_err() { break; },
                    () = &mut work => break,
                }
            }
        })
    }
}
