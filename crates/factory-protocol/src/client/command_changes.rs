//! Notifications for already-observed command revisions, never a work queue.
use super::*;
use std::{collections::BTreeMap,sync::{Arc,Mutex}};
use tokio::sync::watch;

#[derive(Clone,Default)]
pub(super) struct Changes(Arc<Mutex<BTreeMap<(RunnerId,RegistrationId),watch::Sender<Option<u64>>>>>);

impl Changes {
    pub(super) fn subscribe(&self,runner:RunnerId,registration:RegistrationId)->watch::Receiver<Option<u64>> {
        self.0.lock().unwrap().entry((runner,registration))
            .or_insert_with(||watch::channel(None).0).subscribe()
    }

    pub(super) fn publish(&self,runner:RunnerId,registration:RegistrationId,revision:Option<u64>) {
        let key=(runner,registration);
        let mut channels=self.0.lock().unwrap();
        channels.retain(|candidate,channel|*candidate==key || channel.receiver_count()>0);
        let channel=channels.entry(key).or_insert_with(||watch::channel(None).0);
        channel.send_if_modified(|previous| {
            if *previous==revision || matches!((*previous,revision),(Some(old),Some(new)) if new<old) {
                false
            } else {*previous=revision;true}
        });
    }
}

impl FactoryClient {
    /// Subscribe before reading a derived Runner view. Updates use the existing
    /// command response revision and cannot authorize or admit any work.
    pub fn command_changes(&self,runner:RunnerId,registration:RegistrationId)->watch::Receiver<Option<u64>> {
        self.command_changes.subscribe(runner,registration)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/client/command_changes/tests.rs"]
mod tests;
