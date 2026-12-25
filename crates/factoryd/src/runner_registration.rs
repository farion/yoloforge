//! Factory runner registration.
use super::*;

pub(super) fn registration(app: &App, id: RegistrationId) -> Json<Registration> {
    Json(Registration {
        claude_usage: true,
        runner_health_retrying: true,
        runner_health: true,
        resource_telemetry: true,
        claude_catalog: true,
        registration_id: id,
        boot_id: app.boot_id,
        heartbeat_seconds: HEARTBEAT_INTERVAL.as_secs(),
    })
}

pub(super) fn reported_ping(headers: &axum::http::HeaderMap) -> Option<u64> {
    headers.get("x-factory-ping-ms").and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok()).filter(|value| *value <= 60_000)
}

pub(super) fn local_project_source(
    principal: &Principal, runner: RunnerId, location: RunnerLocation,
    capable: bool, peer: Option<IpAddr>,
) -> bool {
    // Native desktop sources are reached over HTTPS too. A device
    // credential bound to this runner is stronger than proxy topology.
    capable && location == RunnerLocation::Local
        && ((principal.role == DeviceRole::Runner && principal.runner_id == Some(runner))
            || peer.is_some_and(|ip| ip.is_loopback()))
}

pub(super) fn valid_runner_registration(body: &RegisterRunner) -> bool {
    valid_text(&body.name, 80)
        && valid_text(&body.version, 80)
        && body.capabilities.len() <= MAX_RUNNER_CAPABILITIES
        && body.capabilities.iter().all(|c| valid_text(c, 80))
}

