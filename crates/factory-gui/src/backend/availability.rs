use super::*;
use std::sync::Arc;

impl CommonReads {
    // One authenticated connection probe for the entire desktop. It must
    // outlive the boot-specific readers that it suspends on connection loss.
    pub(super) fn start_presence(self: &Arc<Self>, client: &FactoryClient) {
        let mut task = self.presence.lock().unwrap();
        if task.as_ref().is_some_and(|task| !task.0.is_finished()) { return; }
        let weak = Arc::downgrade(self);
        let changed = self.presence_changed.clone();
        let client = client.clone();
        *task = Some(AbortTask(tokio::spawn(async move {
            loop {
                let result = client.desktop_presence().await;
                let Some(common) = weak.upgrade() else { return };
                let seconds = match result {
                    Ok(state) => {
                        let working = state.runners.iter().any(|runner|
                            runner.connection == ConnectionState::Online
                            && (runner.release_running || runner.syncing()
                                || runner.project_sync.is_some_and(|sync| sync.projects > 0)
                                || state.runner_activity.as_ref().and_then(|a| a.get(&runner.id))
                                    .is_some_and(|counts| counts.running > 0 || counts.queued > 0)));
                        let mut cache = common.cached.lock().unwrap();
                        cache.presence = Some(state.clone());
                        cache.presence_error = None;
                        common.online.send_if_modified(|online| !std::mem::replace(online, true));
                        each_reader(&common.subscribers, |reader| reader.sender.send(Event::Presence(state.clone())));
                        if working { 2 } else { 10 }
                    }
                    Err(error) => {
                        common.lost(&error);
                        3
                    }
                };
                drop(common);
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(seconds)) => {},
                    _ = changed.notified() => {},
                }
            }
        })));
    }

    fn lost(&self, error: &ClientError) {
        let mut tasks = self.tasks.lock().unwrap();
        let mut cache = self.cached.lock().unwrap();
        self.online.send_if_modified(|online| std::mem::take(online));
        tasks.feed = None;
        tasks.metadata = None;
        tasks.models = None;
        tasks.usage = None;
        cache.presence = None;
        let message = snapshot_error(error);
        let rejected = matches!(error, ClientError::Http {status, ..} if matches!(status.as_u16(), 401 | 403));
        if !rejected && cache.presence_error.is_some() { return; }
        cache.presence_error = Some(message.clone());
        each_reader(&self.subscribers, |reader| {
            reader.sender.send(if rejected { Event::SnapshotAuthRejected(message.clone()) }
                else { Event::PresenceFailure(message.clone()) });
        });
    }
}

impl Backend {
    /// Keep a pending read (and its caller's loading state) until presence
    /// returns. Replacing the connection closes the old watch instead.
    pub(super) fn spawn_connected(&self, work: impl std::future::Future<Output = ()> + Send + 'static)
        -> tokio::task::JoinHandle<()> {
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
