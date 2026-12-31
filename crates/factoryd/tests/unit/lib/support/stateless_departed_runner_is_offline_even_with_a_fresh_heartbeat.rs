#[test]
fn stateless_departed_runner_is_offline_even_with_a_fresh_heartbeat() {
    for age in [
        std::time::Duration::ZERO,
        HEARTBEAT_INTERVAL,
        UNREACHABLE_AFTER,
    ] {
        assert_eq!(runner_connection(true, age), ConnectionState::Unreachable);
        assert_eq!(
            runner_connection(false, age),
            ConnectionState::from_age(age)
        );
    }
}
