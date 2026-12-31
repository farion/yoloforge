use super::*;
use factory_protocol::mcp::{
    LocalMcpProbe, LocalMcpProbeStatus as ProbeStatus, LocalMcpProbeView,
    LOCAL_MCP_PROBE_CAPABILITY,
};
use serde::Deserialize;
use std::time::Duration;

const TTL: Duration = Duration::from_secs(45);
const RETAIN: Duration = Duration::from_secs(120);
pub(super) type Probes = BTreeMap<RequestId, Entry>;

pub(super) struct Entry {
    runner: RunnerId,
    registration: RegistrationId,
    operator: Option<DeviceId>,
    mcp: String,
    revision: Revision,
    claimed: bool,
    started: Instant,
    status: ProbeStatus,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    runner: RunnerId,
    expected_revision: Revision,
}

fn status_of(entry: &Entry) -> ProbeStatus {
    if entry.status == ProbeStatus::Pending && entry.started.elapsed() >= TTL {
        ProbeStatus::Unavailable
    } else {
        entry.status
    }
}

fn forbidden() -> Response {
    error(
        StatusCode::FORBIDDEN,
        ErrorCode::Unauthorized,
        "Nur Factory-Admins können lokale MCPs testen",
    )
}

fn unavailable() -> Response {
    error(
        StatusCode::CONFLICT,
        ErrorCode::InvalidRequest,
        "Der gespeicherte MCP oder der gewählte Runner ist nicht verfügbar",
    )
}

pub(super) async fn start(
    State(app): State<App>,
    Path(id): Path<String>,
    axum::Extension(principal): axum::Extension<Principal>,
    body: Result<Json<Start>, JsonRejection>,
) -> Response {
    if principal.role != DeviceRole::Admin {
        return forbidden();
    }
    let Ok(Json(body)) = body else {
        return unavailable();
    };
    let registration = app
        .registry
        .read()
        .await
        .entries
        .get(&body.runner)
        .filter(|entry| {
            entry.connection() == ConnectionState::Online
                && matches!(entry.input.opencode, OpenCodeStatus::Ready { .. })
                && entry.supports(LOCAL_MCP_PROBE_CAPABILITY)
        })
        .map(|entry| entry.registration);
    let Some(registration) = registration else {
        return unavailable();
    };
    let store = app.store.clone();
    let runner = body.runner;
    let mcp = id.clone();
    let revision = body.expected_revision;
    if !tokio::task::spawn_blocking(move || lookup(&store, runner, &mcp, revision).is_some())
        .await
        .unwrap_or(false)
    {
        return unavailable();
    }
    let mut entries = app.mcp_probes.lock().await;
    entries.retain(|_, entry| entry.started.elapsed() < RETAIN);
    if entries.len() >= 256
        || entries
            .values()
            .any(|entry| entry.runner == runner && status_of(entry) == ProbeStatus::Pending)
    {
        return unavailable();
    }
    let job = RequestId::new();
    entries.insert(
        job,
        Entry {
            runner,
            registration,
            operator: principal.device_id,
            mcp: id,
            revision,
            claimed: false,
            started: Instant::now(),
            status: ProbeStatus::Pending,
        },
    );
    drop(entries);
    app.store
        .0
        .work_wakeups
        .background("mcp-probe")
        .notify_waiters();
    Json(LocalMcpProbeView {
        id: job,
        status: ProbeStatus::Pending,
    })
    .into_response()
}

fn lookup(store: &Store, runner: RunnerId, mcp: &str, revision: Revision) -> Option<Vec<String>> {
    let catalog = store.local_mcp_catalog().ok()?;
    if catalog.revision != revision {
        return None;
    }
    catalog
        .entries
        .into_iter()
        .find(|entry| entry.id == mcp && entry.enabled_on(runner))
        .map(|entry| entry.command)
}

pub(super) async fn status(
    State(app): State<App>,
    Path(id): Path<RequestId>,
    axum::Extension(principal): axum::Extension<Principal>,
) -> Response {
    if principal.role != DeviceRole::Admin {
        return forbidden();
    }
    let entries = app.mcp_probes.lock().await;
    let Some(entry) = entries
        .get(&id)
        .filter(|entry| entry.operator == principal.device_id && entry.started.elapsed() < RETAIN)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    Json(LocalMcpProbeView {
        id,
        status: status_of(entry),
    })
    .into_response()
}

pub(super) async fn take(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::Extension(principal): axum::Extension<Principal>,
    axum::extract::Query(wait): axum::extract::Query<crate::runner_queue::Wait>,
) -> Response {
    if crate::runner_queue::streaming(&headers, wait.wait_seconds) {
        return crate::runner_queue::stream(async move {
            crate::work_wakeup::receive_scheduled(
                &app.store.0.work_wakeups.background("mcp-probe"),
                tokio::time::Instant::now() + Duration::from_secs(3600),
                || async {
                    if app.stopping.load(std::sync::atomic::Ordering::Acquire) {
                        return Err(error(
                            StatusCode::SERVICE_UNAVAILABLE,
                            ErrorCode::Internal,
                            "Server stopping",
                        ));
                    }
                    take_value(&app, runner, &headers, &principal)
                        .await
                        .map(|probe| (probe, None))
                },
                |probe, _| probe.is_some(),
            )
            .await
        });
    }
    match take_value(&app, runner, &headers, &principal).await {
        Ok(probe) => Json(probe).into_response(),
        Err(response) => response,
    }
}

async fn take_value(
    app: &App,
    runner: RunnerId,
    headers: &HeaderMap,
    principal: &Principal,
) -> Result<Option<LocalMcpProbe>, Response> {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return Err(*error),
    };
    let registration = guard.entries[&runner].registration;
    drop(guard);
    let candidate = {
        let mut entries = app.mcp_probes.lock().await;
        entries
            .iter_mut()
            .find(|(_, entry)| {
                entry.runner == runner
                    && entry.registration == registration
                    && !entry.claimed
                    && status_of(entry) == ProbeStatus::Pending
            })
            .map(|(id, entry)| {
                entry.claimed = true;
                (*id, entry.mcp.clone(), entry.revision, entry.operator)
            })
    };
    let Some((id, mcp, revision, operator)) = candidate else {
        return Ok(None);
    };
    let store = app.store.clone();
    let runner_principal = principal.clone();
    let command = tokio::task::spawn_blocking(move || {
        let principal = Principal {
            role: DeviceRole::Admin,
            runner_id: None,
            device_id: operator,
        };
        if !runner_principal.active(&store) || !principal.active(&store) {
            return None;
        }
        lookup(&store, runner, &mcp, revision)
    })
    .await
    .ok()
    .flatten();
    if command.is_none() {
        if let Some(entry) = app.mcp_probes.lock().await.get_mut(&id) {
            entry.status = ProbeStatus::Unavailable;
        }
    }
    Ok(command.map(|command| LocalMcpProbe { id, command }))
}

pub(super) async fn finish(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    body: Json<LocalMcpProbeView>,
) -> Response {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let registration = guard.entries[&runner].registration;
    drop(guard);
    let mut entries = app.mcp_probes.lock().await;
    let Some(entry) = entries.get_mut(&body.id).filter(|entry| {
        entry.runner == runner
            && entry.registration == registration
            && entry.claimed
            && status_of(entry) == ProbeStatus::Pending
            && body.status != ProbeStatus::Pending
    }) else {
        return unavailable();
    };
    entry.status = body.status;
    Json(LocalMcpProbeView {
        id: body.id,
        status: body.status,
    })
    .into_response()
}

#[cfg(test)]
#[path = "../tests/unit/mcp_probe/tests.rs"]
mod tests;
