#[cfg(test)]
#[test]
fn enrolled_desktop_can_supply_a_project_checkpoint_over_https() {
    let runner = RunnerId::new();
    let principal = Principal {
        role: DeviceRole::Runner,
        runner_id: Some(runner),
        device_id: None,
    };
    let remote = Some("192.0.2.10".parse().unwrap());
    assert!(local_project_source(
        &principal,
        runner,
        RunnerLocation::Local,
        true,
        remote
    ));
    assert!(!local_project_source(
        &principal,
        RunnerId::new(),
        RunnerLocation::Local,
        true,
        remote
    ));
    assert!(!local_project_source(
        &principal,
        runner,
        RunnerLocation::Server,
        true,
        remote
    ));
    assert!(!local_project_source(
        &principal,
        runner,
        RunnerLocation::Local,
        false,
        remote
    ));
}
