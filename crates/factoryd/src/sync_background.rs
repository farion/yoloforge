//! Bounded independent project jobs. No database lease spans a retry wait.
use crate::store::Store;
use factory_core::ProjectId;
use factory_platform::sync_retry::Retry;
use futures_util::FutureExt;
use std::future::Future;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

pub async fn run(store: Store, stopping: Arc<AtomicBool>) {
    let mut retry = Retry::default();
    loop {
        let initial = store.clone();
        match tokio::task::spawn_blocking(move || initial.initialize_sync_work()).await {
            Ok(Ok(())) => break,
            error => eprintln!("Initial project synchronization failed: {error:?}; retrying"),
        }
        if stopping.load(Ordering::Relaxed) {
            return;
        }
        tokio::time::sleep(retry.next_delay()).await;
    }
    let wakeup = store.scheduler_wakeup();
    let reader = store.clone();
    let maintenance = Arc::new(std::sync::Mutex::new(BTreeMap::<ProjectId, Instant>::new()));
    drive(
        move || {
            let store = reader.clone();
            async move { store.next_sync_work().await }
        },
        move |id, mut completed| {
            let store = store.clone();
            let maintenance = maintenance.clone();
            async move {
                tokio::task::spawn_blocking(move || {
                    for (index, (operation, work)) in [
                        (
                            "project synchronization",
                            Store::refresh_project_sync_step as fn(&Store, ProjectId) -> _,
                        ),
                        ("Git observations", Store::refresh_read_observations),
                        ("merge preparation", Store::prepare_project_merger_step),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if completed[index] {
                            continue;
                        }
                        let started = Instant::now();
                        let result = work(&store, id);
                        eprintln!(
                            "Sync {id} {operation}: {} ms",
                            started.elapsed().as_millis()
                        );
                        match result {
                            Ok(()) => completed[index] = true,
                            Err(error) => {
                                eprintln!("{operation} for {id} failed: {error:?}; retrying")
                            }
                        }
                    }
                    // Piggyback on project activity; no idle scans, SQL leases or
                    // maintenance in the HTTP path. A busy ref lock is retried
                    // independently of successful sync work.
                    let due = maintenance
                        .lock()
                        .unwrap()
                        .get(&id)
                        .is_none_or(|next| *next <= Instant::now());
                    if due {
                        let delay = match store.pack_sync_refs(id) {
                            Ok(()) => 86400,
                            Err(error) => {
                                eprintln!("Git pack-refs for {id} failed: {error:?}");
                                300
                            }
                        };
                        maintenance
                            .lock()
                            .unwrap()
                            .insert(id, Instant::now() + std::time::Duration::from_secs(delay));
                    }
                    completed
                })
                .await
                .unwrap_or([false; 3])
            }
        },
        stopping,
        wakeup,
    )
    .await;
}

async fn drive<N, NF, W, WF>(
    next: N,
    work: W,
    stopping: Arc<AtomicBool>,
    wakeup: Arc<tokio::sync::Notify>,
) where
    N: Fn() -> NF,
    NF: Future<Output = BTreeSet<ProjectId>>,
    W: Fn(ProjectId, [bool; 3]) -> WF + Clone + Send + 'static,
    WF: Future<Output = [bool; 3]> + Send + 'static,
{
    let mut pending = VecDeque::new();
    let mut queued = BTreeSet::new();
    let mut running = BTreeSet::new();
    let mut retries = BTreeMap::<ProjectId, (Retry, Instant, [bool; 3])>::new();
    let mut jobs = tokio::task::JoinSet::new();
    loop {
        if stopping.load(Ordering::Relaxed) {
            break;
        }
        let now = Instant::now();
        for (&id, (_, due, _)) in &retries {
            if *due <= now && !running.contains(&id) && queued.insert(id) {
                pending.push_back(id);
            }
        }
        while jobs.len() < 4 {
            let Some(index) = pending.iter().position(|id| !running.contains(id)) else {
                break;
            };
            let id = pending.remove(index).expect("pending index");
            queued.remove(&id);
            running.insert(id);
            let work = work.clone();
            let completed = retries.get(&id).map_or([false; 3], |(_, _, done)| *done);
            jobs.spawn(async move {
                let result = std::panic::AssertUnwindSafe(async move { work(id, completed).await })
                    .catch_unwind()
                    .await;
                (id, result.unwrap_or([false; 3]))
            });
        }
        let deadline = retries
            .iter()
            .filter(|(id, _)| !running.contains(id) && !queued.contains(id))
            .map(|(_, (_, due, _))| *due)
            .min();
        tokio::select! {
            projects = next() => {
                for id in projects {
                    retries.remove(&id);
                    if queued.insert(id) { pending.push_back(id); }
                }
            },
            Some(result) = jobs.join_next(), if !jobs.is_empty() => {
                match result {
                    Ok((id, completed)) => {
                        running.remove(&id);
                        if completed==[true;3] { retries.remove(&id); }
                        else {
                            let entry = retries.entry(id).or_insert_with(|| (Retry::default(), Instant::now(),completed));
                            entry.1 = Instant::now() + entry.0.next_delay();
                            entry.2=if queued.contains(&id) {[false;3]} else {completed};
                        }
                    },
                    Err(error) => eprintln!("Project sync task failed: {error}"),
                }
            },
            _ = async {
                if let Some(due) = deadline { tokio::time::sleep_until(due.into()).await; }
                else { std::future::pending::<()>().await; }
            } => {},
            _ = wakeup.notified() => {},
        }
    }
    // Blocking Git work owns its resources until completion, including shutdown.
    while jobs.join_next().await.is_some() {}
}

#[cfg(test)]
#[path = "../tests/unit/sync_background.rs"]
mod tests;
