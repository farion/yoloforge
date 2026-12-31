use super::*;
#[derive(serde::Deserialize)]
pub(super) struct InputQuery {
    pub before: Option<u64>,
}
pub(super) async fn submit_intent_input(
    State(app): State<App>,
    Path(id): Path<TicketId>,
    body: Result<Json<factory_protocol::intent_history::SubmitInput>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid Intent input",
        );
    };
    let supported = intent_input_runners(&app).await;
    db_call(body.request_id, move || {
        app.store.submit_intent_input(id, body, &supported)
    })
    .await
}

pub(super) async fn intent_input_runners(app: &App) -> Vec<RunnerId> {
    app.registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, r)| {
            r.supports(SESSION_PROMPT_QUEUE_CAPABILITY)
                && r.supports(SESSION_PROMPT_DELIVERY_CAPABILITY)
        })
        .map(|(id, _)| *id)
        .collect()
}

pub(super) async fn intent_inputs(
    State(app): State<App>,
    Path(id): Path<TicketId>,
    Query(query): Query<InputQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.intent_inputs(id, query.before)
    })
    .await
}
pub(super) async fn set_discussion(
    State(app): State<App>,
    Path(id): Path<TicketId>,
    body: Result<Json<SetDiscussion>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid discussion action",
        );
    };
    db_call(body.request_id, move || app.store.set_discussion(id, body)).await
}
pub(super) async fn reopen_discussion_with_prompt(
    State(app): State<App>,
    Path(id): Path<TicketId>,
    body: Result<Json<PromptSession>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid discussion prompt",
        );
    };
    db_call(body.request_id, move || {
        app.store.reopen_discussion_with_prompt(id, body)
    })
    .await
}
pub(super) async fn restart_implementation_with_prompt(
    State(app): State<App>,
    Path(id): Path<TicketId>,
    body: Result<Json<PromptSession>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid implementation prompt",
        );
    };
    db_call(body.request_id, move || {
        app.store.restart_implementation_with_prompt(id, body)
    })
    .await
}
pub(super) async fn set_session_manual(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    body: Result<Json<SetSessionManual>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid session handoff",
        );
    };
    db_call(body.request_id, move || {
        app.store.set_session_manual(root, body)
    })
    .await
}

pub(super) async fn manual_prompt(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    body: Result<Json<PromptSession>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid manual prompt",
        );
    };
    db_call(body.request_id, move || {
        app.store.prompt_manual_session_receipt(root, body)
    })
    .await
}

pub(super) async fn queue_session_prompt(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    body: Result<Json<QueueSessionPrompt>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid session prompt",
        );
    };
    let runners: Vec<_> = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, runner)| runner.supports(SESSION_PROMPT_QUEUE_CAPABILITY))
        .map(|(id, _)| *id)
        .collect();
    let QueueSessionPrompt {
        request_id,
        prompt,
        images,
        files,
        allow_continuation,
        delivery,
    } = body;
    let body = PromptSession {
        request_id,
        prompt,
        images,
        files,
    };
    let delivery_runners: Vec<_> = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, runner)| runner.supports(SESSION_PROMPT_DELIVERY_CAPABILITY))
        .map(|(id, _)| *id)
        .collect();
    db_call(request_id, move || {
        app.store.admit_session_prompt_with_delivery(
            root,
            body,
            &runners,
            allow_continuation,
            delivery,
            &delivery_runners,
        )
    })
    .await
}

pub(super) async fn idle_manual_session_prompt(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    body: Result<Json<PromptSession>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid idle session prompt",
        );
    };
    db_call(body.request_id, move || {
        app.store
            .prompt_manual_session_receipt_when_idle(root, body, true)
    })
    .await
}

pub(super) async fn change_prompt_delivery(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    body: Result<Json<ChangePromptDelivery>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid prompt delivery action",
        );
    };
    let runners: Vec<_> = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, runner)| runner.supports(SESSION_PROMPT_DELIVERY_CAPABILITY))
        .map(|(id, _)| *id)
        .collect();
    db_call(body.request_id, move || {
        app.store.change_prompt_delivery(root, body, &runners)
    })
    .await
}

pub(super) async fn interrupt_session(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    body: Result<Json<InterruptSession>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid session interrupt request",
        );
    };
    db_call(body.request_id, move || {
        app.store.interrupt_session(root, body)
    })
    .await
}

pub(super) async fn steer_session_prompt(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    body: Result<Json<SteerSessionPrompt>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid prompt steering request",
        );
    };
    let runners: Vec<_> = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, runner)| runner.supports(SESSION_PROMPT_STEERING_CAPABILITY))
        .map(|(id, _)| *id)
        .collect();
    let delivery_runners: Vec<_> = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, runner)| runner.supports(SESSION_PROMPT_DELIVERY_CAPABILITY))
        .map(|(id, _)| *id)
        .collect();
    db_call(body.request_id, move || {
        app.store
            .steer_session_prompt_with_delivery(root, body, &runners, &delivery_runners)
    })
    .await
}
pub(super) async fn prompt_session(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    body: Result<Json<PromptSession>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid session prompt",
        );
    };
    db_call(body.request_id, move || {
        app.store.prompt_session(root, body)
    })
    .await
}

pub(super) async fn delete_project(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<DeleteProject>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid project deletion",
        );
    };
    db_call(body.request_id, move || app.store.delete_project(id, body)).await
}
pub(super) async fn submit_task(
    State(app): State<App>,
    body: Result<Json<SubmitTask>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid task submission",
        );
    };
    db_call(b.task.request_id, move || app.store.submit_task(b)).await
}
pub(super) async fn hosted(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    body: Result<Json<ReportHostedReview>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid hosted review receipt",
        );
    };
    db_call(body.request_id, move || {
        app.store.report_hosted_review(id, body)
    })
    .await
}
pub(super) async fn session_limit(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<SetSessionLimit>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid session limit",
        );
    };
    db_call(b.request_id, move || app.store.set_session_limit(id, b)).await
}
pub(super) async fn pause_project(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<PauseProject>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid project pause",
        );
    };
    db_call(b.request_id, move || app.store.pause_project(id, b)).await
}
pub(super) async fn setup(
    State(app): State<App>,
    body: Result<Json<SetupProject>, JsonRejection>,
) -> Response {
    let Ok(Json(b)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid project setup",
        );
    };
    db_call(b.request_id, move || app.store.setup_project(b)).await
}
