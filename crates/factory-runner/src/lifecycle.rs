//! Structured ownership for runner tasks, including blocking jobs that cannot
//! be aborted once started. A scope must finish draining before its runtime exits.
use anyhow::Result;
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, Weak, atomic::{AtomicBool, Ordering}},
    task::{Context, Poll},
};
use tokio::{sync::{oneshot, Notify}, task::{AbortHandle, JoinError, JoinHandle}};

tokio::task_local! { static CURRENT: Arc<Group>; }

#[derive(Default)]
struct State {
    next: u64,
    stopping: bool,
    tasks: HashMap<u64, Option<AbortHandle>>,
    children: Vec<Arc<Group>>,
    panics: Vec<String>,
}

#[derive(Default)]
struct Group {
    state: Mutex<State>,
    changed: Notify,
    parent: Option<Weak<Group>>,
}

impl Group {
    fn child(parent: Option<&Arc<Group>>) -> Arc<Self> {
        Arc::new(Self { parent: parent.map(Arc::downgrade), ..Self::default() })
    }

    fn failed_task(&self, error: String) {
        self.state.lock().unwrap().panics.push(error.clone());
        self.changed.notify_one();
        if let Some(parent) = self.parent.as_ref().and_then(Weak::upgrade) {
            parent.failed_task(error);
        }
    }

    async fn failed(&self) {
        loop {
            let changed = self.changed.notified();
            if !self.state.lock().unwrap().panics.is_empty() { return; }
            changed.await;
        }
    }

    fn cancel(&self) {
        let mut state = self.state.lock().unwrap();
        state.stopping = true;
        for task in state.tasks.values().flatten() { task.abort(); }
        for child in &state.children { child.cancel(); }
    }

    fn drain(self: &Arc<Self>) -> std::pin::Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move {
            self.cancel();
            let mut errors = Vec::new();
            loop {
                let changed = self.changed.notified();
                let children = self.state.lock().unwrap().children.clone();
                for child in children {
                    if let Err(error) = child.drain().await { errors.push(error.to_string()); }
                    self.state.lock().unwrap().children.retain(|entry| !Arc::ptr_eq(entry, &child));
                }
                {
                    let mut state = self.state.lock().unwrap();
                    if state.tasks.is_empty() && state.children.is_empty() {
                        errors.append(&mut state.panics);
                        break;
                    }
                }
                changed.await;
            }
            anyhow::ensure!(errors.is_empty(), "Runner background task failed: {}", errors.join("; "));
            Ok(())
        })
    }
}

struct Completion {
    group: Arc<Group>,
    id: u64,
}

impl Drop for Completion {
    fn drop(&mut self) {
        let mut state = self.group.state.lock().unwrap();
        state.tasks.remove(&self.id);
        self.group.changed.notify_one();
    }
}

fn register() -> Option<Completion> {
    CURRENT.try_with(|group| {
        let mut state = group.state.lock().unwrap();
        let id = state.next;
        state.next += 1;
        state.tasks.insert(id, None);
        Completion { group: group.clone(), id }
    }).ok()
}

/// The scope owns the real JoinHandle; dropping the consumer never detaches it.
pub(crate) struct Task<T> {
    result: oneshot::Receiver<std::result::Result<T, JoinError>>,
    abort: AbortHandle,
    completion: Arc<Ready>,
}

#[derive(Default)]
struct Ready {
    delivered: AtomicBool,
    wakeup: Mutex<Option<Weak<Notify>>>,
}

impl Ready {
    fn deliver(&self) {
        self.delivered.store(true,Ordering::Release);
        if let Some(wakeup)=self.wakeup.lock().unwrap().as_ref().and_then(Weak::upgrade) {
            wakeup.notify_one();
        }
    }
}

impl<T> Task<T> {
    pub(crate) fn abort(&self) { self.abort.abort(); }
    pub(crate) fn is_finished(&self) -> bool { self.completion.delivered.load(Ordering::Acquire) }
    pub(crate) fn notify_when_finished(&self,wakeup:&Arc<Notify>) {
        *self.completion.wakeup.lock().unwrap()=Some(Arc::downgrade(wakeup));
        if self.is_finished() {wakeup.notify_one();}
    }
}

impl<T> Future for Task<T> {
    type Output = std::result::Result<T, JoinError>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.result).poll(cx).map(|result|
            result.expect("runner task supervisor must deliver its join result"))
    }
}

fn supervise<T: Send + 'static>(
    task: JoinHandle<T>, completion: Option<Completion>,
    caller: &'static std::panic::Location<'static>,
    children: Arc<Group>,
) -> Task<T> {
    let abort = task.abort_handle();
    let (send, result) = oneshot::channel();
    let delivered=Arc::new(Ready::default());
    let completion_signal=delivered.clone();
    if let Some(completion) = &completion {
        let mut state = completion.group.state.lock().unwrap();
        if state.stopping { task.abort(); }
        *state.tasks.get_mut(&completion.id).expect("registered task") = Some(abort.clone());
    }
    tokio::spawn(async move {
        let outcome = task.await;
        // A task is complete only after its descendants have been cancelled
        // and joined too (also on abort, replacement, or panic).
        if let Err(error) = children.drain().await {
            if completion.is_none() {
                eprintln!("Runner task descendants failed: {error:#}");
            }
        }
        if let (Some(completion), Err(error)) = (&completion, &outcome) {
            if error.is_panic() {
                completion.group.failed_task(format!("task spawned at {caller}: {error}"));
            }
        }
        let _ = send.send(outcome);
        completion_signal.deliver();
        drop(completion);
    });
    Task { result, abort, completion:delivered }
}

