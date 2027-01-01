#[tokio::test]
async fn validation_admission_retries_the_same_allocation_and_stops_on_a_stale_lease() {
    use axum::{
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::post,
        Json, Router,
    };
    use std::sync::Mutex;

    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let job = wire::Job {
        id: RequestId::new(),
        project: ProjectId::new(),
        commit: "a".repeat(40),
        branch: "main".into(),
        lease_token: Some(RequestId::new()),
    };
    let captured = Arc::new(Mutex::new(Vec::new()));
    let received = captured.clone();
    let expected_registration = registration.to_string();
    let app = Router::new().route(
        &format!("/v1/runners/{runner}/validations/{}", job.id),
        post(
            move |headers: HeaderMap, Json(update): Json<wire::Update>| {
                let received = received.clone();
                let expected_registration = expected_registration.clone();
                async move {
                    assert_eq!(
                        headers.get(factory_protocol::RUNNER_HEADER).unwrap(),
                        expected_registration.as_str()
                    );
                    let mut received = received.lock().unwrap();
                    received.push(serde_json::to_value(update).unwrap());
                    match received.len() {
                        1 => StatusCode::SERVICE_UNAVAILABLE.into_response(),
                        2 => Json(true).into_response(),
                        _ => Json(false).into_response(),
                    }
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        &"t".repeat(32),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let admission = wire::Update {
        script_started: true,
        ..Default::default()
    };
    report(&client, runner, registration, &job, &admission)
        .await
        .unwrap();
    let stale = report(
        &client,
        runner,
        registration,
        &job,
        &wire::Update::default(),
    )
    .await
    .unwrap_err();
    assert!(stale.downcast_ref::<ValidationInterrupted>().is_some());
    let received = captured.lock().unwrap();
    assert_eq!(received.len(), 3);
    assert_eq!(received[0], received[1]);
    for update in received.iter() {
        assert_eq!(update["lease_token"], job.lease_token.unwrap().to_string());
    }
    assert_eq!(received[0]["script_started"], true);
    server.abort();
}
