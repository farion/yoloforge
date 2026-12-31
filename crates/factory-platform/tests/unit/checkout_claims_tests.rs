use super::*;
use crate::checkout;

#[test]
fn chat_occupancy_survives_lock_release_and_only_its_owner_can_reconcile_it() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().to_str().unwrap();
    checkout::prepare(path, "main").unwrap();
    let lock = checkout::lock(path).unwrap();
    assert!(!active(&lock).unwrap());
    assert!(reconcile(&lock, "runner-a-journal", true).unwrap());
    drop(lock); // Runner restart does not relinquish an executing Chat's files.
    let lock = checkout::lock(path).unwrap();
    assert!(active(&lock).unwrap());
    assert!(reconcile(&lock, "runner-b-journal", true).unwrap());
    assert!(
        reconcile(&lock, "runner-a-journal", false).unwrap(),
        "Another Runner still owns a Chat"
    );
    drop(lock);
    let lock = checkout::lock(path).unwrap();
    assert!(
        active(&lock).unwrap(),
        "A desktop worker sees the same durable resource claim"
    );
    assert!(!reconcile(&lock, "runner-b-journal", false).unwrap());
    assert!(!active(&lock).unwrap());
}

#[test]
fn damaged_occupancy_is_reported_instead_of_overwriting_other_owners() {
    let temp = tempfile::tempdir().unwrap();
    checkout::prepare(temp.path().to_str().unwrap(), "main").unwrap();
    let lock = checkout::lock(temp.path().to_str().unwrap()).unwrap();
    let path = file(&lock).unwrap();
    std::fs::write(&path, "broken").unwrap();
    assert!(active(&lock)
        .unwrap_err()
        .to_string()
        .contains("Chat-Checkout-Belegung"));
    assert!(reconcile(&lock, "runner", false).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken");
}
