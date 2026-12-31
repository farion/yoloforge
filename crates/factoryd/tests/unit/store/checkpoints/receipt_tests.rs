use super::*;

#[test]
fn stateless_snapshot_receipt_replays_only_the_immutable_snapshot_identity() {
    assert!(snapshot_receipt(None, None).unwrap().is_none());
    let saved = || Some(("original digest".into(), 29_764_311, None));
    let receipt = snapshot_receipt(saved(), None).unwrap().unwrap();
    assert_eq!(receipt.sha256, "original digest");
    assert_eq!(receipt.bytes, 29_764_311);
    assert!(matches!(
        snapshot_receipt(saved(), Some("new snapshot")),
        Err(StoreError::WorkConflict)
    ));
    let direct = || Some(("direct digest".into(), 42, Some("commit".into())));
    assert!(snapshot_receipt(direct(), Some("commit"))
        .unwrap()
        .is_some());
    assert!(matches!(
        snapshot_receipt(direct(), None),
        Err(StoreError::WorkConflict)
    ));
    assert!(matches!(
        snapshot_receipt(direct(), Some("other")),
        Err(StoreError::WorkConflict)
    ));
}
