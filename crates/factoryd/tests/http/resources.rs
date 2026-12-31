use super::*;

#[tokio::test]
pub(super) async fn runner_resource_telemetry_is_live_optional_and_registration_fenced() {
    let server = server().await;
    let client = factory_protocol::client::FactoryClient::new(&server.url, TOKEN).unwrap();
    let runner = runner();
    let registration = client.register(&runner).await.unwrap();
    assert_eq!(
        serde_json::to_value(&registration)
            .unwrap()
            .as_object()
            .unwrap()
            .len(),
        3
    );
    let usage = factory_core::resources::ResourceUsage {
        logical_cpus: Some(12),
        workspace_error: None,
        captured_unix_ms: 0,
        host_cpu_percent: Some(79.0),
        host_memory_used_bytes: 100,
        host_memory_total_bytes: 200,
        process_cpu_percent: Some(125.0),
        process_memory_bytes: 42,
        own_process_memory_bytes: Some(12),
    };
    let mut heartbeat = Heartbeat {
        issues: None,
        claude_catalog: None,
        claude_usage: None,
        resources: Some(usage),
        registration_id: registration.registration_id,
        opencode: runner.opencode.clone(),
    };
    client.heartbeat(runner.id, &heartbeat).await.unwrap();
    let read = || async {
        let value = client
            .management_request("GET", "/v1/desktop/presence", &serde_json::Value::Null)
            .await
            .unwrap();
        let presence: DesktopPresence = serde_json::from_value(value).unwrap();
        presence
            .runners
            .into_iter()
            .find(|r| r.id == runner.id)
            .unwrap()
            .resources
            .unwrap()
    };
    let first = read().await;
    assert_eq!(first.process_memory_bytes, 42);
    assert_eq!(first.own_process_memory_bytes, Some(12));
    assert_eq!(first.logical_cpus, Some(12));
    assert!(
        first.captured_unix_ms > 0,
        "Freshness uses the server clock"
    );
    heartbeat.resources.as_mut().unwrap().host_memory_used_bytes = 201;
    client.heartbeat(runner.id, &heartbeat).await.unwrap();
    assert_eq!(
        read().await.host_memory_used_bytes,
        100,
        "Invalid telemetry must not replace a valid sample"
    );
    heartbeat.resources = None;
    client.heartbeat(runner.id, &heartbeat).await.unwrap();
    assert_eq!(
        read().await.captured_unix_ms,
        first.captured_unix_ms,
        "Heartbeats without a sample must not refresh old telemetry"
    );
    heartbeat.registration_id = RegistrationId::new();
    assert!(client.heartbeat(runner.id, &heartbeat).await.is_err());
}

