#[test]
fn stateless_engineer_cleanup_trims_only_old_factory_timeline_rows() {
    use factory_protocol::project_checks::{Handoff, HandoffReason, Run};

    let project = ProjectId::new();
    let runner = RunnerId::new();
    let run = |integration, state: &str, finished_ms| Run {
        id: RequestId::new(),
        integration,
        project,
        commit: String::new(),
        state: state.into(),
        runner: Some(runner),
        started_ms: 10,
        queued_ms: Some(5),
        finished_ms,
        exit_code: None,
        log: "validation log".into(),
        engineer: None,
        next_action: String::new(),
    };
    let release = |status| Release {
        id: RequestId::new(),
        project,
        runner,
        status,
        cancel_requested: false,
        started_unix_ms: 10,
        finished_unix_ms: None,
        script: String::new(),
        checkout_commit: None,
        checkout_dirty: None,
        tag: None,
        attributes: Default::default(),
    };
    let history = vec![release(Status::Succeeded), release(Status::Running)];
    let handoff = |sequence, at_ms, reason, release| Handoff {
        sequence,
        at_ms,
        reason,
        release,
        integration: None,
    };
    let mut overview = Overview {
        next_before: None,
        validations: vec![
            run(1, "succeeded", Some(80)),
            run(2, "failed", Some(100)),
            run(3, "running", None),
            run(4, "queued", None),
            run(5, "succeeded", Some(101)),
        ],
        handoffs: vec![
            handoff(1, 80, HandoffReason::ProductRepair, None),
            handoff(2, 90, HandoffReason::EngineerRelease, Some(history[0].id)),
            handoff(3, 90, HandoffReason::EngineerRelease, Some(history[1].id)),
            handoff(4, 101, HandoffReason::ValidationRetry, None),
        ],
        history,
        runners: vec![],
        busy: true,
    };

    trim_engineer_timeline(&mut overview, 100);

    assert_eq!(
        overview
            .validations
            .iter()
            .map(|r| r.integration)
            .collect::<Vec<_>>(),
        [3, 4, 5]
    );
    assert_eq!(
        overview
            .handoffs
            .iter()
            .map(|h| h.sequence)
            .collect::<Vec<_>>(),
        [3, 4]
    );
    assert_eq!(overview.history.len(), 2);
    assert!(overview.busy);
}
