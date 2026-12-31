#[test]
fn stateless_integrator_cleanup_clears_projection_without_changing_intent_logs() {
    use factory_protocol::project_checks::{Handoff, HandoffReason, Run};
    let project = ProjectId::new();
    let run = Run {
        id: RequestId::new(),
        integration: 7,
        project,
        commit: "a".repeat(40),
        state: "passed".into(),
        runner: None,
        started_ms: 10,
        queued_ms: None,
        finished_ms: Some(20),
        exit_code: Some(0),
        log: "retained Intent log".into(),
        engineer: None,
        next_action: String::new(),
    };
    let progress = wire::MergerIntegrationProgress {
        integration: 7,
        status: wire::IntegrationStatus::Integrated,
        commit: None,
        validation_state: None,
        branch: None,
        target_confirmed: true,
        working: false,
        blocker: None,
        delivery_reason: None,
    };
    let task = wire::MergerTask {
        integration: 7,
        source: "personal/runner".into(),
        title: None,
        intent_key: None,
        source_name: None,
        commands: vec![],
        progress: progress.clone(),
    };
    let mut view = wire::MergerView {
        tasks: vec![task],
        validations: vec![run.clone()],
        handoffs: vec![Handoff {
            sequence: 1,
            at_ms: 20,
            reason: HandoffReason::ValidationRetry,
            release: None,
            integration: Some(7),
        }],
        integration_progress: Some(progress),
        ..Default::default()
    };
    trim_timeline(&mut view, 20, 7);
    assert!(view.tasks.is_empty() && view.validations.is_empty() && view.handoffs.is_empty());
    assert!(view.integration_progress.is_none());
    assert_eq!(run.log, "retained Intent log");
    for state in ["queued", "running", "passed"] {
        view.validations.push(Run {
            state: state.into(),
            finished_ms: Some(21),
            ..run.clone()
        });
    }
    trim_timeline(&mut view, 20, 7);
    assert_eq!(view.validations.len(), 3);
    trim_timeline(&mut view, 30, 7);
    assert_eq!(
        view.validations
            .iter()
            .map(|r| r.state.as_str())
            .collect::<Vec<_>>(),
        ["queued", "running"]
    );
}
