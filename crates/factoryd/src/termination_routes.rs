use super::*;
pub(super) async fn worktree_cleanup(State(app): State<App>, Path(runner): Path<RunnerId>,
    headers: HeaderMap, Json(check): Json<factory_protocol::worktree_cleanup::Check>) -> Response {
    if let Err(error)=work_routes::runner_access(&app,runner,&headers).await {return *error;}
    match check {
        factory_protocol::worktree_cleanup::Check::One(candidate)=>
            db_call(RequestId::new(),move ||app.store.worktree_cleanup_allowed(runner,&candidate)).await,
        factory_protocol::worktree_cleanup::Check::Many(candidates)=>
            db_call(RequestId::new(),move ||app.store.worktree_cleanups_allowed(runner,&candidates)).await,
    }
}

pub(super) async fn input_cleanup(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<QueryEpoch>,
) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.input_cleanup_allowed(runner, id, query.epoch)).await
}

pub(super) async fn pending(
    axum::Extension(principal):axum::Extension<Principal>,
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    Query(wait):Query<crate::runner_queue::Wait>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == RUNTIME_TERMINATION_CAPABILITY)
    {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Runner lacks runtime termination capability",
        );
    }
    drop(guard);
    crate::runner_queue::receive(&app,runner,&headers,principal,wait,"runtime",
        move |store|Ok((store.terminal_cleanup_commands(runner)?,None)),
        |commands:&Vec<RunnerCommand>|!commands.is_empty()).await
}
pub(super) async fn bind(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<RuntimeBinding>, JsonRejection>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == RUNTIME_TERMINATION_CAPABILITY)
    {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Runner lacks runtime termination capability",
        );
    }
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid runtime binding",
        );
    };
    let store = app.store.clone();
    drop(guard);
    db_call(RequestId::new(), move || {
        store.report_runtime_binding(runner, id, body)
    })
    .await
}
pub(super) async fn read(State(app): State<App>, Path(id): Path<CommandId>) -> Response {
    db_call(RequestId::new(), move || app.store.termination(id)).await
}
pub(super) async fn create(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    body: Result<Json<RequestTermination>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid runtime termination request",
        );
    };
    db_call(body.request_id, move || {
        app.store.request_termination(id, body)
    })
    .await
}
#[derive(serde::Deserialize)]
pub(super) struct QueryEpoch {
    epoch: u64,
}
pub(super) async fn runner_read(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<QueryEpoch>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == RUNTIME_TERMINATION_CAPABILITY)
    {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Runner lacks runtime termination capability",
        );
    }
    let store = app.store.clone();
    drop(guard);
    db_call(RequestId::new(), move || {
        store.runner_termination(runner, id, query.epoch)
    })
    .await
}
pub(super) async fn report(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<ReportTermination>, JsonRejection>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == RUNTIME_TERMINATION_CAPABILITY)
    {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Runner lacks runtime termination capability",
        );
    }
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid removal report",
        );
    };
    let store = app.store.clone();
    drop(guard);
    db_call(RequestId::new(), move || {
        store.report_termination(runner, id, body)
    })
    .await
}
