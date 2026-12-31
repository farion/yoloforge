#[test]
fn registration_feature_sets_fit_server_limit_and_keep_publication() {
    for managed in [false, true] {
        for contained in [false, true] {
            let capabilities = runner_registration_capabilities(managed, contained, true);
            assert!(capabilities.len() <= MAX_RUNNER_CAPABILITIES);
            assert_eq!(
                capabilities
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                capabilities.len(),
                "Duplicate capabilities waste registration capacity"
            );
            for required in [
                REVIEWED_PUBLICATION_CAPABILITY,
                REVIEWED_MERGER_CAPABILITY,
                INTENT_RECOVERY_CAPABILITY,
                factory_protocol::SESSION_PROMPT_QUEUE_CAPABILITY,
            ] {
                assert!(capabilities.iter().any(|c| c == required));
            }
        }
    }
    assert!(
        runner_registration_capabilities(true, false, false).len() > 32,
        "Regression fixture must cover the old server limit"
    );
}
