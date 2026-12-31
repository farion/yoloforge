#[test]
fn stateless_release_picker_uses_only_online_presence() {
    let project = ProjectId::new();
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let mut registry = Registry::default();
    registry.entries.insert(
        runner,
        Entry {
            presence: Default::default(),
            input: RegisterRunner {
                id: runner,
                instance_id: InstanceId::new(),
                name: "Online".into(),
                location: RunnerLocation::Local,
                version: "test".into(),
                opencode: OpenCodeStatus::NotConfigured,
                capabilities: vec![],
            },
            registration,
            seen: Instant::now(),
            departed: false,
            unix_ms: 0,
            registered_unix_ms: 0,
            issues: vec![],
            resources: None,
            claude_usage: None,
            ip: None,
            ping_ms: None,
            sync_activity: Default::default(),
            checkout_verification: Default::default(),
            sync_storage: Default::default(),
        },
    );
    let mut listeners = Runners::new();
    // No listener, capabilities, OpenCode or project observation is required.
    let choices = online_runners(&registry, &listeners, project);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].id, runner);
    registry
        .entries
        .get_mut(&runner)
        .unwrap()
        .input
        .capabilities
        .push(NO_INTENTS_CAPABILITY.into());
    assert!(online_runners(&registry, &listeners, project).is_empty());
    registry
        .entries
        .get_mut(&runner)
        .unwrap()
        .input
        .capabilities
        .clear();
    listeners.insert(
        runner,
        Listening {
            registration: RegistrationId::new(),
            observed_at: Instant::now() - Duration::from_secs(31),
            observations: vec![Observation {
                checkout: Checkout {
                    project,
                    branch: "old".into(),
                    path: "other".into(),
                },
                configuration: Configuration::Invalid,
                checks: Default::default(),
            }],
            sender: None,
            pending: None,
            dispatched: true,
        },
    );
    // Stale observations, replaced listener registrations, execution and
    // invalid/unsynchronized project metadata cannot hide an online Runner.
    let choices = online_runners(&registry, &listeners, project);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].id, runner);
    registry.entries.get_mut(&runner).unwrap().departed = true;
    assert!(online_runners(&registry, &listeners, project).is_empty());
    let entry = registry.entries.get_mut(&runner).unwrap();
    entry.departed = false;
    entry.seen = Instant::now() - UNREACHABLE_AFTER;
    assert!(online_runners(&registry, &listeners, project).is_empty());
}
