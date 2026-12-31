use super::*;
mod runner;
use runner::CommandSupport;
pub(super) use runner::{
    current_runner_registration, require_runner_capability, runner_access, runner_db_call,
};

pub(super) async fn poll_prompt_delivery(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<PromptDeliveryPoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid prompt delivery poll");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.poll_prompt_delivery(runner, id, body),
    )
    .await
}

pub(super) async fn settle_waiting_turn(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<SessionPromptQueuePoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid waiting turn poll");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.settle_waiting_turn(runner, id, body),
    )
    .await
}

pub(super) async fn pending_session_interrupts(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::Extension(principal): axum::Extension<Principal>,
) -> Response {
    let streaming = crate::runner_queue::streaming(&headers, 20);
    if streaming {
        return crate::runner_queue::stream(receive_session_interrupts(
            app, runner, headers, principal, true,
        ));
    }
    match receive_session_interrupts(app, runner, headers, principal, false).await {
        Ok(ids) => Json(ids).into_response(),
        Err(response) => response,
    }
}

fn interrupt_snapshot(
    cached: &crate::work_wakeup::RevisionRead<Vec<CommandId>>,
    revision: u64,
    active: bool,
    read: impl FnOnce() -> Result<Vec<CommandId>, StoreError>,
) -> Result<Vec<CommandId>, StoreError> {
    if !active {
        return Err(StoreError::Forbidden("Runner credential revoked"));
    }
    cached.read(revision, read)
}

async fn receive_session_interrupts(
    app: App,
    runner: RunnerId,
    headers: HeaderMap,
    principal: Principal,
    streaming: bool,
) -> Result<Vec<CommandId>, Response> {
    let channel = app.store.session_interrupt_wakeup(runner);
    let cached = std::sync::Arc::new(crate::work_wakeup::RevisionRead::<Vec<CommandId>>::default());
    let access = app.store.0.work_wakeups.background("auth");
    crate::work_wakeup::receive_with_events(
        &channel,
        streaming.then_some(access.as_ref()),
        tokio::time::Instant::now()
            + std::time::Duration::from_secs(if streaming { 3600 } else { 20 }),
        || async {
            if app.stopping.load(std::sync::atomic::Ordering::Acquire) {
                return Err(error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    ErrorCode::Internal,
                    "Server stopping",
                ));
            }
            let guard = match runner_access(&app, runner, &headers).await {
                Ok(g) => g,
                Err(e) => return Err(*e),
            };
            let store = app.store.clone();
            let identity = principal.clone();
            let revision = store.session_interrupt_revision(runner);
            let cached = cached.clone();
            drop(guard);
            db_read(move || {
                interrupt_snapshot(&cached, revision, identity.active(&store), || {
                    store.pending_session_interrupts(runner)
                })
            })
            .await
        },
        |ids, _| !ids.is_empty(),
    )
    .await
}

pub(super) async fn poll_session_interrupt(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<SessionInterruptPoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid session interrupt poll");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.poll_session_interrupt(runner, id, body),
    )
    .await
}

pub(super) async fn poll_session_selection(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<factory_protocol::directs::SessionSelectionPoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid session selection poll");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.poll_session_selection(runner, id, body),
    )
    .await
}

pub(super) async fn poll_session_prompt_queue(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<SessionPromptQueuePoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid prompt queue poll");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.poll_session_prompt_queue(runner, id, body),
    )
    .await
}

pub(super) async fn poll_session_prompt_steering(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<SessionPromptSteeringPoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid prompt steering poll");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.poll_session_prompt_steering(runner, id, body),
    )
    .await
}

pub(super) async fn command_excerpt(State(app): State<App>, Path(id): Path<CommandId>) -> Response {
    db_call(RequestId::new(), move || app.store.excerpt(id)).await
}
pub(super) async fn report_excerpt(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<ReportExcerpt>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid session excerpt");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.report_excerpt(runner, id, body),
    )
    .await
}

