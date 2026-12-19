use factory_core::*;
use factory_protocol::*;
use reqwest::{Client, StatusCode};

const TOKEN: &str = "test-only-credential-0123456789abcdef";

#[tokio::test]
async fn runner_resource_telemetry_is_live_optional_and_registration_fenced() {
    let server = server().await;
    let client = factory_protocol::client::FactoryClient::new(&server.url, TOKEN).unwrap();
    let runner = runner();
    let registration = client.register(&runner).await.unwrap();
    assert!(registration.resource_telemetry);
    let usage = factory_core::resources::ResourceUsage {
        logical_cpus: Some(12),
        workspace_error: None,
        captured_unix_ms: 0, host_cpu_percent: Some(79.0),
        host_memory_used_bytes: 100, host_memory_total_bytes: 200,
        process_cpu_percent: Some(125.0), process_memory_bytes: 42,
        own_process_memory_bytes: Some(12),
    };
    let mut heartbeat = Heartbeat {
        issues: None,
        claude_catalog: None,
        claude_usage: None,
        resources: Some(usage), registration_id: registration.registration_id,
        opencode: runner.opencode.clone(),
    };
    client.heartbeat(runner.id, &heartbeat).await.unwrap();
    let read = || async {
        let value = client.management_request("GET", "/v1/desktop/presence", &serde_json::Value::Null).await.unwrap();
        let presence: DesktopPresence = serde_json::from_value(value).unwrap();
        presence.runners.into_iter().find(|r| r.id == runner.id).unwrap().resources.unwrap()
    };
    let first = read().await;
    assert_eq!(first.process_memory_bytes, 42);
    assert_eq!(first.own_process_memory_bytes, Some(12));
    assert_eq!(first.logical_cpus, Some(12));
    assert!(first.captured_unix_ms > 0, "Freshness uses the server clock");
    heartbeat.resources.as_mut().unwrap().host_memory_used_bytes = 201;
    client.heartbeat(runner.id, &heartbeat).await.unwrap();
    assert_eq!(read().await.host_memory_used_bytes, 100, "Invalid telemetry must not replace a valid sample");
    heartbeat.resources = None;
    client.heartbeat(runner.id, &heartbeat).await.unwrap();
    assert_eq!(read().await.captured_unix_ms, first.captured_unix_ms, "Legacy keepalives must not refresh old samples");
    heartbeat.registration_id = RegistrationId::new();
    assert!(client.heartbeat(runner.id, &heartbeat).await.is_err());
}

#[tokio::test]
async fn releases_dispatch_only_to_registered_waiting_runner() {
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
        "base_branch": "main", "runner_mapping": ProjectRunnerMapping::Runner(runner.id)
    })).unwrap()).unwrap();
    let [checkout] = client.release_checkouts(runner.id, registration).await.unwrap().try_into().unwrap();
    let script = "a".repeat(40);
    let path = format!("/v1/projects/{}/releases", project.id);
    let body = json!(rel::Start { request_id: RequestId::new(), script: script.clone(),
        manifest_blob: None, runner: None, attributes: rel::Values::new() });
    assert!(client.management_request("POST", &path, &body).await.is_err());
    let observations = [rel::Observation { checks:Default::default(),checkout, configuration: rel::Configuration::Ready(rel::Definition {
        script, manifest_blob: None, manifest: rel::Manifest::default(),
    }) }];
    let listening = async { client.listen_for_release(runner.id, registration, &observations).await.unwrap().unwrap() };
    let dispatch = async {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let overview: rel::Overview = serde_json::from_value(client.management_request("GET", &path, &Value::Null).await.unwrap()).unwrap();
                if !overview.runners.is_empty() { break; }
                tokio::task::yield_now().await;
            }
            serde_json::from_value::<rel::Release>(client.management_request("POST", &path, &body).await.unwrap()).unwrap()
        }).await.unwrap()
    };
    let (job, release) = tokio::join!(listening, dispatch);
    assert_eq!(release.id, job.run.id);
    let detail = format!("{path}/{}", release.id);
    client.management_request("DELETE", &detail, &Value::Null).await.unwrap();
    assert_eq!(client.update_release(runner.id, registration, release.id, &rel::Update::default()).await.unwrap(), rel::Directive::Cancel);
    client.update_release(runner.id, registration, release.id, &rel::Update {
        finish: Some(rel::Status::Cancelled), log: "Stopped\n".into(), ..Default::default()
    }).await.unwrap();
    let detail: rel::Detail = serde_json::from_value(client.management_request("GET", &detail, &Value::Null).await.unwrap()).unwrap();
    assert_eq!(detail.release.status, rel::Status::Cancelled);
    assert_eq!(detail.log, "Stopped\n");
}

