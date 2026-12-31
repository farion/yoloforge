use super::*;

#[tokio::test]
pub(super) async fn rejects_missing_auth_wrong_protocol_and_invalid_payload_without_leaking_body() {
    let server = server().await;
    let client = Client::new();
    assert_eq!(
        client
            .get(format!("{}/v1/snapshot", server.url))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let mismatch = client
        .get(format!("{}/v1/snapshot", server.url))
        .bearer_auth(TOKEN)
        .header(VERSION_HEADER, "99")
        .send()
        .await
        .unwrap();
    assert_eq!(mismatch.status(), StatusCode::UPGRADE_REQUIRED);
    assert_eq!(
        mismatch.json::<ApiError>().await.unwrap().code,
        ErrorCode::ProtocolMismatch
    );
    let bad = request(
        &client,
        &server,
        reqwest::Method::POST,
        "/v1/runners/register",
    )
    .json(&serde_json::json!({"secret":"DO_NOT_ECHO"}))
    .send()
    .await
    .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    assert!(!bad.text().await.unwrap().contains("DO_NOT_ECHO"));
}

#[tokio::test]
pub(super) async fn simultaneous_instances_cannot_steal_a_live_runner_and_stale_heartbeats_fail() {
    let server = server().await;
    let client = Client::new();
    let first = runner();
    let mut other = first.clone();
    other.instance_id = InstanceId::new();
    let a = request(
        &client,
        &server,
        reqwest::Method::POST,
        "/v1/runners/register",
    )
    .json(&first)
    .send();
    let b = request(
        &client,
        &server,
        reqwest::Method::POST,
        "/v1/runners/register",
    )
    .json(&other)
    .send();
    let (a, b) = tokio::join!(a, b);
    let a = a.unwrap();
    let b = b.unwrap();
    let (winner, response) = if a.status() == StatusCode::OK {
        assert_eq!(b.status(), StatusCode::CONFLICT);
        (&first, a)
    } else {
        assert_eq!(a.status(), StatusCode::CONFLICT);
        (&other, b)
    };
    let registration = response.json::<Registration>().await.unwrap();
    let retry = request(
        &client,
        &server,
        reqwest::Method::POST,
        "/v1/runners/register",
    )
    .json(winner)
    .send()
    .await
    .unwrap()
    .json::<Registration>()
    .await
    .unwrap();
    assert_eq!(registration.registration_id, retry.registration_id);
    let path = format!("/v1/runners/{}/heartbeat", first.id);
    let stale = request(&client, &server, reqwest::Method::POST, &path)
        .json(&Heartbeat {
            issues: None,
            claude_catalog: None,
            claude_usage: None,
            resources: None,
            registration_id: RegistrationId::new(),
            opencode: OpenCodeStatus::Unavailable,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    assert_eq!(
        stale.json::<ApiError>().await.unwrap().code,
        ErrorCode::RegistrationExpired
    );
    let ok = request(&client, &server, reqwest::Method::POST, &path)
        .json(&Heartbeat {
            issues: None,
            claude_catalog: None,
            claude_usage: None,
            resources: None,
            registration_id: registration.registration_id,
            opencode: OpenCodeStatus::Ready {
                version: "2.0.27".into(),
            },
        })
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let snapshot = request(
        &client,
        &server,
        reqwest::Method::GET,
        "/v1/desktop/presence",
    )
    .send()
    .await
    .unwrap()
    .json::<DesktopPresence>()
    .await
    .unwrap();
    assert_eq!(snapshot.runners.len(), 1);
    assert_eq!(snapshot.runners[0].connection, ConnectionState::Online);
    assert_eq!(
        snapshot.runners[0].opencode,
        OpenCodeStatus::Ready {
            version: "2.0.27".into()
        }
    );
}

#[tokio::test]
pub(super) async fn only_the_departing_instance_frees_its_runner_for_a_replacement() {
    let server = server().await;
    let client = Client::new();
    let first = runner();
    let mut replacement = first.clone();
    replacement.instance_id = InstanceId::new();
    let register = |body: &RegisterRunner| {
        request(
            &client,
            &server,
            reqwest::Method::POST,
            "/v1/runners/register",
        )
        .json(body)
        .send()
    };
    let registration = register(&first)
        .await
        .unwrap()
        .json::<Registration>()
        .await
        .unwrap();
    assert_eq!(
        register(&replacement).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    let depart = |registration: RegistrationId| {
        let path = format!("/v1/runners/{}/registrations/{registration}", first.id);
        request(&client, &server, reqwest::Method::DELETE, &path).send()
    };
    assert_eq!(
        depart(RegistrationId::new()).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        register(&replacement).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        depart(registration.registration_id).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        register(&replacement).await.unwrap().status(),
        StatusCode::OK
    );
    let stale = request(
        &client,
        &server,
        reqwest::Method::POST,
        &format!("/v1/runners/{}/heartbeat", first.id),
    )
    .json(&Heartbeat {
        claude_catalog: None,
        claude_usage: None,
        resources: None,
        registration_id: registration.registration_id,
        opencode: OpenCodeStatus::Unavailable,
        issues: None,
    })
    .send()
    .await
    .unwrap();
    assert_eq!(
        stale.json::<ApiError>().await.unwrap().code,
        ErrorCode::RegistrationExpired
    );
}
