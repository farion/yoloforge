use factory_core::RunnerId;
use std::{collections::BTreeMap, sync::{Arc, Mutex, Weak}};
use tokio::sync::Notify;
use tokio::time::Instant;

/// Subscribe before each read. A timeout does one final durable read; it is
/// also the fallback for readiness changes that have no command transaction.
pub(crate) async fn receive<T, E>(
    channel: &Notify, deadline: Instant,
    mut read: impl AsyncFnMut() -> Result<T, E>,
    ready: impl Fn(&T, bool) -> bool,
) -> Result<T, E> {
    let mut woken = false;
    loop {
        let changed = channel.notified();
        let work = read().await?;
        if ready(&work, woken) || Instant::now() >= deadline { return Ok(work); }
        woken = tokio::time::timeout_at(deadline, changed).await.is_ok();
    }
}

/// A hint, not a second queue: commands and ownership live in the Store.
#[derive(Default)]
pub(crate) struct Wakeups {
    channels: Mutex<BTreeMap<RunnerId, Weak<Notify>>>,
    pub(crate) events: Notify,
}

impl Wakeups {
    pub(crate) fn channel(&self, runner: RunnerId) -> Arc<Notify> {
        let mut channels = self.channels.lock().unwrap();
        channels.retain(|_, channel| channel.strong_count() > 0);
        if let Some(channel) = channels.get(&runner).and_then(Weak::upgrade) {
            return channel;
        }
        let channel = Arc::new(Notify::new());
        channels.insert(runner, Arc::downgrade(&channel));
        channel
    }

    pub(crate) fn wake(&self, runner: RunnerId) {
        if let Some(channel) = self.channels.lock().unwrap().get(&runner).and_then(Weak::upgrade) {
            channel.notify_waiters();
        }
    }

    pub(crate) fn wake_all(&self) {
        for channel in self.channels.lock().unwrap().values().filter_map(Weak::upgrade) {
            channel.notify_waiters();
        }
    }
}

#[tokio::test]
async fn stateless_committed_work_wakes_only_its_runner_without_a_poll_tick() {
    use std::time::Duration;
    use factory_core::CommandKind;
    let wakes = Wakeups::default();
    let runner = RunnerId::new();
    let channel = wakes.channel(runner);
    let other = wakes.channel(RunnerId::new());
    let not_for_other = other.notified();
    for kind in [CommandKind::PrepareWorkspace, CommandKind::RunAgent] {
        let durable = std::cell::Cell::new(None);
        let (scanned, initial_scan) = tokio::sync::oneshot::channel();
        let mut scanned = Some(scanned);
        let inbox = receive(&channel, Instant::now() + Duration::from_secs(10), async || {
            let result = durable.get();
            if let Some(first) = scanned.take() { let _ = first.send(()); }
            Ok::<_, ()>(result)
        }, |found, _| found.is_some());
        let commit = async {
            initial_scan.await.unwrap();
            let at = Instant::now();
            durable.set(Some((kind, at)));
            wakes.wake(runner);
        };
        let ((actual, at), ()) = tokio::time::timeout(Duration::from_millis(50), async {
            let (work, ()) = tokio::join!(inbox, commit);
            (work.unwrap().unwrap(), ())
        }).await.unwrap();
        assert_eq!(actual, kind);
        assert!(at.elapsed() < Duration::from_millis(50));
        // A dropped request does not consume any work. A new request reconciles
        // immediately, even though no notification is sent on reconnect.
        assert_eq!(receive(&channel, Instant::now() + Duration::from_secs(10),
            async || Ok::<_, ()>(durable.get()), |found, _| found.is_some()).await.unwrap().unwrap().0, kind);
    }
    assert!(tokio::time::timeout(Duration::from_millis(2), not_for_other).await.is_err());
}
