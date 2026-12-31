use super::*;
use factory_protocol::input_purges::*;

pub(super) async fn agent_sessions(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::Extension(principal): axum::Extension<Principal>,
    Query(wait): Query<crate::runner_queue::Wait>,
) -> Response {
    let waiting = wait.wait_seconds > 0;
    crate::runner_queue::receive(
        &app,
        runner,
        &headers,
        principal,
        wait,
        "session",
        move |store| {
            let before = crate::unix_ms();
            let job = store.next_project_agent_session_deletion(runner)?;
            let due = if waiting && job.is_none() {
                store.agent_session_deletion_deadline(runner, before)?
            } else {
                None
            };
            Ok((job, due))
        },
        Option::is_some,
    )
    .await
}

pub(super) async fn agent_session_report(
    State(app): State<App>,
    Path((runner, root)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<factory_protocol::project_agents::DeletionReport>, JsonRejection>,
) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid agent-session deletion report");
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || {
        store.report_project_agent_session_deletion(runner, root, body)
    })
    .await
}

pub(super) async fn status(State(app): State<App>, Path(ticket): Path<TicketId>) -> Response {
    db_call(RequestId::new(), move || {
        app.store.input_purge_status(ticket)
    })
    .await
}

pub(super) async fn scope(
    State(app): State<App>,
    Path(ticket): Path<TicketId>,
    body: Result<Json<ConfirmInputPurgeScope>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid purge scope confirmation");
    };
    db_call(body.request_id, move || {
        app.store.confirm_input_purge_scope(ticket, body)
    })
    .await
}

pub(super) async fn pending(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::Extension(principal): axum::Extension<Principal>,
    Query(wait): Query<crate::runner_queue::Wait>,
) -> Response {
    let waiting = wait.wait_seconds > 0;
    crate::runner_queue::receive(
        &app,
        runner,
        &headers,
        principal,
        wait,
        "input-purge",
        move |store| {
            let before = crate::unix_ms();
            let jobs = store.pending_input_purges(runner)?;
            let due = if waiting && jobs.is_empty() {
                store.input_purge_deadline(runner, before)?
            } else {
                None
            };
            Ok((jobs, due))
        },
        |jobs| !jobs.is_empty(),
    )
    .await
}

pub(super) async fn report(
    State(app): State<App>,
    Path((runner, request)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    body: Result<Json<InputPurgeReport>, JsonRejection>,
) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid input purge report");
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(request, move || {
        store.report_input_purge(runner, request, body)
    })
    .await
}
