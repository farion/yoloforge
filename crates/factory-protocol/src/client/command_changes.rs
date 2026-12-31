//! Notifications for already-observed command revisions, never a work queue.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tokio::sync::watch;

#[derive(Clone, Default)]
pub(super) struct Changes(Arc<Mutex<BTreeMap<(RunnerId, RegistrationId), Channel>>>);

struct Channel {
    revision: watch::Sender<Option<u64>>,
    scope: Option<(u64, u64, Vec<CommandId>)>,
}
impl Default for Channel {
    fn default() -> Self {
        Self {
            revision: watch::channel(None).0,
            scope: None,
        }
    }
}

impl Changes {
    pub(super) fn subscribe(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> watch::Receiver<Option<u64>> {
        self.0
            .lock()
            .unwrap()
            .entry((runner, registration))
            .or_default()
            .revision
            .subscribe()
    }

    pub(super) fn publish(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        revision: Option<u64>,
    ) {
        self.publish_scoped(runner, registration, revision, None, None);
    }

    pub(super) fn publish_scoped(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        revision: Option<u64>,
        after: Option<u64>,
        changed: Option<&[CommandId]>,
    ) {
        let key = (runner, registration);
        let mut channels = self.0.lock().unwrap();
        channels.retain(|candidate, channel| {
            *candidate == key || channel.revision.receiver_count() > 0
        });
        let channel = channels.entry(key).or_default();
        if channel.revision.send_if_modified(|previous| {
            if *previous == revision
                || matches!((*previous,revision),(Some(old),Some(new)) if new<old)
            {
                false
            } else {
                *previous = revision;
                true
            }
        }) {
            channel.scope = after
                .zip(revision)
                .zip(changed)
                .map(|((from, to), ids)| (from, to, ids.to_vec()));
        }
    }
}

impl FactoryClient {
    pub fn command_change_scope(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        from: Option<u64>,
        to: Option<u64>,
    ) -> Option<Vec<CommandId>> {
        let channels = self.command_changes.0.lock().unwrap();
        let (start, end, ids) = channels.get(&(runner, registration))?.scope.as_ref()?;
        (from == Some(*start) && to == Some(*end)).then(|| ids.clone())
    }
    /// Subscribe before reading a derived Runner view. Updates use the existing
    /// command response revision and cannot authorize or admit any work.
    pub fn command_changes(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> watch::Receiver<Option<u64>> {
        self.command_changes.subscribe(runner, registration)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/client/command_changes/tests.rs"]
mod tests;
