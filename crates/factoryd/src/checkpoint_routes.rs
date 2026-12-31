use super::*;
async fn collect_bundle(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
    owner: Option<(RunnerId, CommandId)>,
) -> Result<(axum::body::Bytes, tokio::sync::OwnedSemaphorePermit), Response> {
    collect_bundle_with_limits(
        body,
        budget,
        limit,
        std::time::Duration::from_secs(30),
        std::time::Duration::from_secs(300),
        owner,
    )
    .await
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/checkpoint_routes/support/collect_bundle_with_idle.rs"
));

async fn collect_bundle_with_limits(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
    idle: std::time::Duration,
    total: std::time::Duration,
    owner: Option<(RunnerId, CommandId)>,
) -> Result<(axum::body::Bytes, tokio::sync::OwnedSemaphorePermit), Response> {
    use futures_util::StreamExt;
    let permit = budget.try_acquire_owned().map_err(|_| {
        let mut response = error(
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::Internal,
            "Snapshot upload capacity busy; retry this upload",
        );
        response.headers_mut().insert(
            axum::http::header::RETRY_AFTER,
            axum::http::HeaderValue::from_static("2"),
        );
        // Do not drain a rejected multi-MiB HTTP/1 body just to reuse its socket.
        response.headers_mut().insert(
            axum::http::header::CONNECTION,
            axum::http::HeaderValue::from_static("close"),
        );
        response
    })?;
    // Collecting a BufList of zero-copy HTTP frames pins each frame's much
    // larger shared receive allocation. Copy each chunk into one bounded buffer
    // and release its receive allocation immediately; freeze needs no final copy.
    eprintln!("snapshot_upload phase=receiving owner={owner:?}");
    let deadline = tokio::time::Instant::now() + total;
    let mut stream = body.into_data_stream();
    let mut bytes = bytes::BytesMut::new();
    loop {
        let next =
            tokio::time::timeout_at(deadline, tokio::time::timeout(idle, stream.next())).await;
        let next = match next {
            Ok(next) => next,
            Err(_) => {
                eprintln!(
                    "snapshot_upload phase=transfer_timeout owner={owner:?} bytes={}",
                    bytes.len()
                );
                return Err(error(
                    StatusCode::REQUEST_TIMEOUT,
                    ErrorCode::InvalidRequest,
                    "Snapshot upload exceeded the 300-second transfer limit; retry this upload",
                ));
            }
        };
        let chunk = match next {
            Ok(Some(Ok(chunk))) => chunk,
            Ok(None) => break,
            Ok(Some(Err(cause))) => {
                eprintln!(
                    "snapshot_upload phase=receive_failed owner={owner:?} bytes={} cause={cause:?}",
                    bytes.len()
                );
                return Err(error(
                    StatusCode::BAD_REQUEST,
                    ErrorCode::InvalidRequest,
                    &format!("Snapshot upload connection failed: {cause}; retry this upload"),
                ));
            }
            Err(_) => {
                eprintln!(
                    "snapshot_upload phase=idle_timeout owner={owner:?} bytes={}",
                    bytes.len()
                );
                return Err(error(
                    StatusCode::REQUEST_TIMEOUT,
                    ErrorCode::InvalidRequest,
                    "Snapshot upload made no progress for 30 seconds; retry this upload",
                ));
            }
        };
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(error(
                StatusCode::PAYLOAD_TOO_LARGE,
                ErrorCode::InvalidRequest,
                "Snapshot bundle exceeds the 64 MiB limit",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((bytes.freeze(), permit))
}

pub(super) async fn read(State(app): State<App>, Path(id): Path<CommandId>) -> Response {
    db_call(RequestId::new(), move || app.store.checkpoint(id)).await
}
#[derive(serde::Deserialize)]
pub(super) struct Epoch {
    epoch: u64,
    snapshot: Option<String>,
}
async fn checkpoint_access(
    registry: &RwLock<Registry>,
    runner: RunnerId,
    headers: &HeaderMap,
) -> Result<(), Response> {
    let guard = require_runner_capability(
        registry,
        runner,
        headers,
        CHECKPOINT_CAPABILITY,
        "Runner lacks checkpoint capability",
    )
    .await?;
    drop(guard);
    Ok(())
}

pub(super) async fn receipt(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<Epoch>,
) -> Response {
    if let Err(response) = checkpoint_access(&app.registry, runner, &headers).await {
        return response;
    }
    db_call(RequestId::new(), move || {
        app.store
            .snapshot_bundle_receipt(runner, id, query.epoch, query.snapshot.as_deref())
    })
    .await
}
pub(super) async fn handoff(
    State(app): State<App>,
    Path(id): Path<StreamId>,
    body: Result<Json<HandoffStream>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return invalid_request("Invalid handoff");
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
    if let Err(response) = checkpoint_access(&app.registry, runner, &headers).await {
        return response;
    }
    // Never collect many 64-MiB bodies behind the serialized PostgreSQL writer.
    // Rejected uploads are retried by the runner with their existing identity.
    let (bytes, permit) = match collect_bundle(
        request.into_body(),
        app.bundle_uploads.clone(),
        CHECKPOINT_BUNDLE_LIMIT,
        Some((runner, id)),
    )
    .await
    {
        Ok(upload) => upload,
        Err(response) => return response,
    };
    let store = app.store.clone();
    eprintln!(
        "snapshot_upload phase=database_queued runner={runner} command={id} bytes={}",
        bytes.len()
    );
    db_call(RequestId::new(), move || {
        // The worker owns admission even if the HTTP client disconnects.
        let _permit = permit;
        let started=std::time::Instant::now();
        eprintln!("snapshot_upload phase=database_started runner={runner} command={id}");
        let result=store.upload_snapshot_bytes(runner, id, query.epoch, query.snapshot.as_deref(), bytes);
        eprintln!("snapshot_upload phase=database_finished runner={runner} command={id} elapsed_ms={} result={result:?}",
            started.elapsed().as_millis());
        result
    })
    .await
}

#[cfg(test)]
#[path = "../tests/unit/checkpoint_routes/tests.rs"]
mod tests;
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
    drop(_guard);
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
    let guard = match require_runner_capability(
        &app.registry,
        runner,
        &headers,
        CHECKPOINT_CAPABILITY,
        "Runner lacks checkpoint capability",
    )
    .await
    {
        Ok(guard) => guard,
        Err(response) => return response,
    };
    let store = app.store.clone();
    drop(guard);
    db_call(RequestId::new(), move || {
        store.runner_checkpoint(runner, id, query.epoch)
    })
    .await
}
