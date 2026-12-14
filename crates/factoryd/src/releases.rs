use super::*;
use axum::body::Body;
use factory_protocol::releases::*;
use std::time::Duration;
use tokio::sync::oneshot;

pub(super) type Runners = BTreeMap<RunnerId, Listening>;

pub(super) struct Listening {
    registration: RegistrationId,
    observations: Vec<Observation>,
    sender: oneshot::Sender<Job>,
}

fn available(registry: &Registry, runners: &Runners, project: ProjectId) -> Vec<AvailableRunner> {
    runners
        .iter()
        .filter_map(|(id, listening)| {
            let entry = registry.entries.get(id)?;
            if listening.sender.is_closed()
                || entry.registration != listening.registration
                || entry.seen.elapsed() >= UNREACHABLE_AFTER
            {
                return None;
            }
            let observation = listening
                .observations
                .iter()
                .find(|o| o.checkout.project == project)?;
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

pub(super) async fn overview(State(app): State<App>, Path(project): Path<ProjectId>) -> Response {
    let runners = app.releases.lock().await;
    let registry = app.registry.read().await;
    let choices = available(&registry, &runners, project);
    drop(registry);
    drop(runners);
    db_call(RequestId::new(), move || {
        app.store.expire_releases()?;
        app.store.release_overview(project, choices)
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
    let request = body.request_id;
    let mut listeners = app.releases.lock().await;
    let registry = app.registry.read().await;
    let candidates = available(&registry, &listeners, project)
        .into_iter()
        .filter_map(|r| Some((listeners.get(&r.id)?.registration, r)))
        .collect();
    let store = app.store.clone();
    match tokio::task::spawn_blocking(move || {
        store.expire_releases()?;
        store.start_release(project, &body, candidates)
    })
    .await
    {
        Ok(Ok((release, dispatch))) => {
            if let Some((registration, job)) = dispatch {
                if listeners
                    .remove(&release.runner)
                    .is_none_or(|slot| slot.sender.send(job).is_err())
                {
                    let store = app.store.clone();
                    let runner = release.runner;
                    return db_call(request, move || {
                        store.update_release(
                            runner,
                            registration,
                            request,
                            Update {
                                log: "Runner disconnected before accepting the release.\n".into(),
                                finish: Some(Status::Failed),
                                ..Default::default()
                            },
                        )?;
                        Ok(store.release_detail(project, request)?.release)
                    })
                    .await;
                }
            }
            Json(release).into_response()
        }
        Ok(Err(e)) => db_error(e, request),
        Err(_) => db_error(StoreError::Internal, request),
    }
}

pub(super) async fn detail(
    State(app): State<App>,
    Path((project, id)): Path<(ProjectId, RequestId)>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.expire_releases()?;
        app.store.release_detail(project, id)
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

pub(super) async fn agent(State(app): State<App>, Path(project): Path<ProjectId>) -> Response {
    let runners = app.releases.lock().await;
    let registry = app.registry.read().await;
    let candidates = available(&registry, &runners, project)
        .into_iter()
        .filter(|r| r.agent_ready)
        .collect();
    drop(registry);
    drop(runners);
    db_call(RequestId::new(), move || {
        app.store.release_agent(project, candidates)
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
    let supports_checks=entry.input.capabilities.iter().any(|c|c==factory_protocol::project_checks::CAPABILITY);
    if supports_checks {
        let observations=observations.clone();
        let choices=observations.iter().map(|o|AvailableRunner {id:runner,name:entry.input.name.clone(),checks:o.checks.clone(),
            agent_ready:matches!(entry.input.opencode,OpenCodeStatus::Ready {..}),
            checkout:o.checkout.clone(),configuration:o.configuration.clone()}).collect::<Vec<_>>();
        let store=app.store.clone();
        // Never hold the registry/listener locks while admitting agent work.
        drop(registry);
        drop(listeners);
        let _=tokio::task::spawn_blocking(move || -> std::result::Result<(),StoreError> {
            for (observation,choice) in observations.into_iter().zip(choices) {
                store.integrator_observe(observation.checkout.project,choice,&observation.checks)?;
            }
            Ok(())
        }).await;
        listeners=app.releases.lock().await;
        let registry=app.registry.read().await;
        if registry.entries.get(&runner).is_none_or(|entry|entry.registration!=registration) {return invalid();}
    } else {drop(registry);}
    let (sender, mut receiver) = oneshot::channel();
    listeners.retain(|_, slot| !slot.sender.is_closed());
    listeners.insert(
        runner,
        Listening {
            registration,
            observations,
            sender,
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
        let choices=available(&registry,&listeners,project);
        let Some(definition)=choices.iter().find_map(|r|match &r.configuration {
            Configuration::Ready(definition)=>Some(definition.clone()),_=>None,
        }) else {continue;};
        let candidates=choices.into_iter().filter_map(|r|Some((listeners.get(&r.id)?.registration,r))).collect();
        let store=app.store.clone();
        let result=tokio::task::spawn_blocking(move || {
            let Some(request)=store.engineer_release_request(project,&definition)? else {return Ok(None);};
            store.start_release(project,&request,candidates).map(Some)
        }).await;
        if let Ok(Ok(Some((release,Some((_,job))))))=result {
            if let Some(slot)=listeners.remove(&release.runner) {let _=slot.sender.send(job);}
        }
    }
}

#[derive(serde::Deserialize)]
pub(super) struct ValidationRunQuery {
    run: Option<RequestId>,
}

pub(super) async fn validation_runs(State(app): State<App>,Path(project): Path<ProjectId>,
    Query(query): Query<ValidationRunQuery>) -> Response {
    db_call(RequestId::new(),move ||app.store.project_check_runs(project,query.run)).await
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
    headers: HeaderMap) -> Response {
    let _guard=match runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.engineer_publication(runner,project)).await
}

pub(super) async fn publish_engineer(State(app): State<App>,Path((runner,project)): Path<(RunnerId,ProjectId)>,
    headers: HeaderMap,Query(input): Query<factory_protocol::project_checks::Publish>,body: Body) -> Response {
    let _guard=match runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let bundle=match crate::project_sync_routes::integration_bundle(body).await {Ok(path)=>path,Err(e)=>return db_error(e,RequestId::new())};
    let store=app.store.clone();
    db_call(RequestId::new(),move ||store.publish_engineer(runner,project,input,&bundle)).await
}

pub(super) async fn update(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    body: Result<Json<factory_protocol::releases::Update>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid();
    };
    let registry = match runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let registration = registry.entries[&runner].registration;
    let store = app.store.clone();
    db_call(RequestId::new(), move || {
        store.update_release(runner, registration, id, body)
    })
    .await
}
