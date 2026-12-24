use super::*;
use factory_protocol::input_purges::*;

pub(super) async fn agent_sessions(State(app): State<App>, Path(runner): Path<RunnerId>, headers: HeaderMap) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(guard) => guard, Err(error) => return *error,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.next_project_agent_session_deletion(runner)).await
}

pub(super) async fn agent_session_report(
    State(app): State<App>, Path((runner, root)): Path<(RunnerId, CommandId)>, headers: HeaderMap,
    body: Result<Json<factory_protocol::project_agents::DeletionReport>, JsonRejection>,
) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(guard) => guard, Err(error) => return *error,
    };
    let Ok(Json(body)) = body else { return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid agent-session deletion report"); };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.report_project_agent_session_deletion(runner, root, body)).await
}

pub(super) async fn status(State(app): State<App>, Path(ticket): Path<TicketId>) -> Response {
    db_call(RequestId::new(), move || app.store.input_purge_status(ticket)).await
}

pub(super) async fn scope(
    State(app): State<App>, Path(ticket): Path<TicketId>,
    body: Result<Json<ConfirmInputPurgeScope>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid purge scope confirmation");
    };
    db_call(body.request_id, move || app.store.confirm_input_purge_scope(ticket, body)).await
}

pub(super) async fn pending(State(app): State<App>, Path(runner): Path<RunnerId>, headers: HeaderMap) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(guard) => guard, Err(error) => return *error,
    };
    let store = app.store.clone();
    // Polls are read-only: do not make a runner wait for unrelated deletion work.
    drop(_guard);
    db_call(RequestId::new(), move || store.pending_input_purges(runner)).await
}

pub(super) async fn report(
    State(app): State<App>, Path((runner, request)): Path<(RunnerId, RequestId)>, headers: HeaderMap,
    body: Result<Json<InputPurgeReport>, JsonRejection>,
) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(guard) => guard, Err(error) => return *error,
    };
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid input purge report");
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(request, move || store.report_input_purge(runner, request, body)).await
}
