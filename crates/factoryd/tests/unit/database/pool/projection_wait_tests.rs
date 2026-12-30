use super::*;
use deadpool::managed::{Manager as NativeManager, Metrics, RecycleResult};
use std::sync::atomic::{AtomicUsize, Ordering};

struct FakeManager {
    connects: Arc<AtomicUsize>,
    unavailable: bool,
}
impl NativeManager for FakeManager {
    type Type = usize;
    type Error = Error;
    async fn create(&self) -> Result<usize> {
        if self.unavailable { return Err(Error::Configuration("Database unavailable".into())); }
        Ok(self.connects.fetch_add(1, Ordering::SeqCst))
    }
    async fn recycle(&self, _: &mut usize, _: &Metrics) -> RecycleResult<Error> { Ok(()) }
}
fn fake(capacity: usize, unavailable: bool) -> deadpool::managed::Pool<FakeManager> {
    deadpool::managed::Pool::builder(FakeManager { connects: Default::default(), unavailable })
        .config(pool_config(capacity, Duration::from_secs(2)))
        .runtime(deadpool::Runtime::Tokio1).build().unwrap()
}

#[test]
fn stateless_measure_history_contention_on_scheduler_admission() {
    driver::wait(async {
        let history=fake(1,false);
        let scheduler=fake(crate::background::parallelism("scheduler"),false);
        let held=history.get().await.unwrap();
        let started=std::time::Instant::now();
        let mut shared=Box::pin(history.get());
        assert!(futures_util::poll!(&mut shared).is_pending());
        let mut independent=Box::pin(scheduler.get());
        let lease=futures_util::poll!(&mut independent);
        let separate_wait=started.elapsed();
        assert!(lease.is_ready());
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(futures_util::poll!(&mut shared).is_pending());
        drop(held);
        drop(shared.await.unwrap());
        eprintln!("Deadpool, history held 40ms: shared {:?}, separate {:?}",
            started.elapsed(),separate_wait);
    });
}

#[test]
fn stateless_native_projection_capacity_waits_independently_and_reuses_the_reserved_object() {
    driver::wait(async {
        let projections = fake(1, false);
        let requests = fake(4, false);
        let held = projections.get().await.unwrap();
        let identity = *held;
        let mut queued = Box::pin(projections.get());
        assert!(futures_util::poll!(&mut queued).is_pending());
        assert_eq!(projections.status().waiting, 1);
        drop(requests.get().await.unwrap());
        drop(held);
        assert_eq!(*queued.await.unwrap(), identity);
        assert_eq!(projections.manager().connects.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn stateless_native_pool_cancelled_acquisition_does_not_consume_reserved_capacity() {
    driver::wait(async {
        let pool = fake(1, false);
        let held = pool.get().await.unwrap();
        let mut waiting = Box::pin(pool.get());
        assert!(futures_util::poll!(&mut waiting).is_pending());
        drop(waiting);
        assert_eq!(pool.status().waiting, 0);
        drop(held);
        drop(pool.get().await.unwrap());
        assert_eq!(pool.status().available, 1);
        assert_eq!(pool.manager().connects.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn stateless_native_pool_failure_and_discard_do_not_recycle_unclean_sessions() {
    driver::wait(async {
        let unavailable = fake(1, true);
        assert!(matches!(unavailable.get().await, Err(deadpool::managed::PoolError::Backend(
            Error::Configuration(message))) if message == "Database unavailable"));
        assert_eq!(unavailable.status().size, 0);
        let pool = fake(1, false);
        let client = pool.get().await.unwrap();
        let first = *client;
        // Same native detach operation used for failed lease cleanup/unwinding.
        let _ = deadpool::managed::Object::take(client);
        assert_eq!(pool.status().size, 0);
        assert_ne!(*pool.get().await.unwrap(), first);
    });
}

#[test]
fn stateless_projection_consumers_have_independent_reserved_capacity() {
    for (kind,source) in [
        ("statistics",include_str!("../../../../src/store/statistics.rs")),
        ("decisions",include_str!("../../../../src/store/direct_decisions.rs")),
        ("tokens",include_str!("../../../../src/store/usage_totals.rs")),
        ("purges",include_str!("../../../../src/store/input_purges.rs")),
        ("scheduler",include_str!("../../../../src/store/scheduler/tick.rs")),
    ] {
        assert!(source.contains(&format!("self.0.background(\"{kind}\")?")));
    }
    let decisions = include_str!("../../../../src/store/direct_decisions.rs");
    assert!(decisions.find("drop(db)").unwrap() < decisions.rfind("self.0.background(\"decisions\")").unwrap());
    let tokens = include_str!("../../../../src/store/usage_totals.rs");
    assert!(tokens.find("drop(db)").unwrap() < tokens.find(".replace(changed_ids,fresh").unwrap());
    assert!(tokens.contains("command_id=$1 AND revision=$2"));
    assert!(decisions.contains("USING unnest($1::text[],$2::text[]) batch(id,rev)"));
    assert!(decisions.contains("w.command_id=batch.id AND w.revision=batch.rev::bigint RETURNING"));
}
