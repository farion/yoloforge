#[test]
fn stateless_native_intent_input_never_takes_manual_ownership() {
    let source = include_str!("../../../../../src/store/session_prompt_queue.rs");
    let admission = source.split("pub(crate) fn admit_session_prompt_with_delivery(").nth(1).unwrap()
        .split("pub fn change_prompt_delivery(").next().unwrap();
    assert!(!admission.contains("take_over("));
    assert!(!admission.contains("hold_for_followup("));
    assert!(!admission.contains("TicketState::ManualHeld"));
    assert!(admission.contains("supersede_for_native_input(tx, root)?"));
    // Keep ownership changes and insertion in the same mutation transaction.
    assert!(admission.contains("insert_queued_prompt(tx, command.id"));
    let directions = source.split("fn queued_directions(").nth(1).unwrap()
        .split("#[test]").next().unwrap();
    assert!(directions.contains("ORDER BY q.sequence"));
    assert!(!directions.contains("LIMIT"));
    assert!(!directions.contains(".take("),
        "Review and rework must receive every accepted requirement, without truncation");
}
