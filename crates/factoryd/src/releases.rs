use super::*;
use axum::body::Body;
use factory_protocol::releases::*;
use std::time::Duration;
use tokio::sync::oneshot;

pub(super) type Runners = BTreeMap<RunnerId, Listening>;

pub(super) struct Listening {
    registration: RegistrationId,
    observations: Vec<Observation>,
    observed_at: std::time::Instant,
    sender: Option<oneshot::Sender<Job>>,
    pending: Option<Job>,
    dispatched: bool,
}

impl Listening {
    fn fresh(&self) -> bool {
        !self.dispatched && self.pending.is_none()
            // Metadata survives poll turnover, but execution readiness does not.
            // Discovery before the next poll can outlast the admission lease.
            && self.sender.as_ref().is_some_and(|sender|!sender.is_closed())
    }

    fn dispatch(&mut self, job: Job) {
        self.observed_at = std::time::Instant::now();
        // A oneshot send only reaches the HTTP handler, not the Runner.
        // Keep the admitted payload until its first committed progress report.
        self.pending = Some(job.clone());
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(job);
        }
        self.dispatched = true;
    }

    fn take_pending(&mut self, registration: RegistrationId) -> Option<Job> {
        if self.registration != registration
            || self.observed_at.elapsed() >= Duration::from_secs(30)
        {
            return None;
        }
        self.pending.clone()
    }

    fn acknowledge(&mut self, registration: RegistrationId, id: RequestId) {
        if self.registration == registration
            && self.pending.as_ref().is_some_and(|job| job.run.id == id)
        {
            self.pending = None;
        }
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/releases/support/stateless_release_observation_survives_listener_turnover_and_expires.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/releases/support/stateless_release_dispatch_acknowledgement.rs"
));

// The picker describes online Runners, not release listener/checkout readiness.
// Observations supply form metadata only; they never decide list membership.
fn online_runners(
    registry: &Registry,
    runners: &Runners,
    project: ProjectId,
) -> Vec<AvailableRunner> {
    registry
        .entries
        .iter()
        .filter(|(_, entry)| {
            entry.connection() == ConnectionState::Online && !entry.supports(NO_INTENTS_CAPABILITY)
        })
        .map(|(id, entry)| {
            let observation = runners
                .get(id)
                .into_iter()
                .flat_map(|slot| &slot.observations)
                .find(|observation| observation.checkout.project == project);
            AvailableRunner {
                id: *id,
                name: entry.input.name.clone(),
                configuration: observation
                    .map_or(Configuration::Missing, |o| o.configuration.clone()),
                checkout: observation.map_or(
                    Checkout {
                        project,
                        branch: String::new(),
                        path: PROJECT_CHECKOUT.into(),
                    },
                    |o| o.checkout.clone(),
                ),
                checks: observation.map(|o| o.checks.clone()).unwrap_or_default(),
                agent_ready: matches!(entry.input.opencode, OpenCodeStatus::Ready { .. }),
            }
        })
        .collect()
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/releases/support/stateless_release_picker_uses_only_online_presence.rs"
));

fn dispatchable(
    registry: &Registry,
    runners: &Runners,
    project: ProjectId,
) -> Vec<AvailableRunner> {
    runners
        .iter()
        .filter_map(|(id, listening)| {
            let entry = registry.entries.get(id)?;
            if !listening.fresh()
                || entry.registration != listening.registration
                || entry.connection() == ConnectionState::Unreachable
                || entry.supports(NO_INTENTS_CAPABILITY)
            {
                return None;
            }
            let observation = listening
                .observations
                .iter()
                .find(|o| o.checkout.project == project)?;
            if observation.checkout.path == PROJECT_CHECKOUT && !entry.supports(SNAPSHOT_CAPABILITY)
            {
                return None;
            }
            if matches!(&observation.configuration, Configuration::Ready(d) if
                (!d.manifest.inputs.is_empty() || d.manifest.github_publish.is_some()) &&
                !entry.supports(factory_protocol::settings_values::CAPABILITY))
            {
                return None;
            }
            Some(AvailableRunner {
                checks: observation.checks.clone(),
                id: *id,
                name: entry.input.name.clone(),
                configuration: observation.configuration.clone(),
                checkout: observation.checkout.clone(),
                agent_ready: matches!(entry.input.opencode, OpenCodeStatus::Ready { .. }),
            })
        })
        .collect()
}

