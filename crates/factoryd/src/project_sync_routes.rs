use super::*;
use axum::body::Body;
use factory_protocol::project_sync as wire;

#[derive(serde::Deserialize)]
pub(super) struct SyncEventQuery {
    after: Option<RequestId>,
}

async fn wait_sync_event(app: App, after: Option<RequestId>) -> Response {
    let mut events = app.store.sync_events();
    if Some(*events.borrow_and_update()) == after
        && !app.stopping.load(std::sync::atomic::Ordering::Acquire)
    {
        // A transport keepalive must never cause a Git check on either side.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(20), events.changed()).await;
    }
    let cursor = *events.borrow_and_update();
    Json(cursor).into_response()
}

pub(super) async fn sync_events(
    State(app): State<App>,
    headers: HeaderMap,
    Query(query): Query<SyncEventQuery>,
) -> Response {
    if let Ok(id) = desktop(&headers) {
        app.store.sync_desktop_connected(id);
    }
    wait_sync_event(app, query.after).await
}

pub(super) async fn runner_sync_events(
    State(app): State<App>,
    Path(id): Path<RunnerId>,
    headers: HeaderMap,
    Query(query): Query<SyncEventQuery>,
) -> Response {
    if let Err(e) = runner_access(&app, id, &headers).await {
        return *e;
    }
    wait_sync_event(app, query.after).await
}

pub(super) async fn adopt_empty_merger(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    axum::Extension(principal): axum::Extension<crate::access::Principal>,
    Json(receipt): Json<wire::AdoptEmptyMerger>,
) -> Response {
    if principal.role != DeviceRole::Admin {
        return error(
            StatusCode::FORBIDDEN,
            ErrorCode::InvalidRequest,
            "Only an admin may attest a Merger takeover",
        );
    }
    db_call(receipt.request_id, move || {
        app.store.adopt_empty_merger(project, receipt)
    })
    .await
}

fn desktop(headers: &HeaderMap) -> Result<RequestId, StoreError> {
    headers
        .get("x-factory-client-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or(StoreError::Invalid(
            "GUI-Identität fehlt; Desktop aktualisieren",
        ))
}
pub(super) async fn open_merger(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Json(query): Json<wire::MergerQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.open_project_merger(project, query)
    })
    .await
}
pub(super) async fn merger_git_log(
    State(app): State<App>,
    Path((project, sequence)): Path<(ProjectId, u64)>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.merger_git_log(project, sequence)
    })
    .await
}
pub(super) async fn merger_prompt(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Json(input): Json<wire::MergerPrompt>,
) -> Response {
    let request = input.request_id;
    db_call(request, move || {
        app.store.prompt_project_merger(project, input)
    })
    .await
}
pub(super) async fn retry_merger_workspace(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Json(request): Json<RequestId>,
) -> Response {
    db_call(request, move || {
        app.store.retry_project_merger_workspace(project, request)
    })
    .await
}

pub(super) async fn local_targets(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Query(input): Query<wire::TargetQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        let mut page = app.store.local_targets(project, input)?;
        if let Ok(state) = app.store.local_sync_state(project) {
            if let Some(head) = state.head.as_deref().filter(|_| !state.conflicted) {
                page.comparison = Some(app.store.sync_comparison(
                    project,
                    head,
                    page.entries.iter().filter_map(|row| row.commit.as_deref()),
                ));
            }
        }
        let registry = app.registry.blocking_read();
        for row in &mut page.entries {
            let id = row.desktop.to_string();
            row.operating_system = registry
                .clients
                .values()
                .filter(|client| {
                    client
                        .id
                        .rsplit_once(':')
                        .is_some_and(|(_, desktop)| desktop == id)
                })
                .filter(|client| unix_ms().saturating_sub(client.observed_unix_ms) < 300_000)
                .max_by_key(|client| client.observed_unix_ms)
                .and_then(|client| client.operating_system.clone());
        }
        Ok(page)
    })
    .await
}

