use super::*;

#[test]
fn opencode_read_failures_are_retried_without_restarting_the_runner() {
    let error = anyhow::Error::new(factory_opencode::ObservationReadFailed(
        "OpenCode read transport unavailable".into(),
    ))
    .context("Reading an existing session outside agent::step");
    assert!(retryable_opencode_read(&error));
    assert!(!retryable_opencode_read(&anyhow::anyhow!(
        "OpenCode write failed"
    )));
    assert!(!retryable_opencode_read(&anyhow::Error::new(
        ClientError::Transport("connection reset".into())
    )));
}

#[test]
fn managed_runner_registration_fits_server_limit_without_losing_git_recovery() {
    for managed in [false, true] {
        let mut capabilities = registration_capabilities(managed);
        assert!(capabilities.len() <= 32);
        assert!(capabilities
            .iter()
            .any(|cap| cap == factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY));
        assert!(capabilities
            .iter()
            .any(|cap| cap == INTENT_STATE_CAPABILITY));
        assert!(capabilities
            .iter()
            .any(|cap| cap == factory_protocol::project_sync::REPAIR_CAPABILITY));
        assert!(capabilities.iter().any(|cap| cap == TARGET_GIT_CAPABILITY));
        assert!(capabilities.iter().any(|cap| cap == MERGER_CAPABILITY));
        assert!(capabilities
            .iter()
            .any(|cap| cap == factory_protocol::settings_values::CAPABILITY));
        assert_eq!(
            capabilities
                .iter()
                .any(|cap| cap == factory_protocol::project_knowledge::CAPABILITY),
            managed
        );
        capabilities.push(AUTOMATIC_CHECKPOINT_CAPABILITY.into());
        legacy_registration_capabilities(&mut capabilities);
        assert!(capabilities.len() <= 16);
        assert!(capabilities.iter().any(|cap| cap == TARGET_GIT_CAPABILITY));
        assert!(capabilities.iter().any(|cap| cap == CHECKPOINT_CAPABILITY));
        assert!(!capabilities.iter().any(|cap| cap == MERGER_CAPABILITY));
        assert!(!capabilities
            .iter()
            .any(|cap| cap == factory_protocol::directs::CAPABILITY));
        assert!(!capabilities
            .iter()
            .any(|cap| cap == AUTOMATIC_CHECKPOINT_CAPABILITY));
        assert!(!capabilities
            .iter()
            .any(|cap| cap == factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY));
        assert!(!capabilities
            .iter()
            .any(|cap| cap == INTENT_STATE_CAPABILITY));
        for unsupported in [
            factory_protocol::settings_values::CAPABILITY,
            factory_protocol::project_knowledge::CAPABILITY,
            factory_protocol::runner_diagnostics::CAPABILITY,
        ] {
            assert!(!capabilities.iter().any(|cap| cap == unsupported));
        }
    }
}

#[test]
fn v018_registration_keeps_merger_and_checkpoint_handoff() {
    let mut capabilities = registration_capabilities(true);
    capabilities.push(AUTOMATIC_CHECKPOINT_CAPABILITY.into());
    assert!(fit_registration_to_v018(&mut capabilities));
    assert_eq!(capabilities.len(), 18);
    assert!(capabilities.iter().any(|c| c == MERGER_CAPABILITY));
    assert!(capabilities
        .iter()
        .any(|c| c == AUTOMATIC_CHECKPOINT_CAPABILITY));
    for unsupported in [
        factory_protocol::settings_values::CAPABILITY,
        factory_protocol::project_knowledge::CAPABILITY,
        factory_protocol::runner_diagnostics::CAPABILITY,
    ] {
        assert!(!capabilities.iter().any(|cap| cap == unsupported));
    }
    assert!(!fit_registration_to_v018(&mut capabilities));
}

#[test]
fn desktop_can_select_the_exact_startup_instance_without_changing_runner_identity() {
    let runner = RunnerId::new();
    let instance = InstanceId::new();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "Local",
        "--instance-id",
        &instance.to_string(),
    ])
    .unwrap();
    assert_eq!(args.id, runner);
    assert_eq!(args.instance_id, Some(instance));
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "Local",
    ])
    .unwrap();
    assert!(
        args.instance_id.is_none(),
        "Existing runner launch commands stay compatible"
    );
    assert!(
        !args.replace_managed_opencode,
        "normal recovery must preserve adopted sessions"
    );
}

#[test]
fn desktop_restart_can_replace_an_orphan_only_with_a_managed_runtime() {
    let runner = RunnerId::new().to_string();
    let args = [
        "factory-runner",
        "--id",
        &runner,
        "--name",
        "Local",
        "--replace-managed-opencode",
    ];
    assert!(Args::try_parse_from(args).is_err());
    let args = Args::try_parse_from(
        args.into_iter()
            .chain(["--managed-opencode", "/managed.json"]),
    )
    .unwrap();
    assert!(args.replace_managed_opencode);
}
