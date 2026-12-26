use super::*;

#[tokio::test]
pub(super) async fn project_deletion_management_client_is_confirmed_and_replayed() {
    let server = server().await;
    let client = factory_protocol::client::FactoryClient::new(&server.url, TOKEN).unwrap();
    let p: Project = serde_json::from_value(
        client
            .management_request(
                "POST",
                "/v1/projects",
                &serde_json::to_value(CreateProject {
                    logo: None,
                    runner_mapping: None,
                    key: None,
                    request_id: RequestId::new(),
                    name: "Löschen bestätigen".into(),
                    repository: "factory:managed".into(),
                    base_branch: "main".into(),
                })
                .unwrap(),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    let path = format!("/v1/projects/{}", p.id);
    let wrong = serde_json::to_value(DeleteProject {
        request_id: RequestId::new(),
        expected_revision: p.revision,
        confirm_name: "nicht bestätigt".into(),
    })
    .unwrap();
    assert!(client
        .management_request("DELETE", &path, &wrong)
        .await
        .is_err());
    let body = serde_json::to_value(DeleteProject {
        request_id: RequestId::new(),
        expected_revision: p.revision,
        confirm_name: p.name.clone(),
    })
    .unwrap();
    let receipt = client
        .management_request("DELETE", &path, &body)
        .await
        .unwrap();
    assert_eq!(receipt["deleted"], true);
    assert_eq!(
        client
            .management_request("DELETE", &path, &body)
            .await
            .unwrap(),
        receipt
    );
    assert!(client.list_projects(None).await.unwrap().entries.is_empty());
}

#[tokio::test]
pub(super) async fn command_poll_requires_current_runner_registration() {
    let server = server().await;
    let client = Client::new();
    let input = runner();
    let registration = request(
        &client,
        &server,
        reqwest::Method::POST,
        "/v1/runners/register",
    )
    .json(&input)
    .send()
    .await
    .unwrap()
    .json::<Registration>()
    .await
    .unwrap();
    let path = format!("/v1/runners/{}/commands", input.id);
    assert_eq!(
        request(&client, &server, reqwest::Method::GET, &path)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(&client, &server, reqwest::Method::GET, &path)
            .header(RUNNER_HEADER, RegistrationId::new().to_string())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    let response = request(&client, &server, reqwest::Method::GET, &path)
        .header(RUNNER_HEADER, registration.registration_id.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response
        .json::<Vec<RunnerCommand>>()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
pub(super) async fn container_reports_require_the_registered_freezer_capability() {
    let server = server().await;
    let client = Client::new();
    for capable in [false, true] {
        let mut input = runner();
        input.id = RunnerId::new();
        if capable {
            input.capabilities.push(CONTAINER_FREEZE_CAPABILITY.into());
        }
        let registration = request(
            &client,
            &server,
            reqwest::Method::POST,
            "/v1/runners/register",
        )
        .json(&input)
        .send()
        .await
        .unwrap()
        .json::<Registration>()
        .await
        .unwrap();
        let path = format!(
            "/v1/runners/{}/commands/{}/control",
            input.id,
            CommandId::new()
        );
        let response = request(&client, &server, reqwest::Method::POST, &path)
            .header(RUNNER_HEADER, registration.registration_id.to_string())
            .json(&ReportControl {
                native_session_present: None,
                proof: Some(ContainmentProof {
                    container_id: "a".repeat(64),
                    started_at: "2026-11-21T10:00:00Z".into(),
                    frozen: true,
                    observed_unix_ms: 1,
                }),
                control_request: RequestId::new(),
                ownership_epoch: 1,
                state: PauseState::Frozen,
                summary: "Frozen".into(),
            })
            .send()
            .await
            .unwrap();
        // Capability rejection precedes lookup; a capable runner reaches the missing command.
        assert_eq!(
            response.status(),
            if capable {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::CONFLICT
            }
        );
    }
}

#[tokio::test]
pub(super) async fn project_ticket_routes_expose_revision_conflicts_and_durable_event_cursor() {
    let server = server().await;
    let client = Client::new();
    let project = request(&client, &server, reqwest::Method::POST, "/v1/projects")
        .json(&CreateProject {
            logo: None,
            runner_mapping: None,
            key: None,
            request_id: RequestId::new(),
            name: "api-test".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .send()
        .await
        .unwrap()
        .json::<Project>()
        .await
        .unwrap();
    let ticket = request(&client, &server, reqwest::Method::POST, "/v1/tickets")
        .json(&CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "work".into(),
            description: "".into(),
            acceptance_criteria: "".into(),
            priority: 1,
        })
        .send()
        .await
        .unwrap()
        .json::<Ticket>()
        .await
        .unwrap();
    let path = format!("/v1/tickets/{}", ticket.id);
    let update = serde_json::json!({"request_id": RequestId::new(), "expected_revision": 1, "title":"Ready for work"});
    let response = request(&client, &server, reqwest::Method::PATCH, &path)
        .json(&update)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let stale_id = RequestId::new();
    let response = request(&client, &server, reqwest::Method::PATCH, &path)
        .json(&serde_json::json!({"request_id": stale_id, "expected_revision": 1, "title":"Stale edit"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    let error = response.json::<ApiError>().await.unwrap();
    assert_eq!(error.code, ErrorCode::RevisionConflict);
    assert_eq!(error.current_revision, Some(Revision(2)));
    assert_eq!(error.request_id, stale_id);
    let view = request(&client, &server, reqwest::Method::GET, "/v1/desktop/view?view=tasks")
        .send()
        .await
        .unwrap()
        .json::<desktop_reads::ViewResponse>()
        .await
        .unwrap();
    assert_eq!(view.snapshot.event_cursor, 3);
    assert_eq!(view.rows[0].status, TicketState::Backlog);
    let page = request(
        &client,
        &server,
        reqwest::Method::GET,
        "/v1/events?after=2&limit=1",
    )
    .send()
    .await
    .unwrap()
    .json::<EventPage>()
    .await
    .unwrap();
    assert_eq!(page.next_cursor, 3);
    assert_eq!(page.events[0].kind, "ticket.updated");
}