pub(super) async fn report_local_target(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    headers: HeaderMap,
    Json(input): Json<wire::LocalTargetReport>,
) -> Response {
    let id = match desktop(&headers) {
        Ok(id) => id,
        Err(e) => return db_error(e, RequestId::new()),
    };
    db_call(RequestId::new(), move || {
        app.store.report_local_target(project, id, input)
    })
    .await
}

pub(super) async fn report_chat_checkout(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Json(input): Json<factory_protocol::directs::ChatCheckoutReport>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.report_chat_checkout(project, runner, input),
    )
    .await
}

pub(super) async fn remove_local_target(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    headers: HeaderMap,
) -> Response {
    let id = match desktop(&headers) {
        Ok(id) => id,
        Err(e) => return db_error(e, RequestId::new()),
    };
    db_call(RequestId::new(), move || {
        app.store.remove_local_target(project, id)
    })
    .await
}

pub(super) async fn remove_registered_local_target(
    State(app): State<App>,
    Path((project, desktop)): Path<(ProjectId, RequestId)>,
) -> Response {
    // The authenticated project operator selects the registration, not a local
    // filesystem path. The existing DELETE without an ID still removes oneself.
    db_call(RequestId::new(), move || {
        app.store.remove_local_target(project, desktop)
    })
    .await
}

pub(super) async fn local_sync_state(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    headers: HeaderMap,
) -> Response {
    db_call(RequestId::new(), move || {
        Ok::<_, StoreError>(wire::CheckoutView {
            state: app.store.local_sync_state(project)?,
            local_sources: app.store.checkout_sources(project)?,
            deliver_chat: desktop(&headers)
                .ok()
                .map(|desktop| app.store.chat_delivery_pending(project, desktop))
                .transpose()?
                .unwrap_or(false),
        })
    })
    .await
}

pub(super) async fn runner_checkouts(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.runner_checkouts(None, Some(runner)),
    )
    .await
}

pub(super) async fn runner_checkout_report(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Json(input): Json<wire::RunnerCheckoutReport>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.report_runner_checkout(project, runner, input),
    )
    .await
}

pub(super) async fn request_runner_checkout(
    State(app): State<App>,
    Path((project, runner)): Path<(ProjectId, RunnerId)>,
    Json(input): Json<wire::CheckoutRequest>,
) -> Response {
    let request = input.request_id;
    db_call(request, move || {
        app.store.request_runner_checkout(project, runner, request)
    })
    .await
}

pub(super) async fn complete_runner_checkout(
    State(app): State<App>,
    Path((runner, project, request)): Path<(RunnerId, ProjectId, RequestId)>,
    headers: HeaderMap,
) -> Response {
    runner_db_call(&app.registry, runner, &headers, request, move || {
        app.store.complete_runner_checkout(project, runner, request)
    })
    .await
}

pub(super) async fn runner_checkout_submission(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Query(input): Query<wire::PersonalSubmission>,
    body: Body,
) -> Response {
    if let Err(e) = runner_access(&app, runner, &headers).await {
        return *e;
    }
    let request = RequestId::new();
    if input.runner != Some(runner) || input.desktop.is_some() {
        return db_error(
            StoreError::Invalid("Einreichung gehört zu einem anderen Runner"),
            request,
        );
    }
    if let Err(e) = empty_git_body(body).await {
        return db_error(e, request);
    }
    runner_db_call(&app.registry, runner, &headers, request, move || {
        app.store.submit_personal(project, input)
    })
    .await
}

#[derive(serde::Deserialize)]
pub(super) struct StatusQuery {
    #[serde(default)]
    compare: bool,
}