#[track_caller]
pub(crate) fn spawn<F>(future: F) -> Task<F::Output>
where F: Future + Send + 'static, F::Output: Send + 'static {
    let completion = register();
    let children = Group::child(completion.as_ref().map(|c| &c.group));
    let group = children.clone();
    let task = tokio::spawn(async move {
        CURRENT.scope(group, future).await
    });
    supervise(task, completion, std::panic::Location::caller(), children)
}

#[track_caller]
pub(crate) fn spawn_blocking<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Task<T> {
    let completion = register();
    let children = Group::child(completion.as_ref().map(|c| &c.group));
    let group = children.clone();
    let task = tokio::task::spawn_blocking(move || {
        CURRENT.sync_scope(group, job)
    });
    supervise(task, completion, std::panic::Location::caller(), children)
}

/// Record errors even if another branch wins the owner's select concurrently.
pub(crate) fn observe<T>(result: &Result<T>) {
    if let Err(error) = result {
        eprintln!("Runner background work stopped with an error: {error:#}");
    }
}

/// Cancellation of an inner scope leaves its ownership with the outer scope.
/// Thus dropping `run` on a signal cannot detach its in-progress cycle.
pub(crate) async fn scope<T>(future: impl Future<Output = Result<T>>) -> Result<T> {
    let parent = CURRENT.try_with(Arc::clone).ok();
    let group = Group::child(parent.as_ref());
    if let Some(parent) = &parent {
        let mut state = parent.state.lock().unwrap();
        if state.stopping { group.cancel(); }
        state.children.push(group.clone());
        parent.changed.notify_one();
    }
    let result = CURRENT.scope(group.clone(), async {
        tokio::select! {
            result = future => result,
            () = group.failed() => anyhow::bail!("Runner background task panicked"),
        }
    }).await;
    let drained = group.drain().await;
    if let Some(parent) = parent {
        parent.state.lock().unwrap().children.retain(|entry| !Arc::ptr_eq(entry, &group));
        parent.changed.notify_one();
    }
    match (result, drained) {
        (Err(error), Err(drain)) => Err(error.context(drain.to_string())),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Ok(value), Ok(())) => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::atomic::{AtomicUsize, Ordering}, time::Duration};

    #[tokio::test]
    async fn completion_wakes_only_after_the_join_result_is_available_and_survives_late_subscription() {
        let early=Arc::new(Notify::new());
        let task=spawn(async {17});
        task.notify_when_finished(&early);
        tokio::time::timeout(Duration::from_secs(1),early.notified()).await.unwrap();
        assert!(task.is_finished());
        let late=Arc::new(Notify::new());
        task.notify_when_finished(&late);
        tokio::time::timeout(Duration::from_millis(50),late.notified()).await.unwrap();
        assert_eq!(task.await.unwrap(),17);
    }

    struct Active(Arc<AtomicUsize>);
    impl Drop for Active {
        fn drop(&mut self) { self.0.fetch_sub(1, Ordering::SeqCst); }
    }

    #[test]
    fn shutdown_joins_blocking_timer_work_before_runtime_drop_on_every_exit() {
        for exit in ["dispatch error", "registration change", "GUI end", "SIGTERM", "Ctrl+C"] {
            let active = Arc::new(AtomicUsize::new(0));
            let counter = active.clone();
            crate::runtime::run(move || async move {
                let (entered, started) = oneshot::channel();
                let (release, released) = oneshot::channel();
                let (cancelled, stopping) = oneshot::channel();
                let mut shutdown = Box::pin(scope(async {
                    // This nested cycle is dropped by the same select used by serve.
                    tokio::select! {
                        result = scope(async {
                            let (_stop, stop) = oneshot::channel::<()>();
                            spawn_blocking(move || {
                                tokio::runtime::Handle::current().block_on(async move {
                                    counter.fetch_add(1, Ordering::SeqCst);
                                    let _active = Active(counter);
                                    let timer = tokio::time::sleep(Duration::from_secs(3600));
                                    tokio::pin!(timer);
                                    std::future::poll_fn(|cx| {
                                        assert!(timer.as_mut().poll(cx).is_pending());
                                        Poll::Ready(())
                                    }).await;
                                    entered.send(()).unwrap();
                                    let _ = stop.await;
                                    cancelled.send(()).unwrap();
                                    released.await.unwrap();
                                    // Query a timer after cancellation, before the runtime exits.
                                    timer.as_mut().reset(tokio::time::Instant::now());
                                    timer.await;
                                });
                            });
                            std::future::pending::<Result<()>>().await
                        }) => result,
                        _ = started => {
                            if exit == "dispatch error" { anyhow::bail!("dispatch error"); }
                            Ok(())
                        }
                    }
                }));
                // Drain must wait for the blocking job even after run/cycle was dropped.
                tokio::select! {
                    result = &mut shutdown => panic!("shutdown finished before blocking work: {result:?}"),
                    _ = stopping => (),
                }
                assert_eq!(active_count(&active), 1);
                release.send(()).unwrap();
                let result = shutdown.await;
                assert_eq!(result.is_err(), exit == "dispatch error");
                assert_eq!(active_count(&active), 0);
                Ok(())
            }).unwrap();
        }
    }

    fn active_count(active: &Arc<AtomicUsize>) -> usize { active.load(Ordering::SeqCst) }

    #[tokio::test]
    async fn repeated_cycles_join_all_descendants_and_release_timer_futures() {
        let active = Arc::new(AtomicUsize::new(0));
        scope(async {
            for _ in 0..32 {
                let worker_active = active.clone();
                let (entered, started) = oneshot::channel();
                scope(async {
                    spawn(async move {
                        spawn(async move {
                            worker_active.fetch_add(1, Ordering::SeqCst);
                            let _active = Active(worker_active);
                            let timer = tokio::time::sleep(Duration::from_secs(3600));
                            tokio::pin!(timer);
                            std::future::poll_fn(|cx| {
                                assert!(timer.as_mut().poll(cx).is_pending());
                                Poll::Ready(())
                            }).await;
                            entered.send(()).unwrap();
                            timer.await;
                        });
                        std::future::pending::<()>().await;
                    });
                    started.await.unwrap();
                    Ok(())
                }).await?;
                assert_eq!(active_count(&active), 0);
                let group = CURRENT.with(Arc::clone);
                let state = group.state.lock().unwrap();
                assert!(state.tasks.is_empty() && state.children.is_empty());
            }
            Ok(())
        }).await.unwrap();
    }

    #[tokio::test]
    async fn repeated_maintenance_and_interrupt_cycles_leave_no_blocking_jobs() {
        let active = Arc::new(AtomicUsize::new(0));
        for _ in 0..32 {
            scope(async {
                let mut stops = Vec::new();
                for _ in ["maintenance", "interrupts"] {
                    let active = active.clone();
                    let (stop, cancelled) = oneshot::channel::<()>();
                    let (entered, started) = oneshot::channel();
                    stops.push(stop);
                    crate::spawn_maintenance(move || {
                        tokio::runtime::Handle::current().block_on(async {
                            active.fetch_add(1, Ordering::SeqCst);
                            let _active = Active(active);
                            let timer = tokio::time::sleep(Duration::from_secs(3600));
                            tokio::pin!(timer);
                            std::future::poll_fn(|cx| {
                                assert!(timer.as_mut().poll(cx).is_pending());
                                Poll::Ready(())
                            }).await;
                            entered.send(()).unwrap();
                            tokio::select! { _ = cancelled => (), _ = timer => () }
                        });
                    });
                    started.await.unwrap();
                }
                assert_eq!(active_count(&active), 2);
                drop(stops);
                Ok(())
            }).await.unwrap();
            assert_eq!(active_count(&active), 0);
        }
    }

    #[tokio::test]
    async fn joining_a_replaced_task_also_joins_its_descendants() {
        let active = Arc::new(AtomicUsize::new(0));
        let worker_active = active.clone();
        scope(async {
            let (entered, started) = oneshot::channel();
            let task = spawn(async {
                spawn(async move {
                    worker_active.fetch_add(1, Ordering::SeqCst);
                    let _active = Active(worker_active);
                    entered.send(()).unwrap();
                    tokio::time::sleep(Duration::from_secs(3600)).await;
                });
                std::future::pending::<()>().await;
            });
            started.await.unwrap();
            task.abort();
            assert!(task.await.unwrap_err().is_cancelled());
            assert_eq!(active_count(&active), 0);
            Ok(())
        }).await.unwrap();
    }

    #[tokio::test]
    async fn descendant_panic_interrupts_a_still_running_parent_and_drains_it() {
        let active = Arc::new(AtomicUsize::new(0));
        let worker_active = active.clone();
        let error = scope(async {
            spawn(async move {
                worker_active.fetch_add(1, Ordering::SeqCst);
                let _active = Active(worker_active);
                spawn(async { panic!("descendant failure"); });
                std::future::pending::<()>().await;
            });
            std::future::pending::<Result<()>>().await
        }).await.unwrap_err();
        assert!(format!("{error:#}").contains("descendant failure"));
        assert_eq!(active_count(&active), 0);
    }

    #[tokio::test]
    async fn detached_panics_fail_the_scope_instead_of_being_lost() {
        for blocking in [false, true] {
            let error = scope(async {
                if blocking {
                    drop(spawn_blocking(|| panic!("blocking failure")));
                } else {
                    drop(spawn(async { panic!("async failure"); }));
                }
                std::future::pending::<Result<()>>().await
            }).await.unwrap_err();
            assert!(format!("{error:#}").contains("failure"));
        }
    }
}