pub(super) async fn set_control(
    State(app): State<App>,
    Path(id): Path<StreamId>,
    body: Result<Json<SetControl>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid stream control");
    };
    db_call(body.request_id, move || app.store.set_control(id, body)).await
}
pub(super) async fn retry_control(
    State(app): State<App>,
    Path(id): Path<StreamId>,
    body: Result<Json<RetryControl>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid control recovery request");
    };
    db_call(body.request_id, move || app.store.retry_control(id, body)).await
}
#[derive(serde::Deserialize)]
pub(super) struct ControlQuery {
    epoch: u64,
}
pub(super) async fn runner_control(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<ControlQuery>,
) -> Response {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let freezer = guard.entries[&runner].supports(CONTAINER_FREEZE_CAPABILITY);
    drop(guard);
    let store = app.store.clone();
    db_call(RequestId::new(), move || {
        let control = store.runner_control(runner, id, query.epoch)?;
        if !freezer && control.as_ref().is_some_and(|c| c.proof.is_some()) {
            return Err(store::StoreError::WorkConflict);
        }
        Ok(control)
    })
    .await
}
pub(super) async fn report_control(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<ReportControl>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid control report");
    };
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if (body.proof.is_some()
        || matches!(
            body.state,
            PauseState::Frozen | PauseState::ResumeRequested | PauseState::Released
        ))
        && !guard.entries[&runner].supports(CONTAINER_FREEZE_CAPABILITY)
    {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Runner lacks container freezer capability",
        );
    }
    let store = app.store.clone();
    drop(guard);
    db_call(RequestId::new(), move || {
        store.report_control(runner, id, body)
    })
    .await
}

pub(super) async fn answer_question(
    State(app): State<App>,
    Path(id): Path<QuestionId>,
    body: Result<Json<AnswerQuestionWithImages>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid answer JSON");
    };
    let runners = if body.images.is_empty() {
        Vec::new()
    } else {
        app.registry
            .read()
            .await
            .entries
            .iter()
            .filter(|(_, entry)| entry.supports(QUESTION_ANSWER_IMAGES_CAPABILITY))
            .map(|(id, _)| *id)
            .collect()
    };
    db_call(body.request_id, move || {
        app.store.answer_question_with_images(id, body, &runners)
    })
    .await
}
pub(super) async fn retry_form_answer(
    State(app): State<App>,
    Path(id): Path<QuestionId>,
    body: Result<Json<RetryFormAnswer>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid form delivery retry");
    };
    db_call(body.request_id, move || {
        app.store.retry_form_answer(id, body)
    })
    .await
}

pub(super) async fn sync_questions(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<QuestionSnapshot>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid questions JSON");
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let supports_images = _guard
        .entries
        .get(&runner)
        .is_some_and(|entry| entry.supports(QUESTION_ANSWER_IMAGES_CAPABILITY));
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || {
        store.sync_runner_questions(runner, id, body, supports_images)
    })
    .await
}
pub(super) async fn answer_delivery(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, QuestionId)>,
    headers: HeaderMap,
    body: Result<Json<AnswerDelivery>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid delivery JSON");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        body.request_id,
        move || app.store.answer_delivery(runner, id, body),
    )
    .await
}

pub(super) async fn update_profile(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<UpdateProfile>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid profile JSON");
    };
    db_call(body.request_id, move || app.store.update_profile(id, body)).await
}
pub(super) async fn observe_agent(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<ObserveAgentReport>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid observation JSON");
    };
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    let location = guard.entries[&runner].input.location;
    drop(guard);
    db_call(RequestId::new(), move || {
        if location == RunnerLocation::Server
            && body.progress.phase == AgentPhase::Starting
            && factory_protocol::directs::startup_step(Some(&body.progress)).is_none()
            && !runner_can_use_model(location, &store.command_payload(id)?)
        {
            return Err(StoreError::Invalid(
                "Claude Agent benötigt einen lokalen Runner.",
            ));
        }
        store.observe_agent_report(runner, id, body)
    })
    .await
}

