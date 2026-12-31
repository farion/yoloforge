use super::*;
use factory_protocol::models::*;

fn invalid() -> Response {
    error(
        StatusCode::BAD_REQUEST,
        ErrorCode::InvalidRequest,
        "Ungültige Modellkonfiguration",
    )
}

pub(super) async fn factory(State(app): State<App>) -> Response {
    db_call(RequestId::new(), move || app.store.factory_models()).await
}

#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CatalogCursor {
    after: Option<RequestId>,
}

pub(super) async fn catalog_changes(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::extract::Query(cursor): axum::extract::Query<CatalogCursor>,
    axum::Extension(principal): axum::Extension<Principal>,
) -> Response {
    if crate::runner_queue::streaming(&headers, 20) {
        return crate::runner_queue::stream(receive_catalog(
            app, runner, headers, principal, cursor, true,
        ));
    }
    match receive_catalog(app, runner, headers, principal, cursor, false).await {
        Ok(value) => Json(value).into_response(),
        Err(response) => response,
    }
}

fn catalog_snapshot(
    revision: RequestId,
    active: bool,
    read: impl FnOnce() -> Result<bool, StoreError>,
) -> Result<CatalogState, StoreError> {
    if !active {
        return Err(StoreError::Forbidden("Runner credential revoked"));
    }
    Ok(CatalogState {
        revision,
        claude_enabled: read()?,
        model_details: true,
    })
}

async fn receive_catalog(
    app: App,
    runner: RunnerId,
    headers: HeaderMap,
    principal: Principal,
    cursor: CatalogCursor,
    streaming: bool,
) -> Result<CatalogState, Response> {
    let mut changes = app.store.0.work_wakeups.models.subscribe();
    let deadline = tokio::time::Instant::now()
        + std::time::Duration::from_secs(if streaming { 3600 } else { 55 });
    loop {
        let access = app.store.0.work_wakeups.background("auth");
        let committed = access.notified();
        tokio::pin!(committed);
        committed.as_mut().enable();
        let guard = runner_access(&app, runner, &headers)
            .await
            .map_err(|error| *error)?;
        drop(guard);
        let store = app.store.clone();
        let identity = principal.clone();
        let active = tokio::task::spawn_blocking(move || identity.active(&store))
            .await
            .unwrap_or(false);
        if !active {
            return Err(error(
                StatusCode::UNAUTHORIZED,
                ErrorCode::Unauthorized,
                "Runner credential revoked",
            ));
        }
        if app.stopping.load(std::sync::atomic::Ordering::Acquire) {
            return Err(error(
                StatusCode::SERVICE_UNAVAILABLE,
                ErrorCode::Internal,
                "Server stopping",
            ));
        }
        if Some(*changes.borrow_and_update()) != cursor.after
            || tokio::time::Instant::now() >= deadline
        {
            break;
        }
        tokio::select! {
            _=changes.changed()=>{},
            _=committed=>{},
            _=tokio::time::sleep_until(deadline)=>{},
        }
    }
    let guard = runner_access(&app, runner, &headers)
        .await
        .map_err(|error| *error)?;
    drop(guard);
    let revision = *changes.borrow_and_update();
    let store = app.store.clone();
    db_read(move || {
        catalog_snapshot(revision, principal.active(&store), || {
            store.claude_catalog_enabled()
        })
    })
    .await
}

pub(super) async fn setup(
    gateway: Option<axum::Extension<model_gateway::Gateway>>,
) -> Json<serde_json::Value> {
    Json(serde_json::json!({"managed": gateway.is_some()}))
}

pub(super) async fn usage(
    State(app): State<App>,
    gateway: Option<axum::Extension<model_gateway::Gateway>>,
) -> Response {
    let Some(axum::Extension(gateway)) = gateway else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::Internal,
            "Die native Provider-Verbindung ist gerade nicht verfügbar",
        );
    };
    let store = app.store.clone();
    let selected = match tokio::task::spawn_blocking(move || store.selected_claude_runner()).await {
        Ok(Ok(selected)) => selected,
        _ => return db_error(StoreError::Internal, RequestId::new()),
    };
    let registry = app.registry.read().await;
    let claude = selected.and_then(|id| {
        registry
            .entries
            .get(&id)
            .filter(|entry| entry.connection() == ConnectionState::Online)
            .and_then(|entry| runner_quota(entry.claude_usage.as_ref(), unix_ms()))
    });
    drop(registry);
    match gateway.provider_usage(claude).await {
        Ok(rows) => (
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(rows),
        )
            .into_response(),
        Err(_) => error(
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::Internal,
            "Provider-Kontingente können gerade nicht geladen werden",
        ),
    }
}

fn runner_quota(
    sample: Option<&factory_protocol::provider_usage::ProviderUsage>,
    now: u64,
) -> Option<factory_protocol::provider_usage::ProviderUsage> {
    sample
        .filter(|sample| sample.valid() && sample.fresh(now))
        .cloned()
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/model_routes/support/stateless_claude_quota_drops_old_or_invalid_runner_samples.rs"));

pub(super) async fn set_factory(
    State(app): State<App>,
    axum::Extension(principal): axum::Extension<Principal>,
    gateway: Option<axum::Extension<model_gateway::Gateway>>,
    body: Result<Json<SetFactoryModels>, JsonRejection>,
) -> Response {
    if principal.role != DeviceRole::Admin {
        return error(
            StatusCode::FORBIDDEN,
            ErrorCode::Unauthorized,
            "Nur Factory-Admins können das Standardmodell und Zugänge ändern",
        );
    }
    let Ok(Json(body)) = body else {
        return invalid();
    };
    if let Some(axum::Extension(gateway)) = gateway {
        if let Some(model) = &body.settings.default_model {
            let store = app.store.clone();
            let existing = tokio::task::spawn_blocking(move || store.factory_models()).await;
            let unchanged = existing.is_ok_and(|s| {
                s.is_ok_and(|current| current.default_model.as_ref() == Some(model))
            });
            // Claude Agent is served by the user's local Runner and the Factory's own OpenCode, not the gateway.
            if !unchanged
                && !matches!(
                    gateway
                        .access_status(app.store.clone(), model.access_id.clone())
                        .await,
                    "ready" | "local_only"
                )
            {
                return error(
                    StatusCode::CONFLICT,
                    ErrorCode::InvalidRequest,
                    "Den Zugang für das Standardmodell zuerst verbinden",
                );
            }
        }
    }
    db_call(body.request_id, move || app.store.set_factory_models(body)).await
}

pub(super) async fn project(State(app): State<App>, Path(id): Path<ProjectId>) -> Response {
    db_call(RequestId::new(), move || app.store.project_models(id)).await
}

pub(super) async fn set_project(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<SetProjectModels>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    db_call(body.request_id, move || {
        app.store.set_project_models(id, body)
    })
    .await
}

pub(super) async fn task(State(app): State<App>, Path(id): Path<TicketId>) -> Response {
    db_call(RequestId::new(), move || app.store.task_models(id)).await
}

pub(super) async fn set_task(
    State(app): State<App>,
    Path(id): Path<TicketId>,
    body: Result<Json<SetTaskModel>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    db_call(body.request_id, move || app.store.set_task_model(id, body)).await
}

pub(super) async fn submit(
    State(app): State<App>,
    body: Result<Json<SubmitTaskWithModel>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    db_call(body.submission.task.request_id, move || {
        app.store.submit_task_with_model(body)
    })
    .await
}
