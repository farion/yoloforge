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
            && self.observed_at.elapsed() < Duration::from_secs(30)
    }

    fn dispatch(&mut self, job: Job) {
        self.observed_at = std::time::Instant::now();
        self.pending = match self.sender.take() {
            Some(sender) => sender.send(job).err(),
            None => Some(job),
        };
        self.dispatched = self.pending.is_none();
    }

    fn take_pending(&mut self, registration: RegistrationId) -> Option<Job> {
        if self.registration != registration || self.observed_at.elapsed() >= Duration::from_secs(30) {
            return None;
        }
        let job = self.pending.take()?;
        self.dispatched = true;
        Some(job)
    }
}

#[test]
fn stateless_release_observation_survives_listener_turnover_and_expires() {
    let (sender, receiver) = oneshot::channel();
    let mut slot = Listening {
        registration: RegistrationId::new(), observations: vec![],
        observed_at: std::time::Instant::now(), sender: Some(sender),
        pending: None, dispatched: false,
    };
    drop(receiver);
    assert!(slot.fresh(), "closing a poll must not remove Runner availability");
    slot.observed_at -= Duration::from_secs(31);
    assert!(!slot.fresh(), "old observations must not advertise availability indefinitely");
}

#[test]
fn stateless_release_dispatch_bridges_closed_poll_exactly_once() {
    let project = ProjectId::new();
    let (sender, receiver) = oneshot::channel();
    drop(receiver);
    let mut slot = Listening {
        registration: RegistrationId::new(), observations: vec![],
        observed_at: std::time::Instant::now(), sender: Some(sender),
        pending: None, dispatched: false,
    };
    let job = Job {
        run: Release { id: RequestId::new(), project, runner: RunnerId::new(),
            status: Status::Running, cancel_requested: false, started_unix_ms: 0, finished_unix_ms: None,
            script: "a".repeat(40), checkout_commit: Some("b".repeat(40)),
            checkout_dirty: None, tag: None, attributes: Values::new() },
        checkout: Checkout { project, branch: "main".into(), path: PROJECT_CHECKOUT.into() },
        definition: Definition { script: "a".repeat(40), manifest_blob: None, manifest: Manifest::default() },
        script_inputs: Default::default(),
    };
    let id = job.run.id;
    slot.dispatch(job);
    assert!(!slot.fresh(), "queued work must exclude another admission");
    assert!(slot.take_pending(RegistrationId::new()).is_none(), "a replacement registration cannot claim old work");
    let registration = slot.registration;
    assert_eq!(slot.take_pending(registration).unwrap().run.id, id);
    assert!(slot.take_pending(registration).is_none());
    assert!(!slot.fresh(), "delivery waits for a new observation before admitting more work");
    let (sender, mut receiver) = oneshot::channel();
    slot.sender = Some(sender);
    let job = Job {
        run: Release { id, project, runner: RunnerId::new(), status: Status::Running,
            cancel_requested: false, started_unix_ms: 0, finished_unix_ms: None, script: "a".repeat(40),
            checkout_commit: Some("b".repeat(40)), checkout_dirty: None, tag: None, attributes: Values::new() },
        checkout: Checkout { project, branch: "main".into(), path: PROJECT_CHECKOUT.into() },
        definition: Definition { script: "a".repeat(40), manifest_blob: None, manifest: Manifest::default() },
        script_inputs: Default::default(),
    };
    slot.dispatch(job);
    assert_eq!(receiver.try_recv().unwrap().run.id, id);
    assert!(slot.dispatched);
    assert!(!slot.fresh());
}

// The picker describes online Runners, not release listener/checkout readiness.
// Observations supply form metadata only; they never decide list membership.
fn online_runners(registry: &Registry, runners: &Runners, project: ProjectId) -> Vec<AvailableRunner> {
    registry.entries.iter().filter(|(_, entry)| entry.connection() == ConnectionState::Online)
        .map(|(id, entry)| {
            let observation = runners.get(id).into_iter().flat_map(|slot| &slot.observations)
                .find(|observation| observation.checkout.project == project);
            AvailableRunner {
                id: *id,
                name: entry.input.name.clone(),
                configuration: observation.map_or(Configuration::Missing, |o| o.configuration.clone()),
                checkout: observation.map_or(Checkout { project, branch: String::new(), path: PROJECT_CHECKOUT.into() },
                    |o| o.checkout.clone()),
                checks: observation.map(|o| o.checks.clone()).unwrap_or_default(),
                agent_ready: matches!(entry.input.opencode, OpenCodeStatus::Ready { .. }),
            }
        }).collect()
}

