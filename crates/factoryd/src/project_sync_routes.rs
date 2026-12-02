use super::*;
use axum::body::Body;
use factory_protocol::project_sync as wire;
use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

pub(super) async fn list(State(app): State<App>, Path(id): Path<RunnerId>, headers: HeaderMap) -> Response {
    if let Err(e) = runner_access(&app, id, &headers).await { return *e; }
    db_call(RequestId::new(), move || app.store.sync_projects(id)).await
}

pub(super) async fn offer(State(app): State<App>, Path((id, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap, Query(input): Query<wire::Input>, body: Body) -> Response {
    if let Err(e) = runner_access(&app, id, &headers).await { return *e; }
    let request = RequestId::new();
    let mut stream = body.into_data_stream();
    let mut staged = None;
    loop {
        match tokio::time::timeout(std::time::Duration::from_secs(60), stream.next()).await {
            Ok(Some(Ok(chunk))) if chunk.is_empty() => continue,
            Ok(Some(Ok(chunk))) => {
                if staged.is_none() {
                    let Ok(file) = tempfile::NamedTempFile::new() else { return db_error(StoreError::Internal, request); };
                    let (file, path) = file.into_parts();
                    staged = Some((tokio::fs::File::from_std(file), path));
                }
                if staged.as_mut().unwrap().0.write_all(&chunk).await.is_err() {
                    return db_error(StoreError::Internal, request);
                }
            }
            Ok(None) => break,
            _ => return db_error(StoreError::Invalid("Unvollständiger Git-Bundle-Upload"), request),
        }
    }
    let bundle = if let Some((mut file, path)) = staged {
        if file.flush().await.is_err() { return db_error(StoreError::Internal, request); }
        drop(file);
        Some(path)
    } else { None };
    // A large upload may outlive the registration that started it.
    if let Err(e) = runner_access(&app, id, &headers).await { return *e; }
    db_call(request, move || app.store.sync_offer(id, project, input, bundle.as_deref())).await
}

pub(super) async fn download(State(app): State<App>, Path((id, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap, Query(input): Query<wire::Download>) -> Response {
    if let Err(e) = runner_access(&app, id, &headers).await { return *e; }
    match tokio::task::spawn_blocking(move || app.store.sync_download(project, &input.oid, input.from.as_deref())).await {
        Ok(Ok((dir, file, len))) => {
            let stream = ReaderStream::with_capacity(tokio::fs::File::from_std(file), 64 * 1024)
                .map(move |chunk| { let _keep_alive = &dir; chunk });
            ([(axum::http::header::CONTENT_LENGTH, len.to_string())], Body::from_stream(stream)).into_response()
        }
        Ok(Err(e)) => db_error(e, RequestId::new()),
        Err(_) => db_error(StoreError::Internal, RequestId::new()),
    }
}

pub(super) async fn ack(State(app): State<App>, Path((id, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap, Json(input): Json<wire::Input>) -> Response {
    if let Err(e) = runner_access(&app, id, &headers).await { return *e; }
    db_call(RequestId::new(), move || app.store.sync_report(id, project, &input.oid, input.error.as_deref())).await
}

pub(super) async fn activity(State(app): State<App>, Path((id, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap, Json(input): Json<wire::Activity>) -> Response {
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

pub(super) async fn resolve(State(app): State<App>, Path(id): Path<ProjectId>, Json(input): Json<wire::Resolve>) -> Response {
    db_call(RequestId::new(), move || app.store.resolve_sync(id, input)).await
}

pub(super) async fn repair(State(app): State<App>, Path(id): Path<ProjectId>, Json(input): Json<wire::Repair>) -> Response {
    {
        let registry = app.registry.read().await;
        if input.runners.iter().any(|runner| registry.entries.get(runner).is_some_and(|entry|
            !entry.input.capabilities.iter().any(|cap| cap == wire::REPAIR_CAPABILITY)))
        {
            return db_error(StoreError::Invalid("Runner zuerst aktualisieren; diese Version unterstützt keine sichere Sync-Reparatur"), input.request_id);
        }
    }
    db_call(input.request_id, move || app.store.repair_sync(id, input)).await
}

pub(super) async fn repair_receipt(State(app): State<App>, Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap, Json(input): Json<wire::RepairReceipt>) -> Response {
    if let Err(e) = runner_access(&app, runner, &headers).await { return *e; }
    db_call(input.request_id, move || app.store.complete_sync_repair(runner, project, input)).await
}
