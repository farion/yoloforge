use super::*;
use factory_protocol::runner_diagnostics::{Job, Page, Query, CAPABILITY};
use tokio::sync::{oneshot, Notify};
use std::time::Duration;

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
    fn drop(&mut self) { self.0.pending.lock().unwrap().remove(&self.1); }
}
fn response(page: Page) -> Response {
    ([(axum::http::header::CACHE_CONTROL, "no-store")], Json(page)).into_response()
}

pub(super) async fn agent(State(app): State<App>, Path((actor, command)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap, Json(query): Json<Query>) -> Response {
    if !query.valid() { return response(Page::error("invalid_query")); }
    let Some(token) = headers.get("authorization").and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_owned)
    else { return error(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, "Active Factory session grant required"); };
    let registry = app.registry.read().await;
    let registration = if actor == store::factory_merger::actor() { None } else {
        let Some(entry) = registry.entries.get(&actor).filter(|e| e.connection() != ConnectionState::Unreachable)
        else { return response(Page::error("agent_runner_unreachable")); };
        Some(entry.registration)
    };
    let store = app.store.clone();
    let allowed = match tokio::task::spawn_blocking(move || store.diagnostic_runners(actor, registration, command, &token)).await {
        Ok(Ok(ids)) => ids,
        Ok(Err(err)) => return db_error(err, RequestId::new()),
        Err(_) => return db_error(StoreError::Internal, RequestId::new()),
    };
    // Keep the requesting registration pinned until authorization completes.
    drop(registry);
    if let Some(runner) = query.runner {
        if !allowed.contains(&runner) { return error(StatusCode::NOT_FOUND, ErrorCode::NotFound, "Runner is not assigned to this project"); }
        read(&app, runner, query).await
    } else {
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
                 "resources": entry.filter(|e| e.connection()==ConnectionState::Online)
                     .and_then(|e|e.resources.as_ref())
                     .filter(|usage|unix_ms().saturating_sub(usage.captured_unix_ms)<30_000),
                "diagnostics_available": entry.is_some_and(|e| e.connection() != ConnectionState::Unreachable
                    && e.input.capabilities.iter().any(|c| c == CAPABILITY)),
            })
        }).collect();
        ([(axum::http::header::CACHE_CONTROL, "no-store")], Json(serde_json::json!({"runners": runners}))).into_response()
    }
}

async fn read(app: &App, runner: RunnerId, query: Query) -> Response {
    let id = RequestId::new();
    let (reply, receive) = oneshot::channel();
    {
        let registry = app.registry.read().await;
        let Some(entry) = registry.entries.get(&runner).filter(|e| e.connection() != ConnectionState::Unreachable)
        else { return response(Page::error("runner_unreachable")); };
        if !entry.input.capabilities.iter().any(|c| c == CAPABILITY) { return response(Page::error("runner_upgrade_required")); }
        let mut pending = app.runner_diagnostics.pending.lock().unwrap();
        if pending.len() >= 64 || pending.values().filter(|p| p.runner == runner).count() >= 4 {
            return response(Page::error("runner_diagnostics_busy"));
        }
        pending.insert(id, Pending { runner, registration: entry.registration, job: Some(Job { id, query }), reply });
    }
    let _cleanup = Cleanup(app.runner_diagnostics.clone(), id);
    app.runner_diagnostics.changed.notify_waiters();
    response(tokio::time::timeout(Duration::from_secs(8), receive).await.ok()
        .and_then(Result::ok).unwrap_or_else(|| Page::error("runner_diagnostics_timeout")))
}

pub(super) async fn poll(State(app): State<App>, Path(runner): Path<RunnerId>, headers: HeaderMap) -> Response {
    let receive = async {
        loop {
            let changed = app.runner_diagnostics.changed.notified();
            let registry = runner_access(&app, runner, &headers).await?;
            let registration = registry.entries[&runner].registration;
            let job = app.runner_diagnostics.pending.lock().unwrap().values_mut()
                .find(|p| p.runner == runner && p.registration == registration && p.job.is_some())
                .and_then(|p| p.job.take());
            drop(registry);
            if job.is_some() { return Ok::<_, Box<Response>>(job); }
            changed.await;
        }
    };
    match tokio::time::timeout(Duration::from_secs(18), receive).await {
        Ok(Ok(job)) => Json(job).into_response(),
        Ok(Err(err)) => *err,
        Err(_) => Json(Option::<Job>::None).into_response(),
    }
}

impl Broker {
    fn complete(&self, runner: RunnerId, registration: RegistrationId, id: RequestId, mut page: Page) -> bool {
        if !page.bounded() { return false; }
        // Defense in depth: no credential-bearing Runner response reaches the agent.
        if let Page::Ok { lines, .. } = &mut page {
            for line in lines { line.text = factory_protocol::runner_diagnostics::redact(&line.text); }
        }
        if !page.bounded() { return false; }
        let mut pending = self.pending.lock().unwrap();
        if !pending.get(&id).is_some_and(|p| p.runner == runner && p.registration == registration && p.job.is_none()) {
            return false;
        }
        pending.remove(&id).is_some_and(|p| p.reply.send(page).is_ok())
    }
}
pub(super) async fn report(State(app): State<App>, Path((runner, id)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap, Json(page): Json<Page>) -> Response {
    let registry = match runner_access(&app, runner, &headers).await { Ok(r) => r, Err(e) => return *e };
    Json(app.runner_diagnostics.complete(runner, registry.entries[&runner].registration, id, page)).into_response()
}

#[test]
fn stateless_diagnostics_pin_registration_and_clean_cancelled_requests() {
    let broker = Arc::new(Broker::default());
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let id = RequestId::new();
    let (reply, mut receive) = oneshot::channel();
    broker.pending.lock().unwrap().insert(id, Pending { runner, registration, job: None, reply });
    assert!(!broker.complete(runner, RegistrationId::new(), id, Page::error("invalid_query")));
    assert!(!broker.complete(RunnerId::new(), registration, id, Page::error("invalid_query")));
    assert!(broker.complete(runner, registration, id, Page::error("invalid_query")));
    assert!(receive.try_recv().is_ok());
    let (reply, _) = oneshot::channel();
    broker.pending.lock().unwrap().insert(id, Pending { runner, registration, job: None, reply });
    drop(Cleanup(broker.clone(), id));
    assert!(broker.pending.lock().unwrap().is_empty());
}