fn invalid() -> Response {
    error(
        StatusCode::BAD_REQUEST,
        ErrorCode::InvalidRequest,
        "Invalid release request",
    )
}

#[derive(Default, serde::Deserialize)]
pub(super) struct HistoryQuery {
    pub(super) before: Option<RequestId>,
}

pub(super) async fn overview(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    axum::extract::Query(query): axum::extract::Query<HistoryQuery>,
) -> Response {
    let runners = app.releases.lock().await;
    let registry = app.registry.read().await;
    let choices = online_runners(&registry, &runners, project);
    drop(registry);
    drop(runners);
    db_call(RequestId::new(), move || {
        app.store
            .release_overview_page(project, choices, query.before)
    })
    .await
}

pub(super) async fn start(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    body: Result<Json<Start>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    // Admission may commit after the caller disconnects. Always finish queuing
    // the pinned job; an idempotent retry then returns the same receipt.
    tokio::spawn(start_admission(app, project, body))
        .await
        .unwrap_or_else(|_| db_error(StoreError::Internal, RequestId::new()))
}

async fn start_admission(app: App, project: ProjectId, body: Start) -> Response {
    let request = body.request_id;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let mut listeners = app.releases.lock().await;
        let registry = app.registry.read().await;
        let candidates = dispatchable(&registry, &listeners, project)
            .into_iter()
            .filter_map(|r| Some((listeners.get(&r.id)?.registration, r)))
            .collect();
        drop(registry);
        let store = app.store.clone();
        let body = body.clone();
        match tokio::task::spawn_blocking(move || {
            store.expire_releases()?;
            store.start_release(project, &body, candidates)
        })
        .await
        {
            Ok(Ok((release, dispatch))) => {
                if let Some((_, job)) = dispatch {
                    if let Some(slot) = listeners.get_mut(&release.runner) {
                        slot.dispatch(job);
                    }
                }
                return Json(release).into_response();
            }
            Ok(Err(StoreError::Invalid(message)))
                if store::releases::retry_admission(message)
                    && tokio::time::Instant::now() < deadline =>
            {
                drop(listeners);
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Ok(Err(e)) => return db_error(e, request),
            Err(_) => return db_error(StoreError::Internal, request),
        }
    }
}

pub(super) async fn detail(
    State(app): State<App>,
    Path((project, id)): Path<(ProjectId, RequestId)>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.release_detail(project, id)
    })
    .await
}

pub(super) async fn pending_returns(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    axum::Extension(principal): axum::Extension<Principal>,
    headers: HeaderMap,
    axum::extract::Query(wait): axum::extract::Query<crate::runner_queue::Wait>,
) -> Response {
    let waiting = wait.wait_seconds > 0;
    crate::runner_queue::receive(
        &app,
        runner,
        &headers,
        principal,
        wait,
        "release",
        move |store| {
            let before = crate::unix_ms();
            let jobs = store.pending_release_returns(runner)?;
            let due = if waiting && jobs.is_empty() {
                store.release_return_deadline(runner, before)?
            } else {
                None
            };
            Ok((jobs, due))
        },
        |jobs: &Vec<ReturnJob>| !jobs.is_empty(),
    )
    .await
}

pub(super) async fn return_result(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    axum::extract::Query(input): axum::extract::Query<ReturnCommit>,
    body: Body,
) -> Response {
    if let Err(e) = runner_access(&app, runner, &headers).await {
        return *e;
    }
    if let Err(error) = project_sync_routes::empty_git_body(body).await {
        return db_error(error, RequestId::new());
    }
    if let Err(e) = runner_access(&app, runner, &headers).await {
        return *e;
    }
    let store = app.store.clone();
    db_call(RequestId::new(), move || {
        store.submit_release_return(runner, id, input)
    })
    .await
}

#[cfg(test)]
#[path = "../tests/unit/releases/tests.rs"]
mod tests;

pub(super) async fn return_failure(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    Json(input): Json<ReturnFailure>,
) -> Response {
    if let Err(e) = runner_access(&app, runner, &headers).await {
        return *e;
    }
    let store = app.store.clone();
    db_call(RequestId::new(), move || {
        store.report_release_return_failure(runner, id, input)
    })
    .await
}

pub(super) async fn cancel(
    State(app): State<App>,
    Path((project, id)): Path<(ProjectId, RequestId)>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.cancel_release(project, id)
    })
    .await
}

pub(super) async fn checkouts(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.release_checkouts(runner),
    )
    .await
}

