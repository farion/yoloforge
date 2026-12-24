use super::*;

pub(super) async fn poll_prompt_delivery(
    State(app): State<App>, Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap, body: Result<Json<PromptDeliveryPoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid prompt delivery poll");
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.poll_prompt_delivery(runner, id, body)).await
}

pub(super) async fn settle_waiting_turn(
    State(app): State<App>, Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap, body: Result<Json<SessionPromptQueuePoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid waiting turn poll");
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.settle_waiting_turn(runner, id, body)).await
}

pub(super) async fn pending_session_interrupts(
    State(app): State<App>, Path(runner): Path<RunnerId>, headers: HeaderMap,
) -> Response {
    let channel = app.store.session_interrupt_wakeup(runner);
    let result = crate::work_wakeup::receive(&channel,
        tokio::time::Instant::now()+std::time::Duration::from_secs(20), || async {
            let guard = match runner_access(&app,runner,&headers).await { Ok(g)=>g,Err(e)=>return Err(*e) };
            let store = app.store.clone();
            drop(guard);
            let result = tokio::task::spawn_blocking(move ||store.pending_session_interrupts(runner)).await;
            match result {
                Ok(Ok(ids))=>Ok(ids),
                Ok(Err(error))=>Err(db_error(error,RequestId::new())),
                Err(_)=>Err(db_error(StoreError::Internal,RequestId::new())),
            }
        }, |ids,_|!ids.is_empty()).await;
    match result { Ok(ids)=>Json(ids).into_response(),Err(response)=>response }
}

pub(super) async fn poll_session_interrupt(
    State(app): State<App>, Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap, body: Result<Json<SessionInterruptPoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid session interrupt poll");
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.poll_session_interrupt(runner, id, body)).await
}

pub(super) async fn poll_session_prompt_queue(
    State(app): State<App>, Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap, body: Result<Json<SessionPromptQueuePoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid prompt queue poll");
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.poll_session_prompt_queue(runner, id, body)).await
}

pub(super) async fn poll_session_prompt_steering(
    State(app): State<App>, Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap, body: Result<Json<SessionPromptSteeringPoll>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid prompt steering poll");
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.poll_session_prompt_steering(runner, id, body)).await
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
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid session excerpt",
        );
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || {
        store.report_excerpt(runner, id, body)
    })
    .await
}

pub(super) async fn set_control(
    State(app): State<App>,
    Path(id): Path<StreamId>,
    body: Result<Json<SetControl>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid stream control",
        );
    };
    db_call(body.request_id, move || app.store.set_control(id, body)).await
}
pub(super) async fn retry_control(
    State(app): State<App>,
    Path(id): Path<StreamId>,
    body: Result<Json<RetryControl>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid control recovery request",
        );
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
    let freezer = guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == CONTAINER_FREEZE_CAPABILITY);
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
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid control report",
        );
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
        && !guard.entries[&runner]
            .input
            .capabilities
            .iter()
            .any(|c| c == CONTAINER_FREEZE_CAPABILITY)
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
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid answer JSON",
        );
    };
    let runners = if body.images.is_empty() { Vec::new() } else {
        app.registry.read().await.entries.iter().filter(|(_, entry)|
            entry.input.capabilities.iter().any(|c| c == QUESTION_ANSWER_IMAGES_CAPABILITY))
            .map(|(id, _)| *id).collect()
    };
    db_call(body.request_id, move || app.store.answer_question_with_images(id, body, &runners)).await
}
pub(super) async fn retry_form_answer(
    State(app): State<App>,
    Path(id): Path<QuestionId>,
    body: Result<Json<RetryFormAnswer>, JsonRejection>,
) -> Response {
    let Ok(Json(body))=body else {
        return error(StatusCode::BAD_REQUEST,ErrorCode::InvalidRequest,"Invalid form delivery retry");
    };
    db_call(body.request_id,move ||app.store.retry_form_answer(id,body)).await
}

pub(super) async fn sync_questions(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<QuestionSnapshot>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid questions JSON",
        );
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let supports_images = _guard.entries.get(&runner).is_some_and(|entry|
        entry.input.capabilities.iter().any(|c| c == QUESTION_ANSWER_IMAGES_CAPABILITY));
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.sync_runner_questions(runner, id, body, supports_images))
    .await
}
pub(super) async fn answer_delivery(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, QuestionId)>,
    headers: HeaderMap,
    body: Result<Json<AnswerDelivery>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid delivery JSON",
        );
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(body.request_id, move || {
        store.answer_delivery(runner, id, body)
    })
    .await
}