#[tokio::test]
async fn desktop_versions_and_server_features_are_reported_without_inventing_legacy_client_versions() {
    let server = server().await;
    let id = RequestId::new();
    let client = factory_protocol::client::FactoryClient::new_desktop(&server.url, TOKEN, id).unwrap();
    let snapshot = client.desktop_view(&desktop_reads::ViewQuery {view:"metadata".into(),..Default::default()}).await.unwrap().0.snapshot;
    assert!(snapshot.server_capabilities.iter().any(|c| c == TARGET_GIT_CAPABILITY));
    assert!(snapshot.server_capabilities.iter().any(|c| c == RUNNER_RESTART_CAPABILITY));
    let legacy = RequestId::new();
    let response = Client::new().get(format!("{}/v1/desktop/view?view=metadata",server.url))
        .bearer_auth(TOKEN).header(VERSION_HEADER,"1")
        .header("x-factory-client-id",legacy.to_string()).header("x-factory-client-kind","desktop")
        .send().await.unwrap();
    assert!(response.status().is_success());
    let peers: Vec<ClientPresence> = serde_json::from_value(client.management_request(
        "GET","/v1/desktop/clients",&serde_json::Value::Null).await.unwrap()).unwrap();
    let current = peers.iter().find(|p| p.id.ends_with(&id.to_string())).unwrap();
    assert_eq!(current.version.as_deref(),Some(env!("CARGO_PKG_VERSION")));
    assert_eq!(current.protocol_version,Some(PROTOCOL_VERSION));
    let old = peers.iter().find(|p| p.id.ends_with(&legacy.to_string())).unwrap();
    assert!(old.version.is_none());
    assert_eq!(old.protocol_version,Some(PROTOCOL_VERSION));
    let mut value = serde_json::to_value(snapshot).unwrap();
    value.as_object_mut().unwrap().remove("server_capabilities");
    assert!(serde_json::from_value::<Snapshot>(value).unwrap().server_capabilities.is_empty());
}