pub(super) async fn listen(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::Extension(principal): axum::Extension<Principal>,
    axum::extract::Query(wait): axum::extract::Query<crate::runner_queue::Wait>,
    body: Result<Json<Vec<factory_protocol::releases::Observation>>, JsonRejection>,
) -> Response {
    let Ok(Json(observations)) = body else {
        return invalid();
    };
    let mut sync_changes = app.store.sync_events();
    let mut listeners = app.releases.lock().await;
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let Some(entry) = registry
        .entries
        .get(&runner)
        .filter(|r| r.supports(CAPABILITY))
    else {
        return invalid();
    };
    if observations.len() > 512
        || observations.iter().any(|o| match &o.configuration {
            Configuration::Ready(d) => {
                !store::releases::valid_object(&d.script)
                    || d.manifest_blob
                        .as_ref()
                        .is_some_and(|h| !store::releases::valid_object(h))
                    || d.manifest.validate().is_err()
            }
            _ => false,
        })
    {
        return invalid();
    }
    let registration = entry.registration;
    // Observations describe release availability; polling must not start agents.
    drop(registry);
    let (sender, receiver) = oneshot::channel();
    // Retry an unacknowledged admission after a lost HTTP/SSE response.
    // Poll retries never refresh its original admission deadline.
    if let Some(slot) = listeners.get_mut(&runner) {
        if let Some(job) = slot.take_pending(registration) {
            return release_response(
                Some(job),
                crate::runner_queue::streaming(&headers, wait.wait_seconds),
            );
        }
    }
    listeners
        .retain(|_, slot| slot.fresh() || slot.observed_at.elapsed() < Duration::from_secs(30));
    listeners.insert(
        runner,
        Listening {
            registration,
            observations,
            observed_at: std::time::Instant::now(),
            sender: Some(sender),
            pending: None,
            dispatched: false,
        },
    );
    drop(listeners);
    // A Factory sync event can arrive before the Runner applies the new head.
    // Bound observation age even when no further sync event follows.
    let observation_window = Duration::from_secs(release_wait_seconds(wait.wait_seconds));
    if crate::runner_queue::streaming(&headers, wait.wait_seconds) {
        return crate::runner_queue::stream(async move {
            let job = receive_release(receiver, app.releases.lock(), observation_window, async {
                let _ = sync_changes.changed().await;
            })
            .await;
            let guard = match runner_access(&app, runner, &headers).await {
                Ok(g) => g,
                Err(e) => return Err(*e),
            };
            drop(guard);
            let store = app.store.clone();
            if !tokio::task::spawn_blocking(move || principal.active(&store))
                .await
                .unwrap_or(false)
            {
                return Err(error(
                    StatusCode::FORBIDDEN,
                    ErrorCode::Unauthorized,
                    "Runner credential revoked",
                ));
            }
            Ok(job)
        });
    }
    // A release is handed only to a runner already waiting for it. Close
    // the receiver under the same lock as dispatch to exclude timeout races.
    release_response(
        receive_release(receiver, app.releases.lock(), observation_window, async {
            let _ = sync_changes.changed().await;
        })
        .await,
        false,
    )
}

fn release_response(job: Option<Job>, streaming: bool) -> Response {
    // Replayed admissions must use the same transport as the original poll.
    // Streaming clients deliberately reject JSON success responses.
    if streaming {
        crate::runner_queue::stream(async move { Ok(job) })
    } else {
        Json(job).into_response()
    }
}

fn release_wait_seconds(requested: u8) -> u64 {
    // Older clients have a five-second HTTP deadline. New clients explicitly
    // request the longer wait so rolling upgrades keep receiving real jobs.
    if requested == 0 {
        3
    } else {
        u64::from(requested).min(LISTEN_SECONDS)
    }
}

async fn receive_release<T, G>(
    mut receiver: oneshot::Receiver<T>,
    before_close: impl std::future::Future<Output = G>,
    timeout: Duration,
    changed: impl std::future::Future<Output = ()>,
) -> Option<T> {
    tokio::select! {
        result=&mut receiver=>result.ok(),
        _=async {tokio::select! {_=tokio::time::sleep(timeout)=>{},_=changed=>{}}}=>{
            let _guard=before_close.await;
            receiver.close();
            receiver.try_recv().ok()
        }
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/releases/support/stateless_release_keepalive_does_not_delay_a_job_and_closes_under_the_dispatch_lock.rs"));

#[derive(serde::Deserialize)]
pub(super) struct ValidationRunQuery {
    run: Option<RequestId>,
    before: Option<RequestId>,
}

pub(super) async fn validation_runs(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Query(query): Query<ValidationRunQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store
            .project_check_runs(project, query.run, query.before)
    })
    .await
}