pub(super) async fn update_profile(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<UpdateProfile>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid profile JSON",
        );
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
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid observation JSON",
        );
    };
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    let location = guard.entries[&runner].input.location;
    drop(guard);
    db_call(RequestId::new(), move || {
        if location == RunnerLocation::Server && body.progress.phase == AgentPhase::Starting
            && factory_protocol::directs::startup_step(Some(&body.progress)).is_none()
            && !runner_can_use_model(location, &store.command_payload(id)?) {
            return Err(StoreError::Invalid("Claude Agent benötigt einen lokalen Runner."));
        }
        store.observe_agent_report(runner, id, body)
    })
    .await
}

pub(super) async fn runner_access<'a>(
    app: &'a App,
    id: RunnerId,
    headers: &HeaderMap,
) -> Result<tokio::sync::RwLockReadGuard<'a, Registry>, Box<Response>> {
    let registration = headers
        .get(RUNNER_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<RegistrationId>().ok());
    let guard = app.registry.read().await;
    let Some(entry) = guard.entries.get(&id) else {
        return Err(Box::new(error(
            StatusCode::CONFLICT,
            ErrorCode::RegistrationExpired,
            "Runner must register",
        )));
    };
    if registration != Some(entry.registration) || entry.connection() == ConnectionState::Unreachable {
        return Err(Box::new(error(
            StatusCode::CONFLICT,
            ErrorCode::RegistrationExpired,
            "Current runner registration required",
        )));
    }
    Ok(guard)
}
pub(super) async fn create_stream(
    State(app): State<App>,
    body: Result<Json<CreateStream>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid stream JSON",
        );
    };
    db_call(body.request_id, move || app.store.create_stream(body)).await
}
pub(super) async fn enqueue(
    State(app): State<App>,
    Path(id): Path<StreamId>,
    body: Result<Json<EnqueueCommand>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid command JSON",
        );
    };
    db_call(body.request_id, move || app.store.enqueue(id, body)).await
}
#[derive(serde::Deserialize)]
pub(super) struct PollQuery {
    #[serde(default)]
    wait_seconds: u8,
    #[serde(default)]
    known: String,
}

fn known_commands(raw: &str) -> Option<std::collections::BTreeSet<CommandId>> {
    raw.split(',').filter(|id| !id.is_empty()).map(str::parse::<CommandId>)
        .collect::<Result<_, _>>().ok()
}

#[test]
fn stateless_runner_can_return_its_complete_active_inbox_as_known_commands() {
    for count in [0,16,17,64,256] {
        let ids=(0..count).map(|_|CommandId::new().to_string()).collect::<Vec<_>>();
        assert_eq!(known_commands(&ids.join(",")).unwrap().len(),count);
    }
    let id=CommandId::new();
    assert_eq!(known_commands(&format!("{id},{id}")).unwrap().len(),1);
    assert!(known_commands("invalid-command-id").is_none());
    let source=include_str!("work_routes.rs");
    let handler=source.split("\npub(super) async fn pending_commands(").nth(1).unwrap()
        .split("let deadline").next().unwrap();
    assert!(!handler.contains("known.len()"));
    assert!(handler.contains("query.wait_seconds > 20"));
}

