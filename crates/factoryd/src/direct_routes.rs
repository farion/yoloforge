use super::*;

pub(super) async fn pending_discard(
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
        "direct",
        move |store| {
            let before = crate::unix_ms();
            let job = store.pending_direct_discard(runner)?;
            let due = if waiting && job.is_none() {
                store.direct_discard_deadline(runner, before)?
            } else {
                None
            };
            Ok((job, due))
        },
        Option::is_some,
    )
    .await
}

pub(super) async fn confirm_discard(
    State(app): State<App>,
    Path((runner, request)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    Json(complete): Json<bool>,
) -> Response {
    runner_db_call(&app.registry, runner, &headers, request, move || {
        app.store.report_direct_discard(runner, request, complete)
    })
    .await
}
use factory_protocol::directs::*;

pub(super) async fn list(State(app): State<App>, Path(project): Path<ProjectId>) -> Response {
    db_call(RequestId::new(), move || app.store.list_directs(project)).await
}

pub(super) async fn create(
    State(app): State<App>,
    body: Result<Json<CreateDirect>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    db_call(body.request_id, move || app.store.create_direct(body)).await
}

pub(super) async fn delete(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    Json(body): Json<DeleteDirect>,
) -> Response {
    db_call(body.request_id, move || app.store.delete_direct(id, body)).await
}

pub(super) async fn session_options(
    State(app): State<App>,
    Path(root): Path<CommandId>,
) -> Response {
    db_call(RequestId::new(), move || app.store.session_options(root)).await
}

pub(super) async fn set_session_options(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    Json(body): Json<SetSessionOptions>,
) -> Response {
    let runners: Vec<_> = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, runner)| {
            runner.connection() == ConnectionState::Online
                && runner.supports(SESSION_OPTIONS_CAPABILITY)
        })
        .map(|(id, _)| *id)
        .collect();
    db_call(body.request_id, move || {
        app.store
            .set_session_options(root, body, &runners)
            .map(|saved| serde_json::json!({"saved":saved}))
    })
    .await
}

pub(super) async fn prompt(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    body: Result<Json<PromptDirect>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    let registry = app.registry.read().await;
    let supported = body.selection.as_ref().is_none_or(|selection| {
        registry
            .entries
            .get(&selection.runner_id)
            .is_some_and(|runner| runner.supports(CAPABILITY))
    });
    drop(registry);
    db_call(body.request_id, move || {
        app.store
            .prompt_direct_with_runner_support(id, body, supported)
    })
    .await
}

pub(super) async fn idle_prompt(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    body: Result<Json<PromptDirect>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    let registry = app.registry.read().await;
    let supported = body.selection.as_ref().is_none_or(|selection| {
        registry
            .entries
            .get(&selection.runner_id)
            .is_some_and(|runner| runner.supports(CAPABILITY))
    });
    drop(registry);
    db_call(body.request_id, move || {
        app.store.prompt_direct_when_idle(id, body, supported, true)
    })
    .await
}

pub(super) async fn archive(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    body: Result<Json<SetDirectArchived>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    db_call(body.request_id, move || {
        app.store.set_direct_archived(id, body)
    })
    .await
}

pub(super) async fn defer_release(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    Json(body): Json<DeferDirectRelease>,
) -> Response {
    db_call(body.request_id, move || {
        app.store.defer_direct_release(id, body)
    })
    .await
}

pub(super) async fn preview(State(app): State<App>, Path(id): Path<CommandId>) -> Response {
    db_call(RequestId::new(), move || {
        app.store.direct_finish_preview(id)
    })
    .await
}

pub(super) async fn finish(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    Json(body): Json<FinishDirect>,
) -> Response {
    db_call(body.request_id, move || app.store.finish_direct(id, body)).await
}

pub(super) async fn convert(
    State(app): State<App>,
    Path((id, source, mode)): Path<(CommandId, String, String)>,
    Json(body): Json<factory_protocol::models::SubmitTaskWithModel>,
) -> Response {
    let source = if source == "none" {
        None
    } else if let Ok(source) = source.parse() {
        Some(source)
    } else {
        return invalid();
    };
    let with_changes = match mode.as_str() {
        "with-changes" => true,
        "without-changes" => false,
        _ => return invalid(),
    };
    db_call(body.submission.task.request_id, move || {
        app.store
            .submit_direct_conversion(id, source, with_changes, body)
    })
    .await
}

pub(super) async fn result_intent(State(app): State<App>, Path(id): Path<CommandId>) -> Response {
    db_call(RequestId::new(), move || {
        app.store
            .direct_result_intent(id)
            .map(|ticket_id| serde_json::json!({"ticket_id":ticket_id}))
    })
    .await
}

fn invalid() -> Response {
    error(
        StatusCode::BAD_REQUEST,
        ErrorCode::InvalidRequest,
        "Invalid chat request",
    )
}
