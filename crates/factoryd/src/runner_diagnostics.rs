use super::*;
use factory_protocol::runner_diagnostics::{Job, Page, Query, CAPABILITY};
use std::time::Duration;
use tokio::sync::{oneshot, Notify};

#[derive(Default)]
pub(super) struct Broker {
    pending: std::sync::Mutex<BTreeMap<RequestId, Pending>>,
    changed: Notify,
}
struct Pending {
    runner: RunnerId,
    registration: RegistrationId,
    job: Option<Job>,
    reply: oneshot::Sender<Page>,
}
struct Cleanup(Arc<Broker>, RequestId);
impl Drop for Cleanup {
    fn drop(&mut self) {
        self.0.pending.lock().unwrap().remove(&self.1);
    }
}
fn response(page: Page) -> Response {
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(page),
    )
        .into_response()
}

pub(super) async fn agent(
    State(app): State<App>,
    Path((actor, command)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(query): Json<Query>,
) -> Response {
    if !query.valid() {
        return response(Page::error("invalid_query"));
    }
    let Some(token) = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
    else {
        return error(
            StatusCode::UNAUTHORIZED,
            ErrorCode::Unauthorized,
            "Active Factory session grant required",
        );
    };
    let registry = app.registry.read().await;
    let registration = if actor == store::factory_merger::actor() {
        None
    } else {
        let Some(entry) = registry
            .entries
            .get(&actor)
            .filter(|e| e.connection() != ConnectionState::Unreachable)
        else {
            return response(Page::error("agent_runner_unreachable"));
        };
        Some(entry.registration)
    };
    let store = app.store.clone();
    if let Some(runner) = query.runner {
        let authorize = || {
            let store = store.clone();
            let token = token.clone();
            tokio::task::spawn_blocking(move || {
                store.authorize_runner_log(actor, registration, command, &token)
            })
        };
        match authorize().await {
            Ok(Ok(_)) => (),
            Ok(Err(err)) => return db_error(err, RequestId::new()),
            Err(_) => return db_error(StoreError::Internal, RequestId::new()),
        }
        drop(registry);
        let result = read(&app, runner, query).await;
        // The remote call can outlive a permission change or the session itself.
        return match authorize().await {
            Ok(Ok(_)) => result,
            Ok(Err(err)) => db_error(err, RequestId::new()),
            Err(_) => db_error(StoreError::Internal, RequestId::new()),
        };
    }
    let allowed = match tokio::task::spawn_blocking(move || {
        store.diagnostic_runners(actor, registration, command, &token)
    })
    .await
    {
        Ok(Ok(ids)) => ids,
        Ok(Err(err)) => return db_error(err, RequestId::new()),
        Err(_) => return db_error(StoreError::Internal, RequestId::new()),
    };
    // Keep the requesting registration pinned until authorization completes.
    drop(registry);
    {
        let registry = app.registry.read().await;
        let runners: Vec<_> = allowed.iter().map(|id| {
            let entry = registry.entries.get(id);
            serde_json::json!({
                "id": id,
                "name": entry.map(|e| e.input.name.as_str()),
                 "connection": entry.map(|e| e.connection()).unwrap_or(ConnectionState::Unreachable),
                 "location": entry.map(|e| &e.input.location),
                 "capabilities": entry.map(|e| &e.input.capabilities),
                 "opencode": entry.map(|e| &e.input.opencode),
                 "issues": diagnostic_issues(entry.map(|e| e.issues.as_slice()).unwrap_or_default()),
                 "resources": entry.filter(|e| e.connection()==ConnectionState::Online)
                     .and_then(|e|e.resources.as_ref())
                     .filter(|usage|unix_ms().saturating_sub(usage.captured_unix_ms)<RUNNER_LEASE_MS),
                "diagnostics_available": entry.is_some_and(|e| e.connection() != ConnectionState::Unreachable
                    && e.input.capabilities.iter().any(|c| c == CAPABILITY)),
            })
        }).collect();
        (
            [(axum::http::header::CACHE_CONTROL, "no-store")],
            Json(serde_json::json!({"runners": runners})),
        )
            .into_response()
    }
}

fn diagnostic_issues(issues: &[RunnerIssue]) -> Vec<RunnerIssue> {
    issues
        .iter()
        .map(|issue| RunnerIssue {
            operation: factory_protocol::runner_diagnostics::redact(&issue.operation),
            message: factory_protocol::runner_diagnostics::redact(&issue.message),
            retrying: issue.retrying,
        })
        .collect()
}

async fn read(app: &App, runner: RunnerId, query: Query) -> Response {
    let id = RequestId::new();
    let (reply, receive) = oneshot::channel();
    {
        let registry = app.registry.read().await;
        let Some(entry) = registry
            .entries
            .get(&runner)
            .filter(|e| e.connection() != ConnectionState::Unreachable)
        else {
            return response(Page::error("runner_unreachable"));
        };
        if !entry.input.capabilities.iter().any(|c| c == CAPABILITY) {
            return response(Page::error("runner_upgrade_required"));
        }
        let mut pending = app.runner_diagnostics.pending.lock().unwrap();
        if pending.len() >= 64 || pending.values().filter(|p| p.runner == runner).count() >= 4 {
            return response(Page::error("runner_diagnostics_busy"));
        }
        pending.insert(
            id,
            Pending {
                runner,
                registration: entry.registration,
                job: Some(Job { id, query }),
                reply,
            },
        );
    }
    let _cleanup = Cleanup(app.runner_diagnostics.clone(), id);
    app.runner_diagnostics.changed.notify_waiters();
    response(
        tokio::time::timeout(Duration::from_secs(8), receive)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_else(|| Page::error("runner_diagnostics_timeout")),
    )
}

pub(super) async fn poll(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
) -> Response {
    let receive = async {
        loop {
            let changed = app.runner_diagnostics.changed.notified();
            let registry = runner_access(&app, runner, &headers).await?;
            let registration = registry.entries[&runner].registration;
            let job = app
                .runner_diagnostics
                .pending
                .lock()
                .unwrap()
                .values_mut()
                .find(|p| p.runner == runner && p.registration == registration && p.job.is_some())
                .and_then(|p| p.job.take());
            drop(registry);
            if job.is_some() {
                return Ok::<_, Box<Response>>(job);
            }
            tokio::select! {
                _=changed=>{},
                _=app.store.0.work_wakeups.shutdown.cancelled()=>return Ok(None),
            }
        }
    };
    match tokio::time::timeout(Duration::from_secs(18), receive).await {
        Ok(Ok(job)) => Json(job).into_response(),
        Ok(Err(err)) => *err,
        Err(_) => Json(Option::<Job>::None).into_response(),
    }
}

impl Broker {
    fn complete(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: RequestId,
        mut page: Page,
    ) -> bool {
        if !page.bounded() {
            return false;
        }
        // Defense in depth: no credential-bearing Runner response reaches the agent.
        if let Page::Ok { lines, .. } = &mut page {
            for line in lines {
                line.text = factory_protocol::runner_diagnostics::redact(&line.text);
            }
        }
        if !page.bounded() {
            return false;
        }
        let mut pending = self.pending.lock().unwrap();
        if !pending.get(&id).is_some_and(|p| {
            p.runner == runner && p.registration == registration && p.job.is_none()
        }) {
            return false;
        }
        pending
            .remove(&id)
            .is_some_and(|p| p.reply.send(page).is_ok())
    }
}
pub(super) async fn report(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    Json(page): Json<Page>,
) -> Response {
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(r) => r,
        Err(e) => return *e,
    };
    Json(
        app.runner_diagnostics
            .complete(runner, registry.entries[&runner].registration, id, page),
    )
    .into_response()
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/runner_diagnostics/support/stateless_diagnostics_pin_registration_and_clean_cancelled_requests.rs"));

#[cfg(test)]
#[path = "../tests/unit/runner_diagnostics/issues.rs"]
mod issues_tests;