pub(super) async fn pending_commands(
    State(app): State<App>,
    Path(id): Path<RunnerId>,
    axum::Extension(principal): axum::Extension<Principal>,
    Query(query): Query<PollQuery>,
    headers: HeaderMap,
) -> Response {
    let Some(known) = known_commands(&query.known) else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid command IDs");
    };
    if query.wait_seconds > 20 {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Long poll limited to 20 seconds",
        );
    }
    let deadline =
        tokio::time::Instant::now() + std::time::Duration::from_secs(query.wait_seconds as u64);
    let channel = app.store.command_wakeup(id);
    let result = crate::work_wakeup::receive(&channel, deadline, || async {
        if app.stopping.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(error(
                StatusCode::SERVICE_UNAVAILABLE,
                ErrorCode::Internal,
                "Server stopping",
            ));
        }
        let guard = match runner_access(&app, id, &headers).await {
            Ok(g) => g,
            Err(e) => return Err(*e),
        };
        let store = app.store.clone();
        let identity = principal.clone();
        let setup = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == PROJECT_SETUP_CAPABILITY);
        let reviews = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == REVIEW_CAPABILITY);
        let checkpoints = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == CHECKPOINT_CAPABILITY);
        let lifecycle = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == SESSION_LIFECYCLE_CAPABILITY);
        let context_planning = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == CONTEXT_PLANNING_CAPABILITY);
        let files = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == TASK_FILES_CAPABILITY);
        let repo_skills = guard.entries[&id].input.capabilities.iter().any(|c| c == REPO_SKILLS_CAPABILITY);
        let factory_skills = guard.entries[&id].input.capabilities.iter().any(|c| c == skills::FACTORY_SKILLS_CAPABILITY);
        let target_git = guard.entries[&id].input.capabilities.iter().any(|c| c == TARGET_GIT_CAPABILITY);
        let directs = guard.entries[&id].input.capabilities.iter().any(|c| c == factory_protocol::directs::CAPABILITY);
        let merger = guard.entries[&id].input.capabilities.iter().any(|c| c == MERGER_CAPABILITY);
        let merger_recovery = guard.entries[&id].input.capabilities.iter().any(|c| c == MERGER_RECOVERY_CAPABILITY);
        let reviewed_merger_supported = guard.entries[&id].input.capabilities.iter().any(|c| c == REVIEWED_MERGER_CAPABILITY);
        let intent_recovery = guard.entries[&id].input.capabilities.iter().any(|c| c == INTENT_RECOVERY_CAPABILITY);
        let reviewed_publication = guard.entries[&id].input.capabilities.iter().any(|c| c == REVIEWED_PUBLICATION_CAPABILITY);
        let location = guard.entries[&id].input.location;
        drop(guard);
        let result = tokio::task::spawn_blocking(move || {
            if !identity.active(&store) {
                return Err(StoreError::NotFound);
            }
            store.pending_with_direct_support(id, directs).map(|mut commands| {
                commands.retain(|c| runner_can_use_model(location, c));
                commands.retain(|c| c.agent_spec.as_ref().is_none_or(|s| s.role != APPROVED_PUBLICATION_ROLE)
                    && !matches!(c.kind, CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview));
                commands.retain(|c| merger || c.agent_spec.as_ref().is_none_or(|s| s.role != MERGER_ROLE));
                commands.retain(|c| merger_recovery || !is_merger_recovery(c));
                commands.retain(|c| reviewed_merger_supported
                    || (!reviewed_merger(c) && direct_merge_source(c).is_none()));
                commands.retain(|c| intent_recovery || !is_intent_recovery(c));
                commands.retain(|c| reviewed_publication || !requires_reviewed_publication(c));
                commands
                    .retain(|c| files || c.agent_spec.as_ref().is_none_or(|s| s.files.is_empty()));
                commands.retain(|c| repo_skills || c.agent_spec.as_ref().is_none_or(|s| s.repo_skills.is_none()));
                commands.retain(|c| factory_skills || c.agent_spec.as_ref().is_none_or(|s| s.factory_skills.is_empty()));
                commands.retain(|c| {
                    setup || c.workspace_spec.as_ref().is_none_or(|s| s.setup.is_none())
                });
                commands.retain(|c| lifecycle || !c.requires_session_lifecycle());
                commands.retain(|c| {
                    context_planning
                        || c.agent_spec
                            .as_ref()
                            .is_none_or(|s| s.profile.context_planning.is_none())
                });
                commands.retain(|c| checkpoints || !c.requires_checkpoint());
                commands.retain(|c| target_git || !c.requires_target_git());
                commands.retain(|c| {
                    reviews
                        || !matches!(
                            c.kind,
                            CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview
                        )
                });
                commands
            })
        })
        .await;
        match result {
            Ok(Ok(commands)) => Ok(commands),
            _ => Err(error(
                    StatusCode::UNAUTHORIZED,
                    ErrorCode::Unauthorized,
                    "Runner credential unavailable",
                )),
        }
    }, |commands, woken| commands.iter().any(|command| !known.contains(&command.id))
        || (woken && (!commands.is_empty() || !known.is_empty()))).await;
    match result {
        Ok(commands) => ([
            ("x-factory-command-wakeup", "1".to_owned()),
            ("x-factory-command-revision",app.store.command_work_revision(id).to_string()),
        ], Json(commands)).into_response(),
        Err(response) => response,
    }
}
pub(super) async fn ack_command(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<AckCommand>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid command acknowledgement",
        );
    };
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    let lifecycle = guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == SESSION_LIFECYCLE_CAPABILITY);
    if !guard.entries[&runner].input.capabilities.iter()
        .any(|c|factory_core::supports_intent_state_capability(c)) {
        return error(StatusCode::CONFLICT,ErrorCode::WorkConflict,
            "Runner aktualisieren: Dieser Server benötigt typisierte Intent-Zustände mit Abnahme. Der Auftrag bleibt erhalten und wurde nicht gestartet.");
    }
    let reviews = guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == REVIEW_CAPABILITY);
    let checkpoints = guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == CHECKPOINT_CAPABILITY);
    let setup = guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == PROJECT_SETUP_CAPABILITY);
    let images = guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == TASK_IMAGES_CAPABILITY);
    let context_planning = guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == CONTEXT_PLANNING_CAPABILITY);
    let files = guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == TASK_FILES_CAPABILITY);
    let repo_skills = guard.entries[&runner].input.capabilities.iter().any(|c| c == REPO_SKILLS_CAPABILITY);
    let factory_skills = guard.entries[&runner].input.capabilities.iter().any(|c| c == skills::FACTORY_SKILLS_CAPABILITY);
    let target_git = guard.entries[&runner].input.capabilities.iter().any(|c| c == TARGET_GIT_CAPABILITY);
    let automatic_checkpoint = guard.entries[&runner].input.capabilities.iter()
        .any(|c| c == AUTOMATIC_CHECKPOINT_CAPABILITY);
    let directs = guard.entries[&runner].input.capabilities.iter().any(|c| c == factory_protocol::directs::CAPABILITY);
    let merger = guard.entries[&runner].input.capabilities.iter().any(|c| c == MERGER_CAPABILITY);
    let merger_recovery = guard.entries[&runner].input.capabilities.iter().any(|c| c == MERGER_RECOVERY_CAPABILITY);
    let reviewed_merger_supported = guard.entries[&runner].input.capabilities.iter().any(|c| c == REVIEWED_MERGER_CAPABILITY);
    let intent_recovery = guard.entries[&runner].input.capabilities.iter().any(|c| c == INTENT_RECOVERY_CAPABILITY);
    let reviewed_publication = guard.entries[&runner].input.capabilities.iter().any(|c| c == REVIEWED_PUBLICATION_CAPABILITY);
    let location = guard.entries[&runner].input.location;
    drop(guard);
    db_call(body.request_id, move || {
        store.require_direct_support(runner, id, body.ownership_epoch, directs)?;
        store.require_merger_support(runner, id, body.ownership_epoch, merger, merger_recovery)?;
        let payload = store.command_payload(id)?;
        if !runner_can_use_model(location, &payload) {
            return Err(StoreError::Invalid("Claude Agent benötigt einen lokalen Runner."));
        }
        if !reviewed_merger_supported && (reviewed_merger(&payload) || direct_merge_source(&payload).is_some()) {
            return Err(StoreError::WorkConflict);
        }
        store.require_intent_recovery_support(runner, id, body.ownership_epoch, intent_recovery)?;
        store.require_reviewed_publication_support(runner, id, body.ownership_epoch, reviewed_publication)?;
        store.require_context_planning_support(
            runner,
            id,
            body.ownership_epoch,
            context_planning,
        )?;
        store.require_image_support(runner, id, body.ownership_epoch, images)?;
        store.require_file_support(runner, id, body.ownership_epoch, files)?;
        store.require_repo_skill_support(runner, id, body.ownership_epoch, repo_skills)?;
        store.require_factory_skill_support(runner, id, body.ownership_epoch, factory_skills)?;
        store.require_setup_support(runner, id, body.ownership_epoch, setup)?;
        store.require_checkpoint_support(runner, id, body.ownership_epoch, checkpoints, automatic_checkpoint)?;
        store.require_review_support(runner, id, body.ownership_epoch, reviews)?;
        store.require_target_git_support(runner, id, body.ownership_epoch, target_git)?;
        store.acknowledge_supported(runner, id, body, lifecycle)
    })
    .await
}
fn runner_can_use_model(location: RunnerLocation, command: &RunnerCommand) -> bool {
    location == RunnerLocation::Local || command.agent_spec.as_ref().is_none_or(|spec|
        spec.profile.provider_id != factory_protocol::models::CLAUDE_AGENT_ACCESS)
}

