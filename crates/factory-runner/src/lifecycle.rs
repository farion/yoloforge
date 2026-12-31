//! Structured ownership for runner tasks, including blocking jobs that cannot
//! be aborted once started. A scope must finish draining before its runtime exits.
use anyhow::Result;
use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
    task::{Context, Poll},
};
use tokio::{
    sync::{oneshot, Notify},
    task::{AbortHandle, JoinError, JoinHandle},
};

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
    scope_owner: Weak<Group>,
    state: Mutex<State>,
    changed: Notify,
    parent: Option<Weak<Group>>,
}

impl Group {
    fn child(parent: Option<&Arc<Group>>) -> Arc<Self> {
        let scope_owner = parent
            .map(|group| group.scope_owner.clone())
            .unwrap_or_default();
        Arc::new(Self {
            parent: parent.map(Arc::downgrade),
            scope_owner,
            ..Self::default()
        })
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
            if !self.state.lock().unwrap().panics.is_empty() {
                return;
            }
            changed.await;
        }
    }

    fn cancel(&self) {
        let mut state = self.state.lock().unwrap();
        state.stopping = true;
        for task in state.tasks.values().flatten() {
            task.abort();
        }
        for child in &state.children {
            child.cancel();
        }
    }

    fn drain(self: &Arc<Self>) -> std::pin::Pin<Box<dyn Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move {
            self.cancel();
            let mut errors = Vec::new();
            loop {
                let changed = self.changed.notified();
                let children = self.state.lock().unwrap().children.clone();
                for child in children {
                    if let Err(error) = child.drain().await {
                        errors.push(error.to_string());
                    }
                    self.state
                        .lock()
                        .unwrap()
                        .children
                        .retain(|entry| !Arc::ptr_eq(entry, &child));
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
            anyhow::ensure!(
                errors.is_empty(),
                "Runner background task failed: {}",
                errors.join("; ")
            );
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
    CURRENT
        .try_with(|group| {
            let mut state = group.state.lock().unwrap();
            let id = state.next;
            state.next += 1;
            state.tasks.insert(id, None);
            Completion {
                group: group.clone(),
                id,
            }
        })
        .ok()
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
        self.delivered.store(true, Ordering::Release);
        if let Some(wakeup) = self.wakeup.lock().unwrap().as_ref().and_then(Weak::upgrade) {
            wakeup.notify_one();
        }
    }
}

impl<T> Task<T> {
    pub(crate) fn abort(&self) {
        self.abort.abort();
    }
    pub(crate) fn is_finished(&self) -> bool {
        self.completion.delivered.load(Ordering::Acquire)
    }
    pub(crate) fn notify_when_finished(&self, wakeup: &Arc<Notify>) {
        *self.completion.wakeup.lock().unwrap() = Some(Arc::downgrade(wakeup));
        if self.is_finished() {
            wakeup.notify_one();
        }
    }
}

impl<T> Future for Task<T> {
    type Output = std::result::Result<T, JoinError>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.result)
            .poll(cx)
            .map(|result| result.expect("runner task supervisor must deliver its join result"))
    }
}

fn supervise<T: Send + 'static>(
    task: JoinHandle<T>,
    completion: Option<Completion>,
    caller: &'static std::panic::Location<'static>,
    children: Arc<Group>,
) -> Task<T> {
    let abort = task.abort_handle();
    let (send, result) = oneshot::channel();
    let delivered = Arc::new(Ready::default());
    let completion_signal = delivered.clone();
    if let Some(completion) = &completion {
        let mut state = completion.group.state.lock().unwrap();
        if state.stopping {
            task.abort();
        }
        *state
            .tasks
            .get_mut(&completion.id)
            .expect("registered task") = Some(abort.clone());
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
                completion
                    .group
                    .failed_task(format!("task spawned at {caller}: {error}"));
            }
        }
        let _ = send.send(outcome);
        completion_signal.deliver();
        drop(completion);
    });
    Task {
        result,
        abort,
        completion: delivered,
    }
}

/// Work owned by the enclosing runner cycle, surviving short dispatch passes.
/// The cycle still cancels and joins it on disconnect or shutdown.
pub(crate) fn spawn_in_scope<F>(future: F) -> Task<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match CURRENT
        .try_with(|group| group.scope_owner.upgrade())
        .ok()
        .flatten()
    {
        Some(owner) => CURRENT.sync_scope(owner, || spawn(future)),
        None => spawn(future),
    }
}

#[track_caller]
pub(crate) fn spawn<F>(future: F) -> Task<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let completion = register();
    let children = Group::child(completion.as_ref().map(|c| &c.group));
    let group = children.clone();
    let task = tokio::spawn(async move { CURRENT.scope(group, future).await });
    supervise(task, completion, std::panic::Location::caller(), children)
}

#[track_caller]
pub(crate) fn spawn_blocking<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
) -> Task<T> {
    let completion = register();
    let children = Group::child(completion.as_ref().map(|c| &c.group));
    let group = children.clone();
    let task = tokio::task::spawn_blocking(move || CURRENT.sync_scope(group, job));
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
    let group = Arc::new_cyclic(|owner| Group {
        parent: parent.as_ref().map(Arc::downgrade),
        scope_owner: owner.clone(),
        ..Group::default()
    });
    if let Some(parent) = &parent {
        let mut state = parent.state.lock().unwrap();
        if state.stopping {
            group.cancel();
        }
        state.children.push(group.clone());
        parent.changed.notify_one();
    }
    let result = CURRENT
        .scope(group.clone(), async {
            tokio::select! {
                result = future => result,
                () = group.failed() => anyhow::bail!("Runner background task panicked"),
            }
        })
        .await;
    let drained = group.drain().await;
    if let Some(parent) = parent {
        parent
            .state
            .lock()
            .unwrap()
            .children
            .retain(|entry| !Arc::ptr_eq(entry, &group));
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
#[path = "../tests/unit/lifecycle/tests.rs"]
mod tests;
