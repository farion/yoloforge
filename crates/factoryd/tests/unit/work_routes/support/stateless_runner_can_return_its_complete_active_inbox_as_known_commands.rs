#[test]
fn stateless_runner_can_return_its_complete_active_inbox_as_known_commands() {
    for count in [0, 16, 17, 64, 256] {
        let ids = (0..count)
            .map(|_| CommandId::new().to_string())
            .collect::<Vec<_>>();
        assert_eq!(known_commands(&ids.join(",")).unwrap().len(), count);
    }
    let id = CommandId::new();
    assert_eq!(known_commands(&format!("{id},{id}")).unwrap().len(), 1);
    assert!(known_commands("invalid-command-id").is_none());
    let mut query = PollQuery {
        known: (0..256)
            .map(|_| CommandId::new().to_string())
            .collect::<Vec<_>>()
            .join(","),
        wait_seconds: 20,
        after_revision: None,
    };
    assert_eq!(validate_poll(&query).unwrap().len(), 256);
    query.wait_seconds = 21;
    assert_eq!(
        validate_poll(&query).unwrap_err().status(),
        StatusCode::BAD_REQUEST
    );
    query.wait_seconds = 0;
    query.known = "invalid".into();
    assert_eq!(
        validate_poll(&query).unwrap_err().status(),
        StatusCode::BAD_REQUEST
    );
}

#[test]
fn stateless_empty_inbox_wakes_for_changed_work_inputs_but_not_unrelated_events() {
    let known = std::collections::BTreeSet::new();
    assert!(!inbox_ready(&[], &known, 7, 7, false));
    assert!(
        inbox_ready(&[], &known, 8, 7, false),
        "Control/presence inputs can change without new commands"
    );
    let retained = std::collections::BTreeSet::from([CommandId::new()]);
    assert!(
        inbox_ready(&[], &retained, 7, 7, false),
        "Changed eligibility removes old inbox entries immediately"
    );
    assert!(
        inbox_ready(&[], &retained, 7, 7, true),
        "Legacy receivers still reconcile removals"
    );
}

#[test]
fn stateless_revision_is_captured_before_the_snapshot_not_after_it() {
    let wakes = crate::work_wakeup::Wakeups::default();
    let runner = RunnerId::new();
    let cached = crate::work_wakeup::RevisionRead::default();
    let (_, before) = command_snapshot(&cached, wakes.revision(runner), true, || {
        wakes.wake(runner);
        Ok(vec![])
    })
    .unwrap();
    assert_eq!(before, 0);
    assert!(matches!(
        command_snapshot(&cached, before, false, || panic!("revoked")),
        Err(StoreError::NotFound)
    ));
    let (_, after) =
        command_snapshot(&cached, wakes.revision(runner), true, || Ok(vec![])).unwrap();
    assert_eq!(after, 1);
    assert!(inbox_ready(&[], &Default::default(), after, before, false));
}

#[test]
fn stateless_inbox_capabilities_are_independent_and_factory_owned_reviews_stay_excluded() {
    let (mut registry, input, _) = crate::runner_registry_tests::fixture();
    let entry = registry.entries.get_mut(&input.id).unwrap();
    let mut command = agent_command();
    command.agent_spec = None;
    for (kind, required) in [
        (CommandKind::Checkpoint, CHECKPOINT_CAPABILITY),
        (CommandKind::TargetGit, TARGET_GIT_CAPABILITY),
    ] {
        command.kind = kind;
        entry.input.capabilities = vec![REVIEW_CAPABILITY.to_owned()];
        let before = CommandSupport::from(&*entry);
        entry.input.capabilities.push(required.to_owned());
        assert!(!before.accepts(&command));
        assert!(CommandSupport::from(&*entry).accepts(&command));
    }
    for kind in [CommandKind::ReviewCheckpoint, CommandKind::IntegrateReview] {
        command.kind = kind;
        assert!(!CommandSupport::from(&*entry).accepts(&command));
    }
}

#[test]
fn stateless_merger_delivery_requires_both_merger_and_reviewed_source_support() {
    let (mut registry, input, _) = crate::runner_registry_tests::fixture();
    let entry = registry.entries.get_mut(&input.id).unwrap();
    let mut command = agent_command();
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("first\nsecond\n{REVIEWED_MERGER_POLICY}");
    for (caps, allowed) in [
        (vec![], false),
        (vec![MERGER_CAPABILITY], false),
        (vec![REVIEWED_MERGER_CAPABILITY], false),
        (vec![MERGER_CAPABILITY, REVIEWED_MERGER_CAPABILITY], true),
    ] {
        entry.input.capabilities = caps.into_iter().map(str::to_owned).collect();
        assert_eq!(CommandSupport::from(&*entry).accepts(&command), allowed);
    }
}
