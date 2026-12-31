fn release_delivery_fixture() -> (Listening, oneshot::Receiver<Job>, Job) {
    let project = ProjectId::new();
    let (sender, receiver) = oneshot::channel();
    let slot = Listening {
        registration: RegistrationId::new(),
        observations: vec![],
        observed_at: std::time::Instant::now(),
        sender: Some(sender),
        pending: None,
        dispatched: false,
    };
    let job = Job {
        run: Release {
            id: RequestId::new(),
            project,
            runner: RunnerId::new(),
            status: Status::Running,
            cancel_requested: false,
            started_unix_ms: 0,
            finished_unix_ms: None,
            script: "a".repeat(40),
            checkout_commit: Some("b".repeat(40)),
            checkout_dirty: None,
            tag: None,
            attributes: Values::new(),
        },
        checkout: Checkout {
            project,
            branch: "main".into(),
            path: PROJECT_CHECKOUT.into(),
        },
        definition: Definition {
            script: "a".repeat(40),
            manifest_blob: None,
            manifest: Manifest::default(),
        },
        script_inputs: Default::default(),
    };
    (slot, receiver, job)
}

#[test]
fn stateless_release_dispatch_bridges_closed_poll_until_execution_acknowledgement() {
    let (mut slot, receiver, job) = release_delivery_fixture();
    drop(receiver);
    let id = job.run.id;
    slot.dispatch(job);
    assert!(!slot.fresh(), "queued work must exclude another admission");
    assert!(
        slot.take_pending(RegistrationId::new()).is_none(),
        "a replacement registration cannot claim old work"
    );
    let registration = slot.registration;
    assert_eq!(slot.take_pending(registration).unwrap().run.id, id);
    assert_eq!(
        slot.take_pending(registration).unwrap().run.id,
        id,
        "A lost HTTP response must not consume the admitted job"
    );
    slot.acknowledge(RegistrationId::new(), id);
    slot.acknowledge(registration, RequestId::new());
    assert!(
        slot.pending.is_some(),
        "Only matching execution progress acknowledges delivery"
    );
    slot.acknowledge(registration, id);
    assert!(slot.take_pending(registration).is_none());
    assert!(
        !slot.fresh(),
        "delivery waits for a new observation before admitting more work"
    );
}

#[tokio::test]
async fn stateless_release_replays_admission_when_http_response_is_lost_after_dispatch() {
    let (mut slot, receiver, mut job) = release_delivery_fixture();
    job.script_inputs
        .insert("INPUT".into(), "pinned input".into());
    let expected = serde_json::to_value(&job).unwrap();
    let id = job.run.id;
    let registration = slot.registration;
    slot.dispatch(job);
    // The handler consumes the oneshot successfully, then its HTTP response
    // disappears before the Runner receives any queue event.
    let response = crate::runner_queue::stream(async move { Ok(receiver.await.unwrap()) });
    let _lost_body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .unwrap();
    assert!(slot.dispatched);
    assert!(!slot.fresh());
    assert_eq!(
        serde_json::to_value(slot.take_pending(registration).unwrap()).unwrap(),
        expected,
        "Retry must deliver the same pinned job and inputs, not create another release"
    );
    slot.acknowledge(registration, id);
    assert!(
        slot.take_pending(registration).is_none(),
        "Acknowledged execution must never be replayed"
    );
    assert!(!slot.fresh());
}

#[test]
fn stateless_release_delivery_retries_preserve_registration_and_original_deadline() {
    let (mut slot, _receiver, job) = release_delivery_fixture();
    let registration = slot.registration;
    let id = job.run.id;
    slot.dispatch(job);
    let admitted_at = slot.observed_at;
    assert!(slot.take_pending(RegistrationId::new()).is_none());
    assert!(slot.take_pending(registration).is_some());
    assert_eq!(
        slot.observed_at, admitted_at,
        "Retries must not extend admission"
    );
    slot.observed_at -= Duration::from_secs(31);
    assert!(
        slot.take_pending(registration).is_none(),
        "Never execute an expired admission"
    );
    slot.acknowledge(registration, id);
    assert!(slot.pending.is_none());
}

#[tokio::test]
async fn stateless_release_replay_preserves_the_requested_transport_and_pinned_payload() {
    for streaming in [false, true] {
        let (mut slot, receiver, mut job) = release_delivery_fixture();
        job.script_inputs
            .insert("INPUT".into(), "pinned input".into());
        let expected = serde_json::to_value(&job).unwrap();
        let id = job.run.id;
        let registration = slot.registration;
        slot.dispatch(job);
        // The first handler receives the job, but its response is lost.
        receiver.await.unwrap();
        let admitted_at = slot.observed_at;
        for _ in 0..2 {
            let response = release_response(slot.take_pending(registration), streaming);
            assert_eq!(response.status(), StatusCode::OK);
            let content_type = response.headers()[axum::http::header::CONTENT_TYPE]
                .to_str()
                .unwrap();
            assert_eq!(
                content_type,
                if streaming {
                    "text/event-stream"
                } else {
                    "application/json"
                }
            );
            let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
                .await
                .unwrap();
            let value: serde_json::Value = if streaming {
                let body = std::str::from_utf8(&body).unwrap();
                assert!(body.lines().any(|line| line == "event: queue"));
                let data = body
                    .lines()
                    .find_map(|line| line.strip_prefix("data: "))
                    .unwrap();
                serde_json::from_str(data).unwrap()
            } else {
                serde_json::from_slice(&body).unwrap()
            };
            assert_eq!(
                value, expected,
                "replay must preserve the admitted job and inputs"
            );
            assert_eq!(
                slot.observed_at, admitted_at,
                "transport retries cannot extend admission"
            );
        }
        slot.acknowledge(registration, id);
        assert!(slot.take_pending(registration).is_none());
    }
}