pub(super) async fn status(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Query(query): Query<StatusQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        let (state, overview, requires_input, delays) = app.store.project_sync_status(project)?;
        let runner_checkouts = app.store.runner_checkouts(Some(project), None)?;
        let mut copies = app.store.all_local_targets(project)?;
        let registry = app.registry.blocking_read();
        for row in &mut copies.entries {
            let id = row.desktop.to_string();
            row.operating_system = registry
                .clients
                .values()
                .filter(|client| {
                    client
                        .id
                        .rsplit_once(':')
                        .is_some_and(|(_, desktop)| desktop == id)
                })
                .max_by_key(|client| client.observed_unix_ms)
                .and_then(|client| client.operating_system.clone());
        }
        let runners: Vec<_> = registry
            .entries
            .iter()
            .map(|(id, entry)| entry.view(*id, Some(&overview)))
            .collect();
        drop(registry);
        let online = runners
            .iter()
            .filter(|runner| runner.connection == ConnectionState::Online)
            .map(|runner| runner.id)
            .collect::<std::collections::BTreeSet<_>>();
        let comparison = state
            .as_ref()
            .filter(|state| query.compare && state.conflict.is_empty())
            .and_then(|state| state.head.as_deref())
            .map(|head| {
                app.store.sync_comparison(
                    project,
                    head,
                    runners
                        .iter()
                        .filter(|runner| online.contains(&runner.id))
                        .filter_map(|runner| {
                            runner.project_sync_status.get(&project)?.applied.as_deref()
                        })
                        .chain(
                            runner_checkouts
                                .iter()
                                .filter(|row| online.contains(&row.runner))
                                .filter_map(|row| row.report.commit.as_deref()),
                        )
                        .chain(
                            copies
                                .entries
                                .iter()
                                .filter_map(|row| row.commit.as_deref()),
                        ),
                )
            });
        copies.comparison = comparison.clone();
        Ok(wire::StatusView {
            copies: Some(copies),
            boot_id: app.boot_id,
            state,
            runners,
            runner_checkouts,
            requires_input,
            delays,
            comparison,
        })
    })
    .await
}

pub(super) async fn local_bundle(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Query(input): Query<wire::Download>,
) -> Response {
    let _ = (app, project, input);
    git_upgrade_required()
}

pub(super) fn git_upgrade_required() -> Response {
    error(
        StatusCode::GONE,
        ErrorCode::InvalidRequest,
        "Git-Synchronisierung verwendet jetzt den Factory-Git-Remote; Client aktualisieren",
    )
}

pub(super) async fn empty_git_body(body: Body) -> Result<(), StoreError> {
    match axum::body::to_bytes(body, 1).await {
        Ok(bytes) if bytes.is_empty() => Ok(()),
        _ => Err(StoreError::Invalid(
            "Git-Objekte über den Factory-Git-Remote pushen; Client aktualisieren",
        )),
    }
}

pub(super) struct PendingCheckoutVerification {
    work: wire::CheckoutVerification,
    reply: tokio::sync::oneshot::Sender<bool>,
}

pub(super) async fn set_verified_mirror(
    app: App,
    id: ProjectId,
    body: SetProjectMirror,
) -> Response {
    let request = body.request_id;
    if body.path.is_empty() {
        return db_call(request, move || app.store.set_project_mirror(id, body)).await;
    }
    if body.path.len() > 4096
        || body.path.chars().any(char::is_control)
        || !store::work::absolute_runner_path(&body.path)
    {
        return db_error(
            StoreError::Invalid("Ungültiger Pfad zur persönlichen Arbeitskopie"),
            request,
        );
    }
    let store = app.store.clone();
    let base = match tokio::task::spawn_blocking(move || store.mirror_checkout_base(id)).await {
        Ok(Ok(base)) => base,
        Ok(Err(err)) => return db_error(err, request),
        Err(_) => return db_error(StoreError::Internal, request),
    };
    let (reply, result) = tokio::sync::oneshot::channel();
    let registration = {
        let registry = app.registry.read().await;
        let Some(entry) = registry.entries.get(&body.runner_id).filter(|entry| {
            entry.connection() == ConnectionState::Online
                && entry.supports(wire::CHECKOUT_VERIFICATION_CAPABILITY)
        }) else {
            return db_error(
                StoreError::Invalid(
                    "Zuständigen Runner aktualisieren und verbinden, um die Arbeitskopie zu prüfen",
                ),
                request,
            );
        };
        let mut pending = entry.checkout_verification.lock().unwrap();
        if pending.as_ref().is_some_and(|job| !job.reply.is_closed()) {
            return db_error(
                StoreError::Invalid(
                    "Der Runner prüft bereits eine Arbeitskopie. Danach erneut versuchen.",
                ),
                request,
            );
        }
        *pending = Some(PendingCheckoutVerification {
            work: wire::CheckoutVerification {
                request: RequestId::new(),
                path: body.path.clone(),
                base: base.clone(),
            },
            reply,
        });
        entry.registration
    };
    app.store.signal_sync_event();
    match tokio::time::timeout(std::time::Duration::from_secs(18), result).await {
        Ok(Ok(true)) => {},
        Ok(Ok(false)) => return db_error(StoreError::Invalid("Arbeitskopie auf dem Runner nicht geprüft. Checkout-Hauptordner und bestätigten Git-Stand prüfen."), request),
        _ => return db_error(StoreError::Invalid("Runner hat den Pfad nicht rechtzeitig geprüft. Verbindung prüfen und erneut speichern."), request),
    }
    let registry = app.registry.read().await;
    if registry
        .entries
        .get(&body.runner_id)
        .is_none_or(|entry| entry.registration != registration)
    {
        return db_error(StoreError::WorkConflict, request);
    }
    drop(registry);
    db_call(request, move || {
        app.store.set_verified_project_mirror(id, body, &base)
    })
    .await
}

