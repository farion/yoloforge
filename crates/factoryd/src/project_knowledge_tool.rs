use super::*;
use factory_protocol::project_knowledge::Lookup;

pub(super) async fn issue(
    State(app): State<App>,
    Path((runner, command)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
) -> Response {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(response) => return *response,
    };
    if !guard.entries[&runner].supports(factory_protocol::project_knowledge::CAPABILITY) {
        return Json(Option::<factory_protocol::project_knowledge::Grant>::None).into_response();
    }
    let registration = guard.entries[&runner].registration;
    drop(guard);
    let store = app.store.clone();
    db_call(RequestId::new(), move || {
        store.issue_knowledge_grant(runner, Some(registration), command)
    })
    .await
}

pub(super) async fn lookup(
    State(app): State<App>,
    Path((runner, command)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<Lookup>,
) -> Response {
    let Some(token) = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
    else {
        return error(
            StatusCode::UNAUTHORIZED,
            ErrorCode::Unauthorized,
            "Project knowledge grant required",
        );
    };
    let guard = app.registry.read().await;
    let registration = if runner == store::factory_merger::actor() {
        None
    } else {
        let Some(entry) = guard
            .entries
            .get(&runner)
            .filter(|entry| entry.connection() != ConnectionState::Unreachable)
        else {
            return error(
                StatusCode::NOT_FOUND,
                ErrorCode::NotFound,
                "Project knowledge not available for this session",
            );
        };
        Some(entry.registration)
    };
    let store = app.store.clone();
    drop(guard);
    db_call(RequestId::new(), move || {
        store.lookup_agent_knowledge(runner, registration, command, &token, body)
    })
    .await
}
