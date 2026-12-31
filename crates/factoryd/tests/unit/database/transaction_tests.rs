use super::*;

#[test]
fn stateless_commit_callbacks_run_after_success_and_never_after_failure_or_cancellation() {
    let published = Cell::new(0);
    let committed = Cell::new(false);
    wait(after_commit(
        async {
            assert_eq!(published.get(), 0);
            committed.set(true);
            Ok::<_, Error>(())
        },
        || {
            assert!(committed.get());
            published.set(published.get() + 1);
        },
    ))
    .unwrap();
    assert_eq!(published.get(), 1);
    assert!(wait(after_commit(async { Err(Error::Closed) }, || published.set(99))).is_err());
    assert_eq!(published.get(), 1);
    wait(async {
        let mut cancelled = Box::pin(after_commit(std::future::pending::<Result<()>>(), || {
            published.set(99)
        }));
        assert!(futures_util::poll!(&mut cancelled).is_pending());
        drop(cancelled);
    });
    assert_eq!(published.get(), 1);
}

fn disconnected() -> Connection<'static> {
    Connection {
        workflow: false,
        driver: RefCell::new(Driver::Closed),
        sync_projects: Default::default(),
        url: String::new(),
        broken: Default::default(),
        embedded: None,
        work_wakeups: Some(Default::default()),
        statement_counts: Default::default(),
    }
}

#[test]
fn stateless_failed_or_dropped_transaction_restores_pending_projects_without_publishing() {
    for fail_commit in [false, true] {
        let db = disconnected();
        let previous = factory_core::ProjectId::new();
        let uncommitted = factory_core::ProjectId::new();
        db.sync_project_on_commit(previous);
        let tx = Transaction::new(db);
        let pending = tx.sync_projects.clone();
        tx.sync_project_on_commit(uncommitted);
        tx.wake_events_on_commit();
        tx.wake_sync_on_commit();
        if fail_commit {
            assert!(matches!(tx.commit(), Err(Error::Closed)));
        } else {
            drop(tx);
        }
        assert_eq!(*pending.lock().unwrap(), BTreeSet::from([previous]));
    }
}

#[test]
fn stateless_unwinding_transaction_drops_pending_projects_without_publication() {
    let db = disconnected();
    let pending = db.sync_projects.clone();
    let broken = db.broken.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let tx = Transaction::new(db);
        tx.sync_project_on_commit(factory_core::ProjectId::new());
        panic!("aborted business operation");
    }));
    assert!(result.is_err());
    assert!(pending.lock().unwrap().is_empty());
    assert!(broken.load(Ordering::Acquire));
}