pub(super) async fn checkout_verification(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
) -> Response {
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(registry) => registry,
        Err(error) => return *error,
    };
    let pending = registry.entries[&runner]
        .checkout_verification
        .lock()
        .unwrap();
    Json(
        pending
            .as_ref()
            .filter(|job| !job.reply.is_closed())
            .map(|job| &job.work),
    )
    .into_response()
}

pub(super) async fn finish_checkout_verification(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    Json(input): Json<wire::CheckoutVerificationResult>,
) -> Response {
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(registry) => registry,
        Err(error) => return *error,
    };
    let mut pending = registry.entries[&runner]
        .checkout_verification
        .lock()
        .unwrap();
    if pending
        .as_ref()
        .is_none_or(|job| job.work.request != input.request || job.reply.is_closed())
    {
        return db_error(StoreError::WorkConflict, input.request);
    }
    if let Some(job) = pending.take() {
        let _ = job.reply.send(input.verified);
    }
    Json(()).into_response()
}

pub(super) async fn integrations(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Query(input): Query<wire::IntegrationQuery>,
) -> Response {
    let mut storage = BTreeMap::new();
    {
        let registry = app.registry.read().await;
        storage.extend(
            registry
                .entries
                .iter()
                .filter_map(|(&runner, entry)| {
                    if entry.connection() == ConnectionState::Unreachable {
                        return None;
                    }
                    entry
                        .sync_storage
                        .lock()
                        .unwrap()
                        .clone()
                        .map(|storage| (runner, storage))
                })
                .take(24),
        );
    }
    db_call(RequestId::new(), move || {
        let mut page = app.store.integrations(project, input)?;
        page.runner_storage = storage;
        Ok(page)
    })
    .await
}

pub(super) async fn report_sync_storage(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    Json(input): Json<wire::RunnerStorage>,
) -> Response {
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(registry) => registry,
        Err(error) => return *error,
    };
    if input.workspace_root.len() > 2048
        || input.workspace_root.chars().any(char::is_control)
        || !store::work::absolute_runner_path(&input.workspace_root)
    {
        return db_error(
            StoreError::Invalid("Ungültiger Runner-Speicherpfad"),
            RequestId::new(),
        );
    }
    *registry.entries[&runner].sync_storage.lock().unwrap() = Some(input);
    Json(()).into_response()
}

pub(super) async fn personal_submission(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    headers: HeaderMap,
    Query(input): Query<wire::PersonalSubmission>,
    body: Body,
) -> Response {
    let request = RequestId::new();
    if input.desktop.is_some() && desktop(&headers).ok() != input.desktop {
        return db_error(
            StoreError::Invalid("Einreichung gehört zu einer anderen GUI"),
            request,
        );
    }
    if let Err(e) = empty_git_body(body).await {
        return db_error(e, request);
    }
    db_call(request, move || app.store.submit_personal(project, input)).await
}

