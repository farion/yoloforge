#[test]
fn no_intents_is_opt_in_and_does_not_remove_chat_tools() {
    let base = [
        "factory-runner",
        "--id",
        "00000000-0000-4000-8000-000000000001",
        "--name",
        "test",
    ];
    assert!(!Args::try_parse_from(base).unwrap().no_intents);
    assert!(
        Args::try_parse_from(base.into_iter().chain(["--no-intents"]))
            .unwrap()
            .no_intents
    );
    let normal = runner_registration_capabilities(true, false, false);
    let restricted = runner_registration_capabilities(true, false, true);
    assert!(!normal
        .iter()
        .any(|c| c == factory_protocol::NO_INTENTS_CAPABILITY));
    assert!(restricted
        .iter()
        .any(|c| c == factory_protocol::NO_INTENTS_CAPABILITY));
    assert!(normal.iter().all(|c| restricted.contains(c)));
    let mut legacy = restricted;
    legacy_registration_capabilities(&mut legacy);
    assert!(legacy
        .iter()
        .any(|c| c == factory_protocol::NO_INTENTS_CAPABILITY));
}