#[tokio::test]
pub(super) async fn releases_dispatch_only_to_registered_waiting_runner() {
    use factory_protocol::{client::FactoryClient, releases as rel};
    use serde_json::{json, Value};
    let dir = tempfile::tempdir().unwrap();
    let http = server().await;
    let client = FactoryClient::new(&http.url, TOKEN).unwrap();
    let mut runner = runner();
    runner.capabilities.push(rel::CAPABILITY.into());
    let registration = client.register(&runner).await.unwrap().registration_id;
    // Retained legacy checkout: new HTTP projects must be Factory-managed.
    let project = http.store.create_project(serde_json::from_value(json!({
        "request_id": RequestId::new(), "name": "Release fixture", "repository": dir.path().join("repo").to_str().unwrap(),
        "base_branch": "main"
    })).unwrap()).unwrap();
    let [checkout] = client
        .release_checkouts(runner.id, registration)
        .await
        .unwrap()
        .try_into()
        .unwrap();
    let script = "a".repeat(40);
    let path = format!("/v1/projects/{}/releases", project.id);
    let body = json!(rel::Start {
        request_id: RequestId::new(),
        script: script.clone(),
        manifest_blob: None,
        runner: None,
        attributes: rel::Values::new()
    });
    assert!(client
        .management_request("POST", &path, &body)
        .await
        .is_err());
    let observations = [rel::Observation {
        checks: Default::default(),
        checkout,
        configuration: rel::Configuration::Ready(rel::Definition {
            script,
            manifest_blob: None,
            manifest: rel::Manifest::default(),
        }),
    }];
    let listening = async {
        client
            .listen_for_release(runner.id, registration, &observations)
            .await
            .unwrap()
            .unwrap()
    };
    let dispatch = async {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let overview: rel::Overview = serde_json::from_value(
                    client
                        .management_request("GET", &path, &Value::Null)
                        .await
                        .unwrap(),
                )
                .unwrap();
                if !overview.runners.is_empty() {
                    break;
                }
                tokio::task::yield_now().await;
            }
            serde_json::from_value::<rel::Release>(
                client
                    .management_request("POST", &path, &body)
                    .await
                    .unwrap(),
            )
            .unwrap()
        })
        .await
        .unwrap()
    };
    let (job, release) = tokio::join!(listening, dispatch);
    assert_eq!(release.id, job.run.id);
    let detail = format!("{path}/{}", release.id);
    client
        .management_request("DELETE", &detail, &Value::Null)
        .await
        .unwrap();
    assert_eq!(
        client
            .update_release(runner.id, registration, release.id, &rel::Update::default())
            .await
            .unwrap(),
        rel::Directive::Cancel
    );
    client
        .update_release(
            runner.id,
            registration,
            release.id,
            &rel::Update {
                finish: Some(rel::Status::Cancelled),
                log: "Stopped\n".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let detail: rel::Detail = serde_json::from_value(
        client
            .management_request("GET", &detail, &Value::Null)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(detail.release.status, rel::Status::Cancelled);
    assert_eq!(detail.log, "Stopped\n");
}

#[tokio::test]
pub(super) async fn desktop_versions_and_server_features_are_reported_without_inventing_legacy_client_versions(
) {
    let server = server().await;
    let id = RequestId::new();
    let client =
        factory_protocol::client::FactoryClient::new_desktop(&server.url, TOKEN, id).unwrap();
    let snapshot = client
        .desktop_view(&desktop_reads::ViewQuery {
            view: "metadata".into(),
            ..Default::default()
        })
        .await
        .unwrap()
        .0
        .snapshot;
    assert!(snapshot
        .server_capabilities
        .iter()
        .any(|c| c == TARGET_GIT_CAPABILITY));
    let legacy = RequestId::new();
    let response = Client::new()
        .get(format!("{}/v1/desktop/view?view=metadata", server.url))
        .bearer_auth(TOKEN)
        .header(VERSION_HEADER, PROTOCOL_VERSION.to_string())
        .header("x-factory-client-id", legacy.to_string())
        .header("x-factory-client-kind", "desktop")
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    let peers: Vec<ClientPresence> = serde_json::from_value(
        client
            .management_request("GET", "/v1/desktop/clients", &serde_json::Value::Null)
            .await
            .unwrap(),
    )
    .unwrap();
    let current = peers
        .iter()
        .find(|p| p.id.ends_with(&id.to_string()))
        .unwrap();
    assert_eq!(current.version.as_deref(), Some(env!("CARGO_PKG_VERSION")));
    assert_eq!(current.protocol_version, Some(PROTOCOL_VERSION));
    let old = peers
        .iter()
        .find(|p| p.id.ends_with(&legacy.to_string()))
        .unwrap();
    assert!(old.version.is_none());
    assert_eq!(old.protocol_version, Some(PROTOCOL_VERSION));
    let mut value = serde_json::to_value(snapshot).unwrap();
    value.as_object_mut().unwrap().remove("server_capabilities");
    assert!(serde_json::from_value::<Snapshot>(value)
        .unwrap()
        .server_capabilities
        .is_empty());
}

#[tokio::test]
pub(super) async fn desktop_intent_archive_is_opt_in_authenticated_and_searchable_over_http() {
    use factory_protocol::client::FactoryClient;
    let server = server().await;
    let client = FactoryClient::new(&server.url, TOKEN).unwrap();
    let project: Project = serde_json::from_value(client.management_request("POST", "/v1/projects", &serde_json::json!({
        "request_id": RequestId::new(), "name": "Archive HTTP", "repository": "factory:managed", "base_branch": "main"
    })).await.unwrap()).unwrap();
    let ticket = client
        .create_ticket(&CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Archive & search?".into(),
            description: "Historical confirmation".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .await
        .unwrap();
    client
        .update_ticket(
            ticket.id,
            &UpdateTicket {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                title: None,
                description: None,
                acceptance_criteria: None,
                priority: None,
                status: Some(TicketState::Cancelled),
            },
        )
        .await
        .unwrap();

    assert!(client.desktop_snapshot().await.is_err());
    let (compact, _) = client
        .desktop_view(&desktop_reads::ViewQuery {
            view: "tasks".into(),
            project: Some(project.id),
            bucket: desktop_reads::Bucket::Archive,
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(compact.snapshot.tickets.is_empty());
    assert_eq!(compact.counts[0].archive, 1);
    assert_eq!(compact.rows[0].id, ticket.id);
    assert!(compact.snapshot.commands.is_empty());
    assert!(compact.snapshot.questions.is_empty());
    assert!(compact.snapshot.streams.is_empty());
    assert!(compact.snapshot.token_totals.by_execution.is_empty());
    assert!(compact
        .snapshot
        .server_capabilities
        .iter()
        .any(|c| c == desktop_reads::SCROLL_CAPABILITY));
    let query = IntentArchiveQuery {
        q: "& SEARCH?".into(),
        ..Default::default()
    };
    let page = client.intent_archive(project.id, &query).await.unwrap();
    assert_eq!(page.rows[0].id, ticket.id);
    assert!(page.next_before.is_none());
    assert_eq!(
        client.task_payload(ticket.id).await.unwrap().description,
        "Historical confirmation"
    );
    let unauthenticated = Client::new()
        .get(format!(
            "{}/v1/desktop/projects/{}/intent-archive",
            server.url, project.id
        ))
        .header(VERSION_HEADER, PROTOCOL_VERSION.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
pub(super) async fn task_edit_endpoint_reserves_full_payload_and_requires_owner_to_release() {
    use factory_protocol::client::FactoryClient;
    let server = server().await;
    let client = FactoryClient::new(&server.url, TOKEN).unwrap();
    let project:Project=serde_json::from_value(client.management_request("POST","/v1/projects",&serde_json::json!({"request_id":RequestId::new(),"name":"Bearbeiten","repository":"factory:managed","base_branch":"main"})).await.unwrap()).unwrap();
    let file = PromptFile::from_bytes("grüße.txt".into(), "Vollständige Daten".as_bytes()).unwrap();
    let mut submission = SubmitTask {
        runner_selection: None,
        include_project_knowledge: Some(false),
        grill_me: None,
        edit_token: None,
        task: SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            prompt: "Noch nicht verarbeitet".into(),
            images: vec![],
            requested_session: None,
        },
        draft: false,
        files: vec![file.clone()],
    };
    let ticket: Ticket = serde_json::from_value(
        client
            .management_request(
                "POST",
                "/v1/tasks/submit",
                &serde_json::to_value(&submission).unwrap(),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    let (view, _) = client
        .desktop_view(&desktop_reads::ViewQuery {
            view: "intent".into(),
            intent: Some(ticket.id),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(view.rows[0].revision, ticket.revision);
    assert_eq!(view.rows[0].attachment_count, 1);
    assert!(view.snapshot.tickets.is_empty());
    let body = BeginTaskEdit {
        keep_queued: false,
        request_id: RequestId::new(),
        expected_revision: ticket.revision,
        edit_token: None,
    };
    let edit: TaskEdit = serde_json::from_value(
        client
            .management_request(
                "POST",
                &format!("/v1/tasks/{}/edit", ticket.id),
                &serde_json::to_value(&body).unwrap(),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(edit.edit_token, body.request_id);
    assert_eq!(edit.ticket.files, vec![file]);
    assert!(edit.ticket.draft);
    submission.task.id = Some(ticket.id);
    submission.task.request_id = RequestId::new();
    submission.task.expected_revision = edit.ticket.revision;
    assert!(client
        .management_request(
            "POST",
            "/v1/tasks/submit",
            &serde_json::to_value(&submission).unwrap()
        )
        .await
        .is_err());
    submission.edit_token = Some(edit.edit_token);
    let saved: Ticket = serde_json::from_value(
        client
            .management_request(
                "POST",
                "/v1/tasks/submit",
                &serde_json::to_value(&submission).unwrap(),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(!saved.draft);
}
