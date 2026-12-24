use factory_core::RunnerId;
use std::{collections::BTreeMap, sync::{Arc, Mutex, Weak}};
use tokio::sync::Notify;
use tokio::time::Instant;

/// Subscribe before each read. A timeout does one final durable read; it is
/// also the fallback for readiness changes that have no command transaction.
/// Use a fixed future type instead of a lending AsyncFnMut future so callers
/// borrowing request data retain their Send implementation for Axum handlers.
pub(crate) async fn receive<T, E, F>(
    channel: &Notify, deadline: Instant,
    mut read: impl FnMut() -> F,
    ready: impl Fn(&T, bool) -> bool,
) -> Result<T, E>
where
    F: std::future::Future<Output = Result<T, E>>,
{
    receive_scheduled(channel,deadline,|| {
        let read=read();
        async move {read.await.map(|work|(work,None))}
    },ready).await
}

pub(crate) async fn receive_scheduled<T,E,F>(
    channel:&Notify,deadline:Instant,mut read:impl FnMut()->F,
    ready:impl Fn(&T,bool)->bool,
)->Result<T,E>
where F:std::future::Future<Output=Result<(T,Option<Instant>),E>> {
    let mut woken = false;
    loop {
        let changed = channel.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        let (work,due) = read().await?;
        if ready(&work, woken) || Instant::now() >= deadline { return Ok(work); }
        woken = tokio::time::timeout_at(due.map_or(deadline,|due|due.min(deadline)), changed).await.is_ok();
    }
}

#[tokio::test]
async fn stateless_notification_during_the_durable_read_is_not_lost() {
    let channel=Notify::new();
    let reads=std::cell::Cell::new(0);
    let result=tokio::time::timeout(std::time::Duration::from_millis(50),
        receive(&channel,Instant::now()+std::time::Duration::from_secs(20),||async {
            reads.set(reads.get()+1);
            if reads.get()==1 {channel.notify_waiters();}
            Ok::<_,()>(reads.get())
        },|_,woken|woken)).await.unwrap().unwrap();
    assert_eq!(result,2);
}

#[test]
fn stateless_runner_revision_survives_listener_turnover_and_only_changes_for_its_inputs() {
    let wakes=Wakeups::default();
    let runner=RunnerId::new();
    let other=RunnerId::new();
    let channel=wakes.channel(runner);
    assert_eq!(wakes.revision(runner),0);
    drop(channel);
    wakes.wake(runner);
    assert_eq!(wakes.revision(runner),1);
    assert_eq!(wakes.revision(other),0);
    let _next=wakes.channel(runner);
    assert_eq!(wakes.revision(runner),1);
    wakes.wake_all();
    assert_eq!(wakes.revision(runner),2);
}

#[tokio::test]
async fn stateless_queue_uses_its_stored_deadline_and_does_not_read_while_idle() {
    let channel=Notify::new();
    let calls=std::cell::Cell::new(0);
    let due=Instant::now()+std::time::Duration::from_millis(20);
    let result=tokio::time::timeout(std::time::Duration::from_millis(200),
        receive_scheduled(&channel,Instant::now()+std::time::Duration::from_secs(20),||async {
            calls.set(calls.get()+1);
            let ready=Instant::now()>=due;
            Ok::<_,()>((ready,(!ready).then_some(due)))
        },|ready,_|*ready)).await.unwrap().unwrap();
    assert!(result);
    assert_eq!(calls.get(),2,"Only the initial read and the actual job deadline may read the queue");
}

#[tokio::test]
async fn stateless_unrelated_events_do_not_finish_an_empty_queue_receive() {
    let channel=Notify::new();
    let calls=std::cell::Cell::new(0);
    let receive=receive(&channel,Instant::now()+std::time::Duration::from_secs(20),||async {
        calls.set(calls.get()+1);
        if calls.get()==1 {channel.notify_waiters();}
        Ok::<_,()>(Vec::<u8>::new())
    },|work,_|!work.is_empty());
    assert!(tokio::time::timeout(std::time::Duration::from_millis(20),receive).await.is_err());
    assert_eq!(calls.get(),2);
}
/// A hint, not a second queue: commands and ownership live in the Store.
#[derive(Default)]
pub(crate) struct Wakeups {
    channels: Mutex<BTreeMap<RunnerId, RunnerWakeup>>,
    pub(crate) events: Notify,
    pub(crate) sync: crate::sync_work::SyncWork,
    background: Mutex<BTreeMap<String, Arc<Notify>>>,
}

#[derive(Default)]
struct RunnerWakeup {
    channel: Weak<Notify>,
    revision: u64,
}

impl Wakeups {
    pub(crate) fn background(&self, kind: &str) -> Arc<Notify> {
        self.background.lock().unwrap().entry(kind.to_owned()).or_default().clone()
    }

    pub(crate) fn background_all(&self) {
        for channel in self.background.lock().unwrap().values() { channel.notify_one(); }
    }

    pub(crate) fn channel(&self, runner: RunnerId) -> Arc<Notify> {
        let mut channels = self.channels.lock().unwrap();
        let entry=channels.entry(runner).or_default();
        if let Some(channel) = entry.channel.upgrade() {
            return channel;
        }
        let channel = Arc::new(Notify::new());
        entry.channel=Arc::downgrade(&channel);
        channel
    }

    pub(crate) fn revision(&self,runner:RunnerId)->u64 {
        self.channels.lock().unwrap().entry(runner).or_default().revision
    }

    pub(crate) fn wake(&self, runner: RunnerId) {
        let mut channels=self.channels.lock().unwrap();
        let entry=channels.entry(runner).or_default();
        entry.revision=entry.revision.wrapping_add(1);
        if let Some(channel) = entry.channel.upgrade() {
            channel.notify_waiters();
        }
    }

    pub(crate) fn wake_all(&self) {
        for entry in self.channels.lock().unwrap().values_mut() {
            entry.revision=entry.revision.wrapping_add(1);
            if let Some(channel)=entry.channel.upgrade() {channel.notify_waiters();}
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
        let scanned = std::cell::Cell::new(Some(scanned));
        let inbox = receive(&channel, Instant::now() + Duration::from_secs(10), || async {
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
            || async { Ok::<_, ()>(durable.get()) }, |found, _| found.is_some()).await.unwrap().unwrap().0, kind);
    }
    assert!(tokio::time::timeout(Duration::from_millis(2), not_for_other).await.is_err());
}

#[tokio::test]
async fn stateless_long_poll_future_is_send_with_borrowed_request_data() {
    fn require_send<T: Send>(future: T) -> T { future }
    let channel = Notify::new();
    let headers = axum::http::HeaderMap::new();
    let work = receive(&channel, Instant::now(), || async {
        tokio::task::yield_now().await;
        Ok::<_, ()>(headers.len())
    }, |_, _| false);
    assert_eq!(require_send(work).await, Ok(0));
}
