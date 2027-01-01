#[test]
fn stateless_intent_validation_has_one_run_even_after_interruption_or_repair() {
    for current in [false, true] {
        for validated in [false, true] {
            for latest in [
                None,
                Some("queued"),
                Some("running"),
                Some("succeeded"),
                Some("failed"),
                Some("script_error"),
                Some("interrupted"),
            ] {
                assert_eq!(
                    validation_required(current, validated, latest),
                    current && !validated && latest.is_none()
                );
            }
        }
    }
    // A consumed attempt is repaired without re-executing the script.
    assert!(!validation_required(true, false, Some("interrupted")));
    assert!(!validation_required(true, false, Some("running")));
    assert!(!validation_required(false, false, Some("interrupted")));
}