pub(super) async fn register(
    State(app): State<App>,
    axum::Extension(principal): axum::Extension<Principal>,
    axum::Extension(addresses): axum::Extension<ObservedAddresses>,
    headers: HeaderMap,
    body: Result<Json<RegisterRunner>, JsonRejection>,
) -> Response {
    let Ok(Json(mut body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid registration JSON",
        );
    };
    if principal.runner_id.is_some_and(|id| id != body.id) {
        return error(
            StatusCode::FORBIDDEN,
            ErrorCode::Unauthorized,
            "Runner identity does not match device",
        );
    }
    if !valid_runner_registration(&body) {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid runner name, version or capabilities",
        );
    }
    let mut registry = app.registry.write().await;
    let now = Instant::now();
    let mut id = RegistrationId::new();
    if let Some(existing) = registry.entries.get(&body.id) {
        if existing.input.instance_id == body.instance_id {
            id = existing.registration;
        } else if !existing.departed
            && ConnectionState::from_age(now.duration_since(existing.seen)) != ConnectionState::Unreachable
        {
            return error(
                StatusCode::CONFLICT,
                ErrorCode::RunnerConflict,
                "Runner ID already used by another live instance",
            );
        }
    }
    let workspace = headers.get(RUNNER_WORKSPACE_HEADER)
        .filter(|value| value.as_bytes().len() <= 4096)
        .and_then(|value| serde_json::from_slice::<String>(value.as_bytes()).ok())
        .filter(|value| !value.is_empty() && value.len() <= 2048 && !value.contains('\0'));
    let (store, runner, preferred) = (app.store.clone(), body.id, body.name.clone());
    let no_intents=body.capabilities.iter().any(|c|c==NO_INTENTS_CAPABILITY);
    body.name = match tokio::task::spawn_blocking(move || {
        let name=store.identify_runner(runner, &preferred, workspace)?;
        store.set_runner_intent_policy(runner,no_intents)?;
        Ok::<_,StoreError>(name)
    }).await {
        Ok(Ok(name)) => name,
        Ok(Err(StoreError::NotFound)) => return error(StatusCode::FORBIDDEN, ErrorCode::Unauthorized, "Runner was removed"),
        Ok(Err(err)) => return db_error(err, RequestId::new()),
        Err(_) => return db_error(StoreError::Internal, RequestId::new()),
    };
    let sync_store = app.store.clone();
    let sync_runner = body.id;
    if !matches!(tokio::task::spawn_blocking(move ||sync_store.invalidate_runner_sync(sync_runner)).await, Ok(Ok(()))) {
        return db_error(StoreError::Internal, RequestId::new());
    }
    if body
        .capabilities
        .iter()
        .any(|c| c == TASK_IMAGES_CAPABILITY)
    {
        let store = app.store.clone();
        let runner = body.id;
        let local = body
            .capabilities
            .iter()
            .any(|c| c == LOCAL_PROJECT_CAPABILITY);
        let remote = body
            .capabilities
            .iter()
            .any(|c| c == mcp::REMOTE_MCP_CAPABILITY);
        let mcp_ready = (remote
            || body
                .capabilities
                .iter()
                .any(|c| c == mcp::LOCAL_MCP_CAPABILITY))
            && matches!(body.opencode, OpenCodeStatus::Ready { .. });
        let ready = matches!(body.opencode, OpenCodeStatus::Ready { .. })
            && !body.capabilities.iter().any(|c|c==WORKSPACE_HEALTH_CAPABILITY)
            && body.capabilities.iter().any(|c|factory_core::supports_intent_state_capability(c));
        let local_source =
            local_project_source(&principal, runner, body.location, local, addresses.peer);
        let checkpoint = body.capabilities.iter().any(|c| c == AUTOMATIC_CHECKPOINT_CAPABILITY);
        let server_runner = body.location == RunnerLocation::Server;
        let merger_worker=body.capabilities.iter().any(|c|c==project_sync::MERGER_WORKER_CAPABILITY);
        let native_boot = (checkpoint && body.location == RunnerLocation::Local
            && principal.role == DeviceRole::Runner && principal.runner_id == Some(runner))
            .then(|| headers.get(NATIVE_RUNNER_BOOT_HEADER)?.to_str().ok().and_then(NativeRunnerBoot::from_header))
            .flatten();
        if !matches!(
            tokio::task::spawn_blocking(move || {
                if !merger_worker && !no_intents {store.autostart_runner_at(runner, server_runner)?;}
                store.observe_native_runner_boot(runner, native_boot)?;
                store.observe_mcp_runner(runner, mcp_ready, remote)?;
                store.observe_merger_worker(runner,merger_worker && ready)?;
                store.observe_runner_hardware(runner, ready && !merger_worker, local_source, checkpoint, server_runner, None)?;
                if local {
                    store.recover_local_projects(runner)?;
                }
                Ok::<_, StoreError>(())
            })
            .await,
            Ok(Ok(()))
        ) {
            return db_error(StoreError::Internal, RequestId::new());
        }
    }
    let registered_unix_ms = unix_ms();
    registry.entries.insert(
        body.id,
        Entry {
            issues: Vec::new(),
            ip: addresses.for_runner(body.location),
            ping_ms: None,
            input: body,
            registration: id,
            seen: now,
            departed: false,
            unix_ms: registered_unix_ms,
            registered_unix_ms,
            sync_activity: Default::default(),
            checkout_verification: Default::default(),
            sync_storage: Default::default(),
            resources: None,
            claude_usage: None,
        },
    );
    registry.revision.0 += 1;
    app.store.signal_sync_event();
    registration(&app, id).into_response()
}