pub(super) async fn runner_validation_runs(
    State(app): State<App>,
    Path((runner, command)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
) -> Response {
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    drop(_guard);
    let store = app.store.clone();
    db_call(RequestId::new(), move || {
        store.runner_project_check_runs(runner, command)
    })
    .await
}

pub(super) async fn next_validation(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::Extension(principal): axum::Extension<Principal>,
    axum::extract::Query(wait): axum::extract::Query<crate::runner_queue::Wait>,
) -> Response {
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let entry = &registry.entries[&runner];
    if !entry.supports(factory_protocol::project_checks::CAPABILITY) {
        return invalid();
    }
    let registration = entry.registration;
    let start_protocol = entry.supports(factory_protocol::project_checks::START_CAPABILITY);
    drop(registry);
    crate::runner_queue::receive(
        &app,
        runner,
        &headers,
        principal,
        wait,
        "validation",
        move |store| store.project_check_queue(runner, registration, start_protocol),
        Option::is_some,
    )
    .await
}

pub(super) async fn validation_update(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    Json(input): Json<factory_protocol::project_checks::Update>,
) -> Response {
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let registration = registry.entries[&runner].registration;
    drop(registry);
    let store = app.store.clone();
    db_call(id, move || {
        store.update_project_check(runner, registration, id, input)
    })
    .await
}

pub(super) async fn update(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    body: Result<Json<factory_protocol::releases::Update>, JsonRejection>,
) -> Response {
    let Ok(Json(mut body)) = body else {
        return invalid();
    };
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let registration = registry.entries[&runner].registration;
    let store = app.store.clone();
    drop(registry);
    if body.finish == Some(Status::Succeeded) {
        if body.log.len() > 64 * 1024 - 1024
            || body
                .checkout
                .as_ref()
                .is_some_and(|(hash, _)| !store::releases::valid_object(hash))
        {
            return invalid();
        }
        // Finish the claimed step even if the runner's HTTP request disconnects.
        return tokio::spawn(async move {
            use store::releases::GithubClaim;
            let db = store.clone();
            let checkout = body.checkout.as_ref().map(|(commit,_)| commit.clone());
            let claim = tokio::task::spawn_blocking(move || db.claim_release_github(runner,registration,id,checkout.as_deref())).await;
            match claim {
                Ok(Ok(GithubClaim::None)) => {}
                Ok(Ok(GithubClaim::InProgress)) => return Json(Directive::Continue).into_response(),
                Ok(Ok(GithubClaim::Cancelled)) => body.finish = Some(Status::Cancelled),
                Ok(Ok(GithubClaim::Claimed(input))) => {
                    let result = match input {
                        Ok(input) => super::settings_values::publish(input).await.map_err(str::to_owned),
                        Err(StoreError::ValueInput(message)) => Err(message),
                        Err(StoreError::Invalid(message)) => Err(message.into()),
                        Err(_) => Err("GitHub release inputs could not be resolved. Check the Factory and retry the release.".into()),
                    };
                    match result {
                        Ok(()) => body.log.push_str("\nGitHub release published.\n"),
                        Err(message) => {
                            body.finish = Some(Status::Failed);
                            body.log.push_str(&format!("\n{message}\n"));
                        }
                    }
                }
                Ok(Err(err)) => return db_error(err,id),
                Err(_) => return db_error(StoreError::Internal,id),
            }
            db_call(id,move || store.update_release(runner,registration,id,body)).await
        }).await.unwrap_or_else(|_| db_error(StoreError::Internal,id));
    }
    // Committing progress is the execution acknowledgement. A successful send
    // to the listen handler is insufficient: that response may never arrive.
    let result =
        tokio::task::spawn_blocking(move || store.update_release(runner, registration, id, body))
            .await;
    match result {
        Ok(Ok(directive)) => {
            if let Some(slot) = app.releases.lock().await.get_mut(&runner) {
                slot.acknowledge(registration, id);
            }
            Json(directive).into_response()
        }
        Ok(Err(error)) => db_error(error, RequestId::new()),
        Err(_) => db_error(StoreError::Internal, RequestId::new()),
    }
}
