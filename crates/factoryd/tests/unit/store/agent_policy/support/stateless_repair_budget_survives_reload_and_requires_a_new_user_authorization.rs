#[test]
fn stateless_repair_budget_survives_reload_and_requires_a_new_user_authorization() {
    assert!(repair_available(None, None));
    // The baseline receipt survives process restarts; command IDs, actors and
    // scheduler timestamps deliberately do not participate in this decision.
    // Serialize the row itself, because JSON null cannot distinguish no row
    // from a row whose authorization_sequence is SQL NULL.
    let row = serde_json::to_string(&(true, None::<u64>)).unwrap();
    for _new_command in [CommandId::new(), CommandId::new(), CommandId::new()] {
        let (exists, generation): (bool, Option<u64>) = serde_json::from_str(&row).unwrap();
        assert!(exists);
        assert!(!repair_available(None, Some(generation)));
    }
    assert!(repair_available(Some(41), Some(None)));
    assert!(!repair_available(Some(41), Some(Some(41))));
    assert!(repair_available(Some(42), Some(Some(41))));
    assert!(!repair_available(Some(42), Some(Some(42))));
}
