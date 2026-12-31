use super::*;

#[tokio::test]
async fn stateless_provider_changes_survive_reads_reconnects_and_absent_receivers() {
    let changes = CatalogChanges::default();
    let mut before = changes.subscribe();
    let initial = *before.borrow_and_update();
    changes.signal();
    let committed = *before.borrow();
    assert_ne!(initial, committed);
    // Simulate a provider mutation arriving during the durable catalog read.
    tokio::time::timeout(std::time::Duration::from_millis(100), before.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(*before.borrow_and_update(), committed);
    assert!(!before.has_changed().unwrap());
    drop(before);
    changes.signal();
    let after = changes.subscribe();
    assert_ne!(
        *after.borrow(),
        committed,
        "A reconnect must receive a fresh revision without a receiver being present"
    );
    let restarted = CatalogChanges::default();
    assert_ne!(
        *after.borrow(),
        *restarted.subscribe().borrow(),
        "A Factory restart must invalidate old Runner cursors"
    );
}
