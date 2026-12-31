#[test]
fn stateless_release_admission_distinguishes_sync_script_and_manifest() {
    let project = ProjectId::new();
    let checkout = Checkout {
        project,
        branch: "main".into(),
        path: PROJECT_CHECKOUT.into(),
    };
    let head = "b".repeat(40);
    let mut candidate = AvailableRunner {
        id: RunnerId::new(),
        name: "test".into(),
        agent_ready: false,
        checks: factory_protocol::project_checks::Observation {
            commit: head.clone(),
            validation: None,
        },
        checkout: checkout.clone(),
        configuration: Configuration::Ready(Definition {
            script: "a".repeat(40),
            manifest_blob: Some("c".repeat(40)),
            manifest: Manifest::default(),
        }),
    };
    let mut body = Start {
        request_id: RequestId::new(),
        script: "a".repeat(40),
        manifest_blob: Some("c".repeat(40)),
        runner: None,
        attributes: Values::new(),
    };
    assert_eq!(
        candidate_error(&candidate, &body, &checkout, Some(&head)),
        None
    );
    assert_eq!(
        candidate_error(&candidate, &body, &checkout, Some(&"d".repeat(40))),
        Some(WAIT_SYNC)
    );
    assert_eq!(
        candidate_error(&candidate, &body, &checkout, None),
        Some(WAIT_SYNC)
    );
    body.manifest_blob = None;
    let error = candidate_error(&candidate, &body, &checkout, Some(&head)).unwrap();
    assert!(error.contains("manifest changed"));
    assert!(!retry_admission(error));
    body.script = "e".repeat(40);
    assert!(candidate_error(&candidate, &body, &checkout, Some(&head))
        .unwrap()
        .contains("script changed"));
    candidate.configuration = Configuration::Invalid;
    assert!(candidate_error(&candidate, &body, &checkout, Some(&head))
        .unwrap()
        .contains("invalid"));
    for transient in [WAIT_RUNNER, WAIT_SYNC] {
        assert!(retry_admission(transient));
    }
}