#[test]
fn claude_agent_commands_are_not_delivered_to_server_runners() {
    let mut command = RunnerCommand {
        id: CommandId::new(), intent_key: None, stream_id: StreamId::new(), runner_id: RunnerId::new(),
        ownership_epoch: 1, kind: CommandKind::RunAgent, state: CommandState::Pending,
        result: None, workspace_spec: None, agent_progress: None, created_unix_ms: 1,
        agent_spec: Some(serde_json::from_value(serde_json::json!({
            "role":"reviewer", "prompt":"review", "profile": {
                "toolchain":"", "start_command":"", "test_command":"",
                "provider_id":factory_protocol::models::CLAUDE_AGENT_ACCESS, "model_id":"sonnet"
            }
        })).unwrap()),
    };
    assert!(runner_can_use_model(RunnerLocation::Local, &command));
    assert!(!runner_can_use_model(RunnerLocation::Server, &command));
    command.agent_spec.as_mut().unwrap().profile.provider_id = "factory-anthropic-example".into();
    assert!(runner_can_use_model(RunnerLocation::Server, &command));
}

pub(super) async fn command_result(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<CommandResult>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid command result",
        );
    };
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(body.request_id, move || store.complete(runner, id, body)).await
}

pub(super) async fn pending_publication_recoveries(
    State(app): State<App>, Path(runner): Path<RunnerId>, headers: HeaderMap,
    Query(wait):Query<crate::runner_queue::Wait>,
) -> Response {
    crate::runner_queue::receive(&app,runner,&headers,wait,move |store|
        Ok((store.pending_publication_recoveries(runner)?,None)),
        |ids:&Vec<CommandId>|!ids.is_empty()).await
}