pub(super) async fn create_stream(
    State(app): State<App>,
    body: Result<Json<CreateStream>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid stream JSON");
    };
    db_call(body.request_id, move || app.store.create_stream(body)).await
}
pub(super) async fn enqueue(
    State(app): State<App>,
    Path(id): Path<StreamId>,
    body: Result<Json<EnqueueCommand>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid command JSON");
    };
    db_call(body.request_id, move || app.store.enqueue(id, body)).await
}
mod receive;
pub(super) use receive::pending_commands;

pub(super) async fn ack_command(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<AckCommand>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid command acknowledgement");
    };
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    let entry = &guard.entries[&runner];
    if !entry
        .input
        .capabilities
        .iter()
        .any(|c| factory_core::supports_intent_state_capability(c))
    {
        return error(StatusCode::CONFLICT,ErrorCode::WorkConflict,
            "Runner aktualisieren: Dieser Server benötigt typisierte Intent-Zustände mit Abnahme. Der Auftrag bleibt erhalten und wurde nicht gestartet.");
    }
    let support = CommandSupport::from(entry);
    let reviews = entry.supports(REVIEW_CAPABILITY);
    let images = entry.supports(TASK_IMAGES_CAPABILITY);
    let automatic_checkpoint = entry.supports(AUTOMATIC_CHECKPOINT_CAPABILITY);
    let checkout_repair =
        entry.supports(factory_protocol::project_sync::CHECKOUT_REPAIR_CAPABILITY);
    drop(guard);
    db_call(body.request_id, move || {
        store.require_direct_support(runner, id, body.ownership_epoch, support.directs)?;
        store.require_merger_support(
            runner,
            id,
            body.ownership_epoch,
            support.merger,
            support.merger_recovery,
            checkout_repair,
        )?;
        store.require_intent_recovery_support(
            runner,
            id,
            body.ownership_epoch,
            support.intent_recovery,
        )?;
        store.require_reviewed_publication_support(
            runner,
            id,
            body.ownership_epoch,
            support.reviewed_publication,
        )?;
        store.require_context_planning_support(
            runner,
            id,
            body.ownership_epoch,
            support.context_planning,
        )?;
        store.require_image_support(runner, id, body.ownership_epoch, images)?;
        store.require_file_support(runner, id, body.ownership_epoch, support.files)?;
        store.require_repo_skill_support(runner, id, body.ownership_epoch, support.repo_skills)?;
        store.require_factory_skill_support(
            runner,
            id,
            body.ownership_epoch,
            support.factory_skills,
        )?;
        store.require_setup_support(runner, id, body.ownership_epoch, support.setup)?;
        store.require_review_support(runner, id, body.ownership_epoch, reviews)?;
        store.require_target_git_support(runner, id, body.ownership_epoch, support.target_git)?;
        store.acknowledge_checked(runner, id, body, |tx, payload| {
            if !runner_can_use_model(support.location, payload) {
                return Err(StoreError::Invalid(
                    "Claude Agent benötigt einen lokalen Runner.",
                ));
            }
            if !support.allows_merger_source(payload) {
                return Err(StoreError::WorkConflict);
            }
            Store::require_checkpoint_support_for(
                tx,
                payload,
                support.checkpoints,
                automatic_checkpoint,
            )?;
            if !support.lifecycle && payload.requires_session_lifecycle() {
                return Err(StoreError::WorkConflict);
            }
            Ok(())
        })
    })
    .await
}
fn runner_can_use_model(location: RunnerLocation, command: &RunnerCommand) -> bool {
    location == RunnerLocation::Local
        || command.agent_spec.as_ref().is_none_or(|spec| {
            spec.profile.provider_id != factory_protocol::models::CLAUDE_AGENT_ACCESS
        })
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/work_routes/support/claude_agent_commands_are_not_delivered_to_server_runners.rs"
));