#[test]
fn stateless_release_picker_uses_only_online_presence() {
    let project = ProjectId::new();
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let mut registry = Registry::default();
    registry.entries.insert(runner, Entry {
        input: RegisterRunner { id: runner, instance_id: InstanceId::new(), name: "Online".into(),
            location: RunnerLocation::Local, version: "test".into(),
            opencode: OpenCodeStatus::NotConfigured, capabilities: vec![] },
        registration, seen: Instant::now(), departed: false, unix_ms: 0, registered_unix_ms: 0,
        issues: vec![], resources: None, claude_usage: None, ip: None, ping_ms: None,
        sync_activity: Default::default(), checkout_verification: Default::default(),
        sync_storage: Default::default(),
    });
    let mut listeners = Runners::new();
    // No listener, capabilities, OpenCode or project observation is required.
    let choices = online_runners(&registry, &listeners, project);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].id, runner);
    listeners.insert(runner, Listening {
        registration: RegistrationId::new(),
        observed_at: Instant::now() - Duration::from_secs(31),
        observations: vec![Observation {
            checkout: Checkout { project, branch: "old".into(), path: "other".into() },
            configuration: Configuration::Invalid, checks: Default::default(),
        }],
        sender: None, pending: None, dispatched: true,
    });
    // Stale observations, replaced listener registrations, execution and
    // invalid/unsynchronized project metadata cannot hide an online Runner.
    let choices = online_runners(&registry, &listeners, project);
    assert_eq!(choices.len(), 1);
    assert_eq!(choices[0].id, runner);
    registry.entries.get_mut(&runner).unwrap().departed = true;
    assert!(online_runners(&registry, &listeners, project).is_empty());
    let entry = registry.entries.get_mut(&runner).unwrap();
    entry.departed = false;
    entry.seen = Instant::now() - UNREACHABLE_AFTER;
    assert!(online_runners(&registry, &listeners, project).is_empty());
}

