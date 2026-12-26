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
fn stateless_projection_consumers_share_reserved_capacity_without_contention_reschedules() {
    for source in [
        include_str!("../../../../src/store/statistics.rs"),
        include_str!("../../../../src/store/direct_decisions.rs"),
        include_str!("../../../../src/store/usage_totals.rs"),
        include_str!("../../../../src/store/input_purges.rs"),
    ] {
        assert!(source.contains("self.0.projection()?"));
        assert!(!source.contains("try_projection()"));
    }
    let decisions = include_str!("../../../../src/store/direct_decisions.rs");
    assert!(decisions.find("drop(db)").unwrap() < decisions.find("self.0.background_write()").unwrap());
    let tokens = include_str!("../../../../src/store/usage_totals.rs");
    assert!(tokens.find("drop(db)").unwrap() < tokens.find(".replace(changed_ids,fresh").unwrap());
    assert!(tokens.contains("command_id=$1 AND revision=$2"));
    assert!(decisions.contains("command_id=$1 AND revision=$2"));
}