pub(super) async fn command_result(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<CommandResult>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid command result");
    };
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        body.request_id,
        move || app.store.complete(runner, id, body),
    )
    .await
}

pub(super) async fn pending_publication_recoveries(
    axum::Extension(principal): axum::Extension<Principal>,
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    Query(wait): Query<crate::runner_queue::Wait>,
) -> Response {
    crate::runner_queue::receive(
        &app,
        runner,
        &headers,
        principal,
        wait,
        "publication",
        move |store| Ok((store.pending_publication_recoveries(runner)?, None)),
        |ids: &Vec<CommandId>| !ids.is_empty(),
    )
    .await
}

pub(super) async fn publication_recovery(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<PublicationRecoveryClaim>,
) -> Response {
    runner_db_call(&app.registry, runner, &headers, body.grant_id, move || {
        app.store
            .claim_publication_recovery(runner, id, body.grant_id)
    })
    .await
}

pub(super) async fn pending_review_snapshot_recoveries(
    axum::Extension(principal): axum::Extension<Principal>,
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    Query(wait): Query<crate::runner_queue::Wait>,
) -> Response {
    crate::runner_queue::receive(
        &app,
        runner,
        &headers,
        principal,
        wait,
        "snapshot",
        move |store| Ok((store.pending_review_snapshot_recoveries(runner)?, None)),
        |ids: &Vec<CommandId>| !ids.is_empty(),
    )
    .await
}

pub(super) async fn claim_review_snapshot_recovery(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<PublicationRecoveryClaim>,
) -> Response {
    runner_db_call(&app.registry, runner, &headers, body.grant_id, move || {
        app.store
            .claim_review_snapshot_recovery(runner, id, body.grant_id)
    })
    .await
}

pub(super) async fn report_recovered_review_snapshot(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<ReportRecoveredReviewSnapshot>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        body.request_id,
        move || app.store.report_recovered_review_snapshot(runner, id, body),
    )
    .await
}

pub(super) async fn pending_draft_reset(
    axum::Extension(principal): axum::Extension<Principal>,
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    Query(wait): Query<crate::runner_queue::Wait>,
) -> Response {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner].supports(DRAFT_RESET_CAPABILITY) {
        return Json(Option::<DraftReset>::None).into_response();
    }
    let mergers = guard.entries[&runner].supports(MERGER_DRAFT_RESET_CAPABILITY);
    drop(guard);
    crate::runner_queue::receive(
        &app,
        runner,
        &headers,
        principal,
        wait,
        "draft",
        move |store| {
            Ok((
                store
                    .pending_draft_reset(runner)?
                    .filter(|reset| mergers || reset.merger_commands.is_empty()),
                None,
            ))
        },
        Option::is_some,
    )
    .await
}

pub(super) async fn confirm_draft_reset(
    State(app): State<App>,
    Path((runner, request)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
) -> Response {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner].supports(DRAFT_RESET_CAPABILITY) {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Runner does not support draft reset",
        );
    }
    let mergers = guard.entries[&runner].supports(MERGER_DRAFT_RESET_CAPABILITY);
    drop(guard);
    let store = app.store.clone();
    db_call(request, move || {
        store
            .confirm_draft_reset_with_mergers(runner, request, mergers)
            .map(|_| ())
    })
    .await
}

pub(super) async fn release_publication_recovery(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<factory_protocol::PublicationRecoveryRelease>,
) -> Response {
    runner_db_call(&app.registry, runner, &headers, body.grant_id, move || {
        app.store.release_failed_publication_recovery(
            runner,
            id,
            body.grant_id,
            body.error.as_deref(),
        )
    })
    .await
}

pub(super) async fn report_recovered_publication(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<ReportRecoveredPublication>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        body.request_id,
        move || app.store.report_recovered_publication(runner, id, body),
    )
    .await
}
