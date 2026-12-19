use super::*;
async fn collect_bundle(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
) -> Result<(axum::body::Bytes,tokio::sync::OwnedSemaphorePermit),Response> {
    let permit=budget.try_acquire_owned().map_err(|_| {
        let mut response=error(StatusCode::SERVICE_UNAVAILABLE,ErrorCode::Internal,
            "Snapshot upload capacity busy; retry this upload");
        response.headers_mut().insert(axum::http::header::RETRY_AFTER,
            axum::http::HeaderValue::from_static("2"));
        // Do not drain a rejected multi-MiB HTTP/1 body just to reuse its socket.
        response.headers_mut().insert(axum::http::header::CONNECTION,
            axum::http::HeaderValue::from_static("close"));
        response
    })?;
    let bytes=axum::body::to_bytes(body,limit).await.map_err(|_|error(
        StatusCode::PAYLOAD_TOO_LARGE,ErrorCode::InvalidRequest,
        "Cannot read snapshot bundle within the 64 MiB limit"))?;
    Ok((bytes,permit))
}

pub(super) async fn read(State(app): State<App>, Path(id): Path<CommandId>) -> Response {
    db_call(RequestId::new(), move || app.store.checkpoint(id)).await
}
#[derive(serde::Deserialize)]
pub(super) struct Epoch {
    epoch: u64,
    snapshot: Option<String>,
}
pub(super) async fn handoff(
    State(app): State<App>,
    Path(id): Path<StreamId>,
    body: Result<Json<HandoffStream>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid handoff",
        );
    };
    db_call(body.request_id, move || app.store.handoff(id, body)).await
}
pub(super) async fn upload(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<Epoch>,
    request: axum::extract::Request,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == CHECKPOINT_CAPABILITY)
    {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Runner lacks checkpoint capability",
        );
    }
    drop(guard);
    // Never collect many 64-MiB bodies behind the serialized PostgreSQL writer.
    // Rejected uploads are retried by the runner with their existing identity.
    let (bytes,permit) = match collect_bundle(request.into_body(),
        app.bundle_uploads.clone(),CHECKPOINT_BUNDLE_LIMIT).await {
        Ok(upload) => upload,
        Err(response) => return response,
    };
    let store = app.store.clone();
    db_call(RequestId::new(), move || {
        // The worker owns admission even if the HTTP client disconnects.
        let _permit = permit;
        store.upload_snapshot_bytes(runner, id, query.epoch, query.snapshot.as_deref(), bytes)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn stateless_bundle_budget_rejects_before_reading_and_releases_after_drop() {
        let budget=Arc::new(tokio::sync::Semaphore::new(1));
        let (bytes,permit)=collect_bundle(axum::body::Body::from("first"),budget.clone(),64).await.unwrap();
        assert_eq!(&bytes[..],b"first");
        let unread=futures_util::stream::poll_fn(|_| -> std::task::Poll<Option<Result<axum::body::Bytes,std::io::Error>>> {
            panic!("Busy uploads must not read or allocate their body")
        });
        let response=collect_bundle(axum::body::Body::from_stream(unread),budget.clone(),64).await.unwrap_err();
        assert_eq!(response.status(),StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[axum::http::header::RETRY_AFTER],"2");
        drop(permit);
        let (_,permit)=collect_bundle(axum::body::Body::from("retry"),budget.clone(),64).await.unwrap();
        drop(permit);
        let response=collect_bundle(axum::body::Body::from("too large"),budget.clone(),4).await.unwrap_err();
        assert_eq!(response.status(),StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(budget.available_permits(),1);
    }

    #[tokio::test]
    async fn stateless_cancelled_bundle_client_cannot_admit_another_running_database_upload() {
        let budget=Arc::new(tokio::sync::Semaphore::new(1));
        let (_,permit)=collect_bundle(axum::body::Body::empty(),budget.clone(),64).await.unwrap();
        let (release,wait)=std::sync::mpsc::channel();
        let worker=tokio::task::spawn_blocking(move || {
            let _permit=permit;
            wait.recv().unwrap();
        });
        // Dropping a JoinHandle detaches the worker, just like an HTTP disconnect.
        drop(worker);
        assert_eq!(budget.available_permits(),0);
        release.send(()).unwrap();
        let _permit=budget.acquire().await.unwrap();
    }
}
pub(super) async fn download(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<Epoch>,
) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    match tokio::task::spawn_blocking(move || {
        store.download_checkpoint_bundle(runner, id, query.epoch)
    })
    .await
    {
        Ok(Ok(bytes)) => (
            [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
            bytes,
        )
            .into_response(),
        Ok(Err(StoreError::WorkConflict | StoreError::NotFound)) => error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Checkpoint unavailable for this command",
        ),
        _ => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::Internal,
            "Cannot read checkpoint bundle",
        ),
    }
}
pub(super) async fn runner_read(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<Epoch>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    if !guard.entries[&runner]
        .input
        .capabilities
        .iter()
        .any(|c| c == CHECKPOINT_CAPABILITY)
    {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Runner lacks checkpoint capability",
        );
    }
    let store = app.store.clone();
    db_call(RequestId::new(), move || {
        store.runner_checkpoint(runner, id, query.epoch)
    })
    .await
}