#[tokio::test]
async fn desktop_intent_archive_is_opt_in_authenticated_and_searchable_over_http() {
    use factory_protocol::client::FactoryClient;
    let server = server().await;
    let client = FactoryClient::new(&server.url, TOKEN).unwrap();
    let project: Project = serde_json::from_value(client.management_request("POST", "/v1/projects", &serde_json::json!({
        "request_id": RequestId::new(), "name": "Archive HTTP", "repository": "factory:managed", "base_branch": "main"
    })).await.unwrap()).unwrap();
    let ticket = client.create_ticket(&CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Archive & search?".into(),
        description: "Historical confirmation".into(), acceptance_criteria: String::new(), priority: 1,
    }).await.unwrap();
    client.update_ticket(ticket.id, &UpdateTicket {
        request_id: RequestId::new(), expected_revision: ticket.revision,
        title: None, description: None, acceptance_criteria: None, priority: None, status: Some(TicketState::Cancelled),
    }).await.unwrap();

    assert!(client.desktop_snapshot().await.is_err());
    let (compact, _) = client.desktop_view(&desktop_reads::ViewQuery {
        view:"tasks".into(),project:Some(project.id),bucket:desktop_reads::Bucket::Archive,
        ..Default::default()
    }).await.unwrap();
    assert!(compact.snapshot.tickets.is_empty());
    assert_eq!(compact.counts[0].archive, 1);
    assert_eq!(compact.rows[0].id,ticket.id);
    assert!(compact.snapshot.commands.is_empty());
    assert!(compact.snapshot.questions.is_empty());
    assert!(compact.snapshot.streams.is_empty());
    assert!(compact.snapshot.token_totals.by_execution.is_empty());
    assert!(compact.snapshot.server_capabilities.iter().any(|c|c==desktop_reads::SCROLL_CAPABILITY));
    let query = IntentArchiveQuery { q: "& SEARCH?".into(), ..Default::default() };
    let page = client.intent_archive(project.id, &query).await.unwrap();
    assert_eq!(page.rows[0].id, ticket.id);
    assert!(page.next_before.is_none());
    assert_eq!(client.task_payload(ticket.id).await.unwrap().description, "Historical confirmation");
    let unauthenticated = Client::new().get(format!("{}/v1/desktop/projects/{}/intent-archive", server.url, project.id))
        .header(VERSION_HEADER, "1").send().await.unwrap();
    assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn task_edit_endpoint_reserves_full_payload_and_requires_owner_to_release() {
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
    let (view,_) = client.desktop_view(&desktop_reads::ViewQuery {
        view:"intent".into(),intent:Some(ticket.id),..Default::default()
    }).await.unwrap();
    assert_eq!(view.rows[0].revision,ticket.revision);
    assert_eq!(view.rows[0].attachment_count,1);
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

#[tokio::test]
async fn client_observations_are_authenticated_distinct_and_ephemeral() {
    let srv = server().await;
    let http = Client::new();
    let id = RequestId::new().to_string();
    let path = "/v1/desktop/clients";
    // The observer itself has no client header and must not become a client node.
    let read = || request(&http, &srv, reqwest::Method::GET, path);
    assert!(read()
        .send()
        .await
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap()
        .is_empty());
    let unauth = http
        .get(format!("{}{path}", srv.url))
        .header(VERSION_HEADER, "1")
        .header("x-factory-client-id", &id)
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    assert!(read()
        .send()
        .await
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap()
        .is_empty());
    for (id, kind) in [(&id, "desktop"), (&RequestId::new().to_string(), "cli")] {
        assert!(read()
            .header("x-factory-client-id", id)
            .header("x-factory-client-kind", kind)
            .header("x-factory-client-os", "Windows")
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
    }
    let observed = read()
        .send()
        .await
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap();
    assert_eq!(observed.len(), 2);
    assert!(observed.iter().any(|c| c.name == "Desktop" && c.operating_system.as_deref() == Some("Windows")));
    assert!(observed.iter().any(|c| c.name == "CLI"));
    assert!(observed.iter().all(|c| c.observed_unix_ms > 0));
    // Repeated calls from the same instance update rather than duplicate it.
    let body = read()
        .header("x-factory-client-id", &id)
        .header("x-factory-client-kind", "desktop")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!body.contains(TOKEN));
    assert_eq!(
        serde_json::from_str::<Vec<ClientPresence>>(&body)
            .unwrap()
            .len(),
        2
    );
    let other = server().await;
    assert!(request(&http, &other, reqwest::Method::GET, path)
        .send()
        .await
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn android_presence_reports_internet_without_a_public_source_address() {
    let srv = server().await;
    let http = Client::new();
    let id = RequestId::new().to_string();
    let android = || {
        request(&http, &srv, reqwest::Method::GET, "/v1/desktop/clients")
            .header("x-factory-client-id", &id)
            .header("x-factory-client-kind", "android")
    };
    for (header, expected) in [(Some("true"), true), (None, false), (Some("invalid"), false)] {
        let mut request = android();
        if let Some(value) = header {
            request = request.header("x-factory-client-internet", value);
        }
        let clients = request.send().await.unwrap().error_for_status().unwrap()
            .json::<Vec<ClientPresence>>().await.unwrap();
        assert_eq!(clients.len(), 1);
        assert_eq!(clients[0].name, "Android");
        assert_eq!(clients[0].ip, "127.0.0.1".parse().ok());
        assert_eq!(clients[0].reported_internet, expected);
    }
}

#[tokio::test]
async fn overview_uses_trusted_client_addresses_except_for_server_runners() {
    let srv = server_with_proxy(Some(factoryd::TrustedClientProxy(
        "127.0.0.1".parse().unwrap(),
    )))
    .await;
    let http = Client::new();
    let clients_path = "/v1/desktop/clients";
    let client_id = RequestId::new().to_string();
    let desktop = || {
        request(&http, &srv, reqwest::Method::GET, clients_path)
            .header("x-factory-client-id", &client_id)
            .header("x-factory-client-kind", "desktop")
    };
    let clients = desktop()
        .header("x-real-ip", "::ffff:8.8.8.8")
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Vec<ClientPresence>>()
        .await
        .unwrap();
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].ip, "8.8.8.8".parse().ok());
    for (headers, expected) in [
        (&[][..], "127.0.0.1"),
        (&["invalid"][..], "127.0.0.1"),
        (&["10.0.0.1"][..], "10.0.0.1"),
        (&["8.8.8.8", "1.1.1.1"][..], "127.0.0.1"),
    ] {
        let mut request = desktop().header("x-forwarded-for", "8.8.4.4");
        for &value in headers {
            request = request.header("x-real-ip", value);
        }
        let clients = request
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Vec<ClientPresence>>()
            .await
            .unwrap();
        assert_eq!(clients[0].ip, expected.parse().ok());
    }

    let mut server_runner = runner();
    server_runner.location = RunnerLocation::Server;
    for (runner, before, after) in [
        (runner(), "1.1.1.1", "2606:4700::42"),
        (server_runner, "127.0.0.1", "127.0.0.1"),
    ] {
        let registration = request(&http, &srv, reqwest::Method::POST, "/v1/runners/register")
            .header("x-real-ip", "1.1.1.1")
            .json(&runner)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Registration>()
            .await
            .unwrap();
        let read_ip = || async {
            request(&http, &srv, reqwest::Method::GET, "/v1/desktop/presence")
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<DesktopPresence>()
                .await
                .unwrap()
                .runners
                .into_iter()
                .find(|r| r.id == runner.id)
                .unwrap()
                .ip
        };
        assert_eq!(read_ip().await, before.parse().ok());
        request(
            &http,
            &srv,
            reqwest::Method::POST,
            &format!("/v1/runners/{}/heartbeat", runner.id),
        )
        .header("x-real-ip", "2606:4700::42")
        .json(&Heartbeat {
            issues: None,
             claude_catalog: None,
             claude_usage: None,
            resources: None,
            registration_id: registration.registration_id,
            opencode: runner.opencode.clone(),
        })
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
        assert_eq!(read_ip().await, after.parse().ok());
    }
}

#[tokio::test]
async fn project_deletion_management_client_is_confirmed_and_replayed() {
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
async fn command_poll_requires_current_runner_registration() {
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
async fn container_reports_require_the_registered_freezer_capability() {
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
async fn project_ticket_routes_expose_revision_conflicts_and_durable_event_cursor() {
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

struct Server {
    url: String,
    task: tokio::task::JoinHandle<()>,
    store: factoryd::store::Store,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
async fn server() -> Server {
    server_with_proxy(None).await
}
async fn server_with_proxy(proxy: Option<factoryd::TrustedClientProxy>) -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    // Schema/pool initialization is synchronous; finish it before starting
    // client request deadlines on the current-thread test runtime.
    let store = factoryd::store::Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let fixture_store=store.clone();
    let task = tokio::spawn(async move {
        let router = factoryd::router(
            TOKEN,
            store,
        );
        let router = match proxy {
            Some(proxy) => router.layer(axum::Extension(proxy)),
            None => router,
        };
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Server { url, task, store: fixture_store }
}
fn runner() -> RegisterRunner {
    RegisterRunner {
        capabilities: vec![],
        id: RunnerId::new(),
        instance_id: InstanceId::new(),
        name: "laptop".into(),
        location: RunnerLocation::Local,
        version: "0.1.0".into(),
        opencode: OpenCodeStatus::NotConfigured,
    }
}
fn request(
    client: &Client,
    server: &Server,
    method: reqwest::Method,
    path: &str,
) -> reqwest::RequestBuilder {
    client
        .request(method, format!("{}{path}", server.url))
        .bearer_auth(TOKEN)
        .header(VERSION_HEADER, "1")
}

#[tokio::test]
async fn rejects_missing_auth_wrong_protocol_and_invalid_payload_without_leaking_body() {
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
async fn simultaneous_instances_cannot_steal_a_live_runner_and_stale_heartbeats_fail() {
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
    let snapshot = request(&client, &server, reqwest::Method::GET, "/v1/desktop/presence")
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
async fn only_the_departing_instance_frees_its_runner_for_a_replacement() {
    let server = server().await;
    let client = Client::new();
    let first = runner();
    let mut replacement = first.clone();
    replacement.instance_id = InstanceId::new();
    let register = |body: &RegisterRunner| {
        request(&client, &server, reqwest::Method::POST, "/v1/runners/register").json(body).send()
    };
    let registration = register(&first).await.unwrap().json::<Registration>().await.unwrap();
    assert_eq!(register(&replacement).await.unwrap().status(), StatusCode::CONFLICT);
    let depart = |registration: RegistrationId| {
        let path = format!("/v1/runners/{}/registrations/{registration}", first.id);
        request(&client, &server, reqwest::Method::DELETE, &path).send()
    };
    assert_eq!(depart(RegistrationId::new()).await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(register(&replacement).await.unwrap().status(), StatusCode::CONFLICT);
    assert_eq!(depart(registration.registration_id).await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(register(&replacement).await.unwrap().status(), StatusCode::OK);
    let stale = request(&client, &server, reqwest::Method::POST, &format!("/v1/runners/{}/heartbeat", first.id))
        .json(&Heartbeat {
            claude_catalog: None,
            claude_usage: None,
            resources: None,
            registration_id: registration.registration_id,
            opencode: OpenCodeStatus::Unavailable,
            issues: None,
        })
        .send().await.unwrap();
    assert_eq!(stale.json::<ApiError>().await.unwrap().code, ErrorCode::RegistrationExpired);
}