pub(super) async fn depart(
    State(app): State<App>,
    Path((id, registration)): Path<(String, String)>,
) -> Response {
    let (Ok(id), Ok(registration)) = (id.parse::<RunnerId>(), registration.parse::<RegistrationId>()) else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid runner registration");
    };
    let mut registry = app.registry.write().await;
    if let Some(entry) = registry.entries.get_mut(&id)
        .filter(|entry| entry.registration == registration)
    {
        entry.departed = true;
        registry.revision.0 += 1;
        let store=app.store.clone();
        app.runner_background.submit(id,move || {
            store.observe_runner_hardware(id,false,false,false,false,None)?;
            store.observe_mcp_runner(id,false,false)?;
            store.observe_merger_worker(id,false)
        });
    }
    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn heartbeat(
    State(app): State<App>,
    axum::Extension(principal): axum::Extension<Principal>,
    axum::Extension(addresses): axum::Extension<ObservedAddresses>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<Heartbeat>, JsonRejection>,
) -> Response {
    let Ok(id) = id.parse::<RunnerId>() else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid runner ID",
        );
    };
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid heartbeat JSON",
        );
    };
    if body.issues.as_ref().is_some_and(|issues| issues.len() > 64 || issues.iter().any(|issue| !issue.valid())) {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid runner health report");
    }
    let mut registry = app.registry.write().await;
    let Some(entry) = registry.entries.get_mut(&id) else {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::RegistrationExpired,
            "Runner must register",
        );
    };
    if entry.departed || entry.registration != body.registration_id {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::RegistrationExpired,
            "Runner registration no longer current",
        );
    }
    entry.seen = Instant::now();
    entry.unix_ms = unix_ms();
    entry.ip = addresses.for_runner(entry.input.location);
    entry.ping_ms = reported_ping(&headers);
    entry.input.opencode = body.opencode;
    if let Some(issues) = body.issues { entry.issues = issues; }
    if entry.input.location == RunnerLocation::Local {
        entry.claude_usage = body.claude_usage.filter(|sample| sample.valid());
    }
    if let Some(mut resources) = body.resources.filter(|usage| usage.valid()) {
        // Use the server clock: runner clocks do not define telemetry freshness.
        resources.captured_unix_ms = entry.unix_ms;
        entry.resources = Some(resources);
    }
    let workspace_ready = entry.resources.as_ref().map_or_else(
        || !entry.input.capabilities.iter().any(|c|c==WORKSPACE_HEALTH_CAPABILITY),
        |usage| usage.workspace_error.is_none() && unix_ms().saturating_sub(usage.captured_unix_ms) < 30_000);
    let input = entry.input.clone();
    let resources = entry.resources.clone();
    registry.revision.0 += 1;
    // Presence must stay available while database/recovery work is queued.
    drop(registry);
    if input
        .capabilities
        .iter()
        .any(|c| c == TASK_IMAGES_CAPABILITY)
    {
        let store = app.store.clone();
        let local = input
            .capabilities
            .iter()
            .any(|c| c == LOCAL_PROJECT_CAPABILITY);
        let remote = input
            .capabilities
            .iter()
            .any(|c| c == mcp::REMOTE_MCP_CAPABILITY);
        let mcp_ready = (remote
            || input
                .capabilities
                .iter()
                .any(|c| c == mcp::LOCAL_MCP_CAPABILITY))
            && matches!(input.opencode, OpenCodeStatus::Ready { .. });
        let ready = workspace_ready && matches!(input.opencode, OpenCodeStatus::Ready { .. })
            && input.capabilities.iter().any(|c|factory_core::supports_intent_state_capability(c));
        let local_source =
            local_project_source(&principal, id, input.location, local, addresses.peer);
        let checkpoint = input.capabilities.iter().any(|c| c == AUTOMATIC_CHECKPOINT_CAPABILITY);
        let server_runner = input.location == RunnerLocation::Server;
        let merger_worker=input.capabilities.iter().any(|c|c==project_sync::MERGER_WORKER_CAPABILITY);
        let no_intents=input.capabilities.iter().any(|c|c==NO_INTENTS_CAPABILITY);
        let local_runner=input.location==RunnerLocation::Local;
        let recovery_store=store.clone();
        let registry=app.registry.clone();
        let expected_registration=body.registration_id;
        if local_runner && !merger_worker {
            if let Some(catalog)=body.claude_catalog {
                let catalog_store=store.clone();
                let catalog_registry=registry.clone();
                // None means no new catalog observation. A subsequent recovery
                // heartbeat must not discard this pending, explicit catalog.
                app.runner_catalog_background.submit(id,move || {
                    let current=catalog_registry.blocking_read().entries.get(&id).is_some_and(|entry|
                        !entry.departed && entry.registration==expected_registration);
                    if !current {return Ok(());}
                    catalog_store.observe_claude_catalog(id,catalog)
                });
            }
        }
        app.runner_background.submit(id,move || {
            // Replaced registrations must not replay old catalog/recovery work.
            let current=registry.blocking_read().entries.get(&id).is_some_and(|entry|
                !entry.departed && entry.registration==expected_registration);
            if !current {return Ok(());}
            if !merger_worker && !no_intents {
                recovery_store.autostart_runner_at(id,server_runner)?;
            }
            if local {recovery_store.recover_local_projects(id)?;}
            Ok(())
        });
        if !matches!(
            tokio::task::spawn_blocking(move || {
                store.observe_mcp_runner(id, mcp_ready, remote)?;
                store.observe_merger_worker(id,merger_worker && ready)?;
                store.observe_runner_hardware(id, ready && !merger_worker, local_source, checkpoint, server_runner, resources.as_ref())?;
                Ok::<_, StoreError>(())
            })
            .await,
            Ok(Ok(()))
        ) {
            return db_error(StoreError::Internal, RequestId::new());
        }
    }
    registration(&app, body.registration_id).into_response()
}
