#[test]
fn stateless_shared_candidate_validation_has_one_run_and_only_interruptions_are_repeated() {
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
                    current && !validated && (latest.is_none() || latest == Some("interrupted"))
                );
            }
        }
    }
    // A disconnected runner retries the same candidate, not an agent prompt.
    assert!(validation_required(true, false, Some("interrupted")));
    assert!(!validation_required(true, false, Some("running")));
    assert!(!validation_required(false, false, Some("interrupted")));
}