pub(super) async fn intent_submission(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Query(input): Query<wire::IntentSubmission>,
    body: Body,
) -> Response {
    if let Err(e) = runner_access(&app, runner, &headers).await {
        return *e;
    }
    let request = RequestId::new();
    if let Err(e) = empty_git_body(body).await {
        return db_error(e, request);
    }
    runner_db_call(&app.registry, runner, &headers, request, move || {
        app.store.submit_intent(project, runner, input)
    })
    .await
}

pub(super) async fn approve_resolution(
    State(app): State<App>,
    Path((project, sequence)): Path<(ProjectId, u64)>,
    Json(input): Json<wire::ApproveResolution>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.approve_resolution(project, sequence, input)
    })
    .await
}

pub(super) async fn retry_personal_merger(
    State(app): State<App>,
    Path((project, sequence)): Path<(ProjectId, u64)>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.retry_personal_merger(project, sequence)
    })
    .await
}

pub(super) async fn list(
    State(app): State<App>,
    Path(id): Path<RunnerId>,
    headers: HeaderMap,
) -> Response {
    runner_db_call(&app.registry, id, &headers, RequestId::new(), move || {
        app.store.sync_projects(id)
    })
    .await
}

pub(super) async fn offer(
    State(app): State<App>,
    Path((id, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Query(input): Query<wire::Input>,
    body: Body,
) -> Response {
    if let Err(e) = runner_access(&app, id, &headers).await {
        return *e;
    }
    let request = RequestId::new();
    if let Err(e) = empty_git_body(body).await {
        return db_error(e, request);
    }
    runner_db_call(&app.registry, id, &headers, request, move || {
        app.store.sync_offer(id, project, input)
    })
    .await
}

pub(super) async fn download(
    State(app): State<App>,
    Path((id, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Query(_input): Query<wire::Download>,
) -> Response {
    if let Err(e) = runner_access(&app, id, &headers).await {
        return *e;
    }
    let _ = project;
    git_upgrade_required()
}

pub(super) async fn ack(
    State(app): State<App>,
    Path((id, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Json(input): Json<wire::Input>,
) -> Response {
    runner_db_call(&app.registry, id, &headers, RequestId::new(), move || {
        app.store
            .sync_report(id, project, &input.oid, input.error.as_deref())
    })
    .await
}

pub(super) async fn activity(
    State(app): State<App>,
    Path((id, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Json(input): Json<wire::Activity>,
) -> Response {
    let registry = match runner_access(&app, id, &headers).await {
        Ok(registry) => registry,
        Err(error) => return *error,
    };
    let mut activity = registry.entries[&id].sync_activity.lock().unwrap();
    let key = (project, input.attempt);
    activity.retain(|_, (seen, _)| seen.elapsed() < SYNC_ACTIVITY_LEASE);
    if input.active {
        if !valid_git_oid(&input.oid) {
            return db_error(StoreError::Invalid("Ungültiger Basiscommit"), input.attempt);
        }
        if activity.len() < 128 || activity.contains_key(&key) {
            activity.insert(key, (Instant::now(), input.oid));
        }
    } else {
        activity.remove(&key);
    }
    Json(()).into_response()
}

pub(super) async fn resolve(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    Json(input): Json<wire::Resolve>,
) -> Response {
    db_call(RequestId::new(), move || app.store.resolve_sync(id, input)).await
}

pub(super) async fn repair(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    Json(input): Json<wire::Repair>,
) -> Response {
    {
        let registry = app.registry.read().await;
        if input.runners.iter().any(|runner| {
            registry
                .entries
                .get(runner)
                .is_some_and(|entry| !entry.supports(wire::REPAIR_CAPABILITY))
        }) {
            return db_error(StoreError::Invalid("Runner zuerst aktualisieren; diese Version unterstützt keine sichere Sync-Reparatur"), input.request_id);
        }
    }
    db_call(input.request_id, move || app.store.repair_sync(id, input)).await
}

pub(super) async fn repair_receipt(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Json(input): Json<wire::RepairReceipt>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        input.request_id,
        move || app.store.complete_sync_repair(runner, project, input),
    )
    .await
}
