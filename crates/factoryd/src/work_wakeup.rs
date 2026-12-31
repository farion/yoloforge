use factory_core::RunnerId;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::Notify;
use tokio::time::Instant;

/// Subscribe before each read. A timeout does one final durable read; it is
/// also the fallback when the transport is rotated.
/// Use a fixed future type instead of a lending AsyncFnMut future so callers
/// borrowing request data retain their Send implementation for Axum handlers.
/// The primary channel owns work revisions. A secondary committed-event feed
/// also wakes authentication/registration checks without inventing work.
pub(crate) async fn receive_with_events<T, E, F>(
    channel: &Notify,
    events: Option<&Notify>,
    deadline: Instant,
    mut read: impl FnMut() -> F,
    ready: impl Fn(&T, bool) -> bool,
) -> Result<T, E>
where
    F: std::future::Future<Output = Result<T, E>>,
{
    receive_scheduled_with_events(
        channel,
        events,
        deadline,
        |_| {
            let read = read();
            async move { read.await.map(|work| (work, None)) }
        },
        ready,
    )
    .await
}

pub(crate) async fn receive_scheduled<T, E, F>(
    channel: &Notify,
    deadline: Instant,
    read: impl FnMut() -> F,
    ready: impl Fn(&T, bool) -> bool,
) -> Result<T, E>
where
    F: std::future::Future<Output = Result<(T, Option<Instant>), E>>,
{
    let mut read = read;
    receive_scheduled_with_events(channel, None, deadline, |_| read(), ready).await
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadCause {
    Initial,
    Work,
    Access,
    Deadline,
}

pub(crate) async fn receive_scheduled_with_events<T, E, F>(
    channel: &Notify,
    events: Option<&Notify>,
    deadline: Instant,
    mut read: impl FnMut(ReadCause) -> F,
    ready: impl Fn(&T, bool) -> bool,
) -> Result<T, E>
where
    F: std::future::Future<Output = Result<(T, Option<Instant>), E>>,
{
    let mut cause = ReadCause::Initial;
    loop {
        let changed = channel.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        loop {
            let secondary = events.map(Notify::notified);
            tokio::pin!(secondary);
            if let Some(secondary) = secondary.as_mut().as_pin_mut() {
                secondary.enable();
            }
            let (work, due) = read(cause).await?;
            if ready(&work, matches!(cause, ReadCause::Work | ReadCause::Access))
                || Instant::now() >= deadline
            {
                return Ok(work);
            }
            let wake = async {
                tokio::select! {
                    _=&mut changed=>ReadCause::Work,
                    _=async {
                        if let Some(secondary)=secondary.as_mut().as_pin_mut() {secondary.await;}
                        else {std::future::pending::<()>().await;}
                    }=>ReadCause::Access,
                }
            };
            cause = tokio::time::timeout_at(due.map_or(deadline, |due| due.min(deadline)), wake)
                .await
                .unwrap_or(ReadCause::Deadline);
            // An access-only check must retain the armed work notification:
            // a queue mutation during cached authorization must not be lost.
            if cause != ReadCause::Access {
                break;
            }
        }
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/work_wakeup/support/stateless_notification_during_the_durable_read_is_not_lost.rs"
));
#[cfg(test)]
#[path = "../tests/unit/work_wakeup/interrupt_tests.rs"]
mod interrupt_tests;
#[cfg(test)]
#[path = "../tests/unit/work_wakeup/multiple_sources_tests.rs"]
mod multiple_sources_tests;
#[cfg(test)]
#[path = "../tests/unit/work_wakeup/scoped_queue_tests.rs"]
mod scoped_queue_tests;

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/work_wakeup/support/stateless_runner_revision_survives_listener_turnover_and_only_changes_for_its_inputs.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/work_wakeup/support/stateless_queue_uses_its_stored_deadline_and_does_not_read_while_idle.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/work_wakeup/support/stateless_unrelated_events_do_not_finish_an_empty_queue_receive.rs"));
/// A hint, not a second queue: commands and ownership live in the Store.
#[derive(Default)]
pub(crate) struct Wakeups {
    pub(crate) shutdown: tokio_util::sync::CancellationToken,
    pub(crate) auth: crate::device_auth_cache::Cache,
    runners: RunnerSignals,
    pub(crate) interrupts: RunnerSignals,
    pub(crate) events: Arc<Notify>,
    pub(crate) sync: crate::sync_work::SyncWork,
    pub(crate) models: CatalogChanges,
    background: Mutex<BTreeMap<String, Arc<Notify>>>,
}

pub(crate) struct CatalogChanges(tokio::sync::watch::Sender<factory_core::RequestId>);
impl Default for CatalogChanges {
    fn default() -> Self {
        Self(tokio::sync::watch::channel(factory_core::RequestId::new()).0)
    }
}
impl CatalogChanges {
    pub(crate) fn subscribe(&self) -> tokio::sync::watch::Receiver<factory_core::RequestId> {
        self.0.subscribe()
    }
    pub(crate) fn signal(&self) {
        self.0.send_replace(factory_core::RequestId::new());
    }
}

#[cfg(test)]
#[path = "../tests/unit/work_wakeup/catalog_tests.rs"]
mod catalog_tests;

#[derive(Default)]
struct RunnerWakeup {
    channel: Weak<Notify>,
    revision: u64,
    scoped: std::collections::VecDeque<Vec<factory_core::CommandId>>,
}

/// Independent revisions on the existing notification transport.
#[derive(Default)]
pub(crate) struct RunnerSignals {
    channels: Mutex<BTreeMap<RunnerId, RunnerWakeup>>,
}

#[derive(Default)]
pub(crate) struct RevisionRead<T>(Mutex<Option<(u64, T)>>);

impl<T: Clone> RevisionRead<T> {
    pub(crate) fn read<E>(
        &self,
        revision: u64,
        read: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        let mut cached = self.0.lock().unwrap();
        if let Some((_, value)) = cached.as_ref().filter(|(seen, _)| *seen == revision) {
            return Ok(value.clone());
        }
        let value = read()?;
        *cached = Some((revision, value.clone()));
        Ok(value)
    }
}

impl Wakeups {
    pub(crate) fn background(&self, kind: &str) -> Arc<Notify> {
        self.background
            .lock()
            .unwrap()
            .entry(kind.to_owned())
            .or_default()
            .clone()
    }

    pub(crate) fn background_all(&self) {
        for channel in self.background.lock().unwrap().values() {
            channel.notify_one();
        }
    }

    pub(crate) fn channel(&self, runner: RunnerId) -> Arc<Notify> {
        self.runners.channel(runner)
    }

    pub(crate) fn revision(&self, runner: RunnerId) -> u64 {
        self.runners.revision(runner)
    }
    pub(crate) fn wake(&self, runner: RunnerId) {
        self.runners.wake(runner);
    }
    pub(crate) fn wake_commands(&self, runner: RunnerId, ids: Vec<factory_core::CommandId>) {
        self.runners.publish(runner, Some(ids));
    }

    // Only contiguous, command-scoped commits may leave other lanes asleep.
    // A broad wake, listener gap or concurrent newer commit means reconcile all.
    pub(crate) fn changed_commands(
        &self,
        runner: RunnerId,
        after: u64,
        revision: u64,
    ) -> Option<Vec<factory_core::CommandId>> {
        let channels = self.runners.channels.lock().unwrap();
        let entry = channels.get(&runner)?;
        let count = usize::try_from(revision.checked_sub(after)?).ok()?;
        if entry.revision != revision || count > entry.scoped.len() {
            return None;
        }
        Some(
            entry
                .scoped
                .iter()
                .rev()
                .take(count)
                .flatten()
                .copied()
                .collect(),
        )
    }
    pub(crate) fn wake_all(&self) {
        self.runners.wake_all();
    }
}

impl RunnerSignals {
    pub(crate) fn channel(&self, runner: RunnerId) -> Arc<Notify> {
        let mut channels = self.channels.lock().unwrap();
        let entry = channels.entry(runner).or_default();
        if let Some(channel) = entry.channel.upgrade() {
            return channel;
        }
        let channel = Arc::new(Notify::new());
        entry.channel = Arc::downgrade(&channel);
        channel
    }

    pub(crate) fn revision(&self, runner: RunnerId) -> u64 {
        self.channels
            .lock()
            .unwrap()
            .entry(runner)
            .or_default()
            .revision
    }

    pub(crate) fn wake(&self, runner: RunnerId) {
        self.publish(runner, None);
    }

    fn publish(&self, runner: RunnerId, commands: Option<Vec<factory_core::CommandId>>) {
        let mut channels = self.channels.lock().unwrap();
        let entry = channels.entry(runner).or_default();
        entry.revision = entry.revision.wrapping_add(1);
        if let Some(ids) = commands.filter(|ids| ids.len() <= 128) {
            if entry.scoped.len() == 64 {
                entry.scoped.pop_front();
            }
            entry.scoped.push_back(ids);
        } else {
            entry.scoped.clear();
        }
        if let Some(channel) = entry.channel.upgrade() {
            channel.notify_waiters();
        }
    }

    pub(crate) fn wake_all(&self) {
        for entry in self.channels.lock().unwrap().values_mut() {
            entry.scoped.clear();
            entry.revision = entry.revision.wrapping_add(1);
            if let Some(channel) = entry.channel.upgrade() {
                channel.notify_waiters();
            }
        }
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/work_wakeup/support/stateless_committed_work_wakes_only_its_runner_without_a_poll_tick.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/work_wakeup/support/stateless_long_poll_future_is_send_with_borrowed_request_data.rs"));
