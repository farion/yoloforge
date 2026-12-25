#[test]
fn stateless_release_dispatch_bridges_closed_poll_exactly_once() {
    let project = ProjectId::new();
    let (sender, receiver) = oneshot::channel();
    drop(receiver);
    let mut slot = Listening {
        registration: RegistrationId::new(), observations: vec![],
        observed_at: std::time::Instant::now(), sender: Some(sender),
        pending: None, dispatched: false,
    };
    let job = Job {
        run: Release { id: RequestId::new(), project, runner: RunnerId::new(),
            status: Status::Running, cancel_requested: false, started_unix_ms: 0, finished_unix_ms: None,
            script: "a".repeat(40), checkout_commit: Some("b".repeat(40)),
            checkout_dirty: None, tag: None, attributes: Values::new() },
        checkout: Checkout { project, branch: "main".into(), path: PROJECT_CHECKOUT.into() },
        definition: Definition { script: "a".repeat(40), manifest_blob: None, manifest: Manifest::default() },
        script_inputs: Default::default(),
    };
    let id = job.run.id;
    slot.dispatch(job);
    assert!(!slot.fresh(), "queued work must exclude another admission");
    assert!(slot.take_pending(RegistrationId::new()).is_none(), "a replacement registration cannot claim old work");
    let registration = slot.registration;
    assert_eq!(slot.take_pending(registration).unwrap().run.id, id);
    assert!(slot.take_pending(registration).is_none());
    assert!(!slot.fresh(), "delivery waits for a new observation before admitting more work");
    let (sender, mut receiver) = oneshot::channel();
    slot.sender = Some(sender);
    let job = Job {
        run: Release { id, project, runner: RunnerId::new(), status: Status::Running,
            cancel_requested: false, started_unix_ms: 0, finished_unix_ms: None, script: "a".repeat(40),
            checkout_commit: Some("b".repeat(40)), checkout_dirty: None, tag: None, attributes: Values::new() },
        checkout: Checkout { project, branch: "main".into(), path: PROJECT_CHECKOUT.into() },
        definition: Definition { script: "a".repeat(40), manifest_blob: None, manifest: Manifest::default() },
        script_inputs: Default::default(),
    };
    slot.dispatch(job);
    assert_eq!(receiver.try_recv().unwrap().run.id, id);
    assert!(slot.dispatched);
    assert!(!slot.fresh());
}
