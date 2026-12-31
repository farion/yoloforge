#[test]
fn stateless_new_intents_are_fresh_unless_explicitly_submitted_to_a_session() {
    let root = CommandId::new();
    for requested in [None, Some(root)] {
        assert!(matches!(initial_route(requested, false), Route::New));
    }
    assert!(matches!(initial_route(None, true), Route::New));
    assert!(matches!(initial_route(Some(root), true), Route::Session(actual) if actual == root));
}

#[test]
fn stateless_title_metadata_cannot_block_implementation_dispatch() {
    for error in [
        StoreError::WorkConflict,
        StoreError::RevisionConflict(Revision(2)),
        StoreError::Invalid("model missing"),
    ] {
        assert!(title_needs_rollback(Err(error)).unwrap());
    }
    assert!(!title_needs_rollback(Ok(Route::Pending)).unwrap());
    assert!(matches!(
        title_needs_rollback(Err(StoreError::Internal)),
        Err(StoreError::Internal)
    ));
}
