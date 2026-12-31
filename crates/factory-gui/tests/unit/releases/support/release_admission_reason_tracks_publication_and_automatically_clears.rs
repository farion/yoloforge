#[test]
fn release_admission_reason_tracks_publication_and_automatically_clears() {
    let mut overview = Overview {
        next_before: None,
        runners: vec![],
        history: vec![],
        busy: false,
        validations: vec![],
        handoffs: vec![],
    };
    assert_eq!(busy_reason(&overview), None);
    overview.busy = true;
    assert_eq!(
        busy_reason(&overview),
        Some(crate::tr!(
            "Das Projekt ist pausiert. Projekt fortsetzen, um ein Release zu starten."
        ))
    );
    overview.history.push(Release {
        id: RequestId::new(),
        project: ProjectId::new(),
        runner: RunnerId::new(),
        status: Status::Running,
        cancel_requested: false,
        started_unix_ms: 0,
        finished_unix_ms: None,
        script: String::new(),
        checkout_commit: Some("a".repeat(40)),
        checkout_dirty: None,
        tag: None,
        attributes: Values::new(),
    });
    assert_eq!(busy_reason(&overview), Some(crate::tr!("Ein anderer Release reserviert Tags und Veröffentlichung. Nach seinem Abschluss wird der Release-Start automatisch freigegeben.")));
    overview.history[0].status = Status::Succeeded;
    overview.busy = false;
    assert_eq!(busy_reason(&overview), None);
}