pub(super) async fn publication_recovery(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<PublicationRecoveryClaim>,
) -> Response {
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(body.grant_id, move || store.claim_publication_recovery(runner, id, body.grant_id)).await
}

pub(super) async fn pending_review_snapshot_recoveries(
    State(app): State<App>, Path(runner): Path<RunnerId>, headers: HeaderMap,
    Query(wait):Query<crate::runner_queue::Wait>,
) -> Response {
    crate::runner_queue::receive(&app,runner,&headers,wait,move |store|
        Ok((store.pending_review_snapshot_recoveries(runner)?,None)),
        |ids:&Vec<CommandId>|!ids.is_empty()).await
}

pub(super) async fn claim_review_snapshot_recovery(
    State(app): State<App>, Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap, Json(body): Json<PublicationRecoveryClaim>,
) -> Response {
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(body.grant_id, move || store.claim_review_snapshot_recovery(runner, id, body.grant_id)).await
}

pub(super) async fn report_recovered_review_snapshot(
    State(app): State<App>, Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap, Json(body): Json<ReportRecoveredReviewSnapshot>,
) -> Response {
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(body.request_id, move || store.report_recovered_review_snapshot(runner, id, body)).await
}

pub(super) async fn pending_draft_reset(
    State(app): State<App>, Path(runner): Path<RunnerId>, headers: HeaderMap,
    Query(wait):Query<crate::runner_queue::Wait>,
) -> Response {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner].input.capabilities.iter().any(|cap| cap == DRAFT_RESET_CAPABILITY) {
        return Json(Option::<DraftReset>::None).into_response();
    }
    let mergers = guard.entries[&runner].input.capabilities.iter().any(|cap| cap == MERGER_DRAFT_RESET_CAPABILITY);
    drop(guard);
    crate::runner_queue::receive(&app,runner,&headers,wait,move |store|
        Ok((store.pending_draft_reset(runner)?
            .filter(|reset|mergers || reset.merger_commands.is_empty()),None)),Option::is_some).await
}

pub(super) async fn confirm_draft_reset(
    State(app): State<App>, Path((runner, request)): Path<(RunnerId, RequestId)>, headers: HeaderMap,
) -> Response {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner].input.capabilities.iter().any(|cap| cap == DRAFT_RESET_CAPABILITY) {
        return error(StatusCode::CONFLICT, ErrorCode::WorkConflict, "Runner does not support draft reset");
    }
    let mergers = guard.entries[&runner].input.capabilities.iter().any(|cap| cap == MERGER_DRAFT_RESET_CAPABILITY);
    drop(guard);
    let store = app.store.clone();
    db_call(request, move || store.confirm_draft_reset_with_mergers(runner, request, mergers).map(|_| ())).await
}

pub(super) async fn release_publication_recovery(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<factory_protocol::PublicationRecoveryRelease>,
) -> Response {
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(body.grant_id, move || store.release_failed_publication_recovery(runner, id, body.grant_id, body.error.as_deref())).await
}

pub(super) async fn report_recovered_publication(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<ReportRecoveredPublication>,
) -> Response {
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(_guard);
    db_call(body.request_id, move || store.report_recovered_publication(runner, id, body)).await
}