fn dispatchable(registry: &Registry, runners: &Runners, project: ProjectId) -> Vec<AvailableRunner> {
    runners
        .iter()
        .filter_map(|(id, listening)| {
            let entry = registry.entries.get(id)?;
            if !listening.fresh()
                || entry.registration != listening.registration
                || entry.connection() == ConnectionState::Unreachable
            {
                return None;
            }
            let observation = listening
                .observations
                .iter()
                .find(|o| o.checkout.project == project)?;
            if observation.checkout.path == PROJECT_CHECKOUT
                && !entry.input.capabilities.iter().any(|c| c == SNAPSHOT_CAPABILITY) {
                return None;
            }
            if matches!(&observation.configuration, Configuration::Ready(d) if
                (!d.manifest.inputs.is_empty() || d.manifest.github_publish.is_some()) &&
                !entry.input.capabilities.iter().any(|c| c == factory_protocol::settings_values::CAPABILITY)) { return None; }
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

#[derive(Default,serde::Deserialize)]
pub(super) struct HistoryQuery { pub(super) before: Option<RequestId> }

pub(super) async fn overview(State(app): State<App>, Path(project): Path<ProjectId>,
    axum::extract::Query(query): axum::extract::Query<HistoryQuery>) -> Response {
    let runners = app.releases.lock().await;
    let registry = app.registry.read().await;
    let choices = online_runners(&registry, &runners, project);
    drop(registry);
    drop(runners);
    db_call(RequestId::new(), move || {
        app.store.release_overview_page(project, choices,query.before)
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
    tokio::spawn(start_admission(app, project, body)).await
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
        let store = app.store.clone();
        let body = body.clone();
        match tokio::task::spawn_blocking(move || {
            store.expire_releases()?;
            store.start_release(project, &body, candidates)
        }).await {
            Ok(Ok((release, dispatch))) => {
                if let Some((_, job)) = dispatch {
                    if let Some(slot) = listeners.get_mut(&release.runner) { slot.dispatch(job); }
                }
                return Json(release).into_response();
            }
            Ok(Err(StoreError::Invalid(message)))
                if store::releases::retry_admission(message) && tokio::time::Instant::now() < deadline => {
                    drop(registry);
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

pub(super) async fn pending_returns(State(app): State<App>, Path(runner): Path<RunnerId>,
    headers: HeaderMap) -> Response {
    if let Err(e)=runner_access(&app,runner,&headers).await {return *e;}
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.pending_release_returns(runner)).await
}

pub(super) async fn return_result(State(app): State<App>, Path((runner,id)): Path<(RunnerId,RequestId)>,
    headers: HeaderMap, axum::extract::Query(input): axum::extract::Query<ReturnCommit>, body: Body) -> Response {
    if let Err(e)=runner_access(&app,runner,&headers).await {return *e;}
    let store=app.store.clone();
    let work=match tokio::task::spawn_blocking(move ||store.release_return_job(runner,id)).await {
        Ok(Ok(work))=>work,
        Ok(Err(error))=>return db_error(error,RequestId::new()),
        Err(_)=>return db_error(StoreError::Internal,RequestId::new()),
    };
    let bundle=if input.oid==work.base {
        match axum::body::to_bytes(body,1).await {
            Ok(bytes) if bytes.is_empty()=>None,
            _=>return db_error(StoreError::Invalid("Unveränderter Release-Checkout benötigt kein Git-Bundle"),RequestId::new()),
        }
    } else {
        match project_sync_routes::integration_bundle(body).await {
            Ok(bundle)=>Some(bundle),Err(error)=>return db_error(error,RequestId::new()),
        }
    };
    // Uploads can outlive a Runner registration.
    // Drop the registry guard before importing objects: a large bundle must
    // never hold up Runner heartbeats or registration on the whole Factory.
    if let Err(e)=runner_access(&app,runner,&headers).await {return *e;}
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.submit_release_return(runner,id,input,bundle.as_deref())).await
}

pub(super) async fn return_failure(State(app): State<App>, Path((runner,id)): Path<(RunnerId,RequestId)>,
    headers: HeaderMap, Json(input): Json<ReturnFailure>) -> Response {
    if let Err(e)=runner_access(&app,runner,&headers).await {return *e;}
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.report_release_return_failure(runner,id,input)).await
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

pub(super) async fn agent(State(app): State<App>, Path(project): Path<ProjectId>) -> Response {
    db_call(RequestId::new(), move || {
        app.store.release_agent(project, Vec::new())
    })
    .await
}

pub(super) async fn checkouts(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
) -> Response {
    let _guard = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    db_call(RequestId::new(), move || store.release_checkouts(runner)).await
}

pub(super) async fn listen(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    body: Result<Json<Vec<factory_protocol::releases::Observation>>, JsonRejection>,
) -> Response {
    let Ok(Json(observations)) = body else {
        return invalid();
    };
    let mut listeners = app.releases.lock().await;
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let Some(entry) = registry
        .entries
        .get(&runner)
        .filter(|r| r.input.capabilities.iter().any(|c| c == CAPABILITY))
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
    let (sender, mut receiver) = oneshot::channel();
    // Observations survive poll boundaries; queued admission is bound to the
    // registration and delivered exactly once by the next poll.
    if let Some(slot) = listeners.get_mut(&runner) {
        if let Some(job) = slot.take_pending(registration) {
            return Json(Some(job)).into_response();
        }
    }
    listeners.retain(|_, slot| slot.observed_at.elapsed() < Duration::from_secs(30));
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
    dispatch_engineer_release(&app,runner).await;
    // A release is handed only to a runner already waiting for it. Close
    // the receiver under the same lock as dispatch to exclude timeout races.
    tokio::select! {
        result = &mut receiver => Json(result.ok()).into_response(),
        _ = tokio::time::sleep(Duration::from_secs(3)) => {
            let _guard = app.releases.lock().await;
            receiver.close();
            Json(receiver.try_recv().ok()).into_response()
        }
    }
}

async fn dispatch_engineer_release(app: &App,runner: RunnerId) {
    let mut listeners=app.releases.lock().await;
    let registry=app.registry.read().await;
    let projects=listeners.get(&runner).map(|slot|slot.observations.iter()
        .map(|o|o.checkout.project).collect::<Vec<_>>()).unwrap_or_default();
    for project in projects {
        let choices=dispatchable(&registry,&listeners,project);
        let Some((release_runner,definition))=choices.iter().find_map(|r|match &r.configuration {
            Configuration::Ready(definition)=>Some((r.id,definition.clone())),_=>None,
        }) else {continue;};
        let candidates=choices.into_iter().filter_map(|r|Some((listeners.get(&r.id)?.registration,r))).collect();
        let store=app.store.clone();
        let result=tokio::task::spawn_blocking(move || {
            let Some(request)=store.engineer_release_request(project,&definition,release_runner)? else {return Ok(None);};
            store.start_release(project,&request,candidates).map(Some)
        }).await;
        if let Ok(Ok(Some((release,Some((_,job))))))=result {
            if let Some(slot)=listeners.get_mut(&release.runner) {slot.dispatch(job);}
        }
    }
}

#[derive(serde::Deserialize)]
pub(super) struct ValidationRunQuery {
    run: Option<RequestId>,
    before: Option<RequestId>,
}

pub(super) async fn validation_runs(State(app): State<App>,Path(project): Path<ProjectId>,
    Query(query): Query<ValidationRunQuery>) -> Response {
    db_call(RequestId::new(),move ||app.store.project_check_runs(project,query.run,query.before)).await
}

pub(super) async fn runner_validation_runs(State(app): State<App>,
    Path((runner,command)): Path<(RunnerId,CommandId)>,headers: HeaderMap) -> Response {
    let _guard=match runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.runner_project_check_runs(runner,command)).await
}

pub(super) async fn next_validation(State(app): State<App>,Path(runner): Path<RunnerId>,headers: HeaderMap) -> Response {
    let registry=match runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let entry=&registry.entries[&runner];
    if !entry.input.capabilities.iter().any(|c|c==factory_protocol::project_checks::CAPABILITY) {return invalid();}
    let registration=entry.registration;
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.claim_project_check(runner,registration)).await
}

pub(super) async fn validation_update(State(app): State<App>,Path((runner,id)): Path<(RunnerId,RequestId)>,
    headers: HeaderMap,Json(input): Json<factory_protocol::project_checks::Update>) -> Response {
    let registry=match runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let registration=registry.entries[&runner].registration;
    let store=app.store.clone();
    db_call(id,move ||store.update_project_check(runner,registration,id,input)).await
}

pub(super) async fn engineer_publication(State(app): State<App>,Path((runner,project)): Path<(RunnerId,ProjectId)>,
    headers: HeaderMap,Query(source): Query<factory_protocol::project_checks::PublicationSource>) -> Response {
    let _guard=match runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.engineer_publication_at_source(runner,project,source)).await
}

pub(super) async fn publish_engineer(State(app): State<App>,Path((runner,project)): Path<(RunnerId,ProjectId)>,
    headers: HeaderMap,Query(input): Query<factory_protocol::project_checks::Publish>,body: Body) -> Response {
    let _guard=match runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let bundle=match crate::project_sync_routes::integration_bundle(body).await {Ok(path)=>path,Err(e)=>return db_error(e,RequestId::new())};
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.publish_engineer(runner,project,input,&bundle)).await
}

pub(super) async fn engineer_publication_error(State(app): State<App>,Path((runner,project)): Path<(RunnerId,ProjectId)>,
    headers: HeaderMap,Json(input): Json<factory_protocol::project_checks::PublicationError>) -> Response {
    let _guard=match runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.engineer_publication_error(runner,project,input)).await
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
        if body.log.len() > 64*1024-1024 || body.checkout.as_ref().is_some_and(|(hash,_)| !store::releases::valid_object(hash)) {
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
    db_call(RequestId::new(), move || {
        store.update_release(runner, registration, id, body)
    })
    .await
}
