#[test]
fn stateless_new_intents_are_fresh_unless_explicitly_submitted_to_a_session() {
    let root = CommandId::new();
    for requested in [None, Some(root)] {
        assert!(matches!(initial_route(requested, false), Route::New));
    }
    assert!(matches!(initial_route(None, true), Route::New));
    assert!(matches!(initial_route(Some(root), true), Route::Session(actual) if actual == root));
}
