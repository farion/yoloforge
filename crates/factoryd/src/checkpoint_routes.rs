use super::*;
async fn collect_bundle(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
) -> Result<(axum::body::Bytes,tokio::sync::OwnedSemaphorePermit),Response> {
    collect_bundle_with_idle(body,budget,limit,std::time::Duration::from_secs(30)).await
}

async fn collect_bundle_with_idle(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
    idle: std::time::Duration,
) -> Result<(axum::body::Bytes,tokio::sync::OwnedSemaphorePermit),Response> {
    use futures_util::StreamExt;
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
    // Collecting a BufList of zero-copy HTTP frames pins each frame's much
    // larger shared receive allocation. Copy each chunk into one bounded buffer
    // and release its receive allocation immediately; freeze needs no final copy.
    let mut stream=body.into_data_stream();
    let mut bytes=bytes::BytesMut::new();
    loop {
        let chunk=match tokio::time::timeout(idle,stream.next()).await {
            Ok(Some(Ok(chunk))) => chunk,
            Ok(None) => break,
            Ok(Some(Err(_))) => return Err(error(StatusCode::BAD_REQUEST,ErrorCode::InvalidRequest,
                "Snapshot upload connection failed; retry this upload")),
            Err(_) => return Err(error(StatusCode::REQUEST_TIMEOUT,ErrorCode::InvalidRequest,
                "Snapshot upload made no progress for 30 seconds; retry this upload")),
        };
        if chunk.len()>limit.saturating_sub(bytes.len()) {
            return Err(error(StatusCode::PAYLOAD_TOO_LARGE,ErrorCode::InvalidRequest,
                "Snapshot bundle exceeds the 64 MiB limit"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((bytes.freeze(),permit))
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
    use futures_util::StreamExt;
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

    #[tokio::test]
    async fn stateless_bundle_chunks_preserve_bytes_and_stalled_uploads_release_admission() {
        let budget=Arc::new(tokio::sync::Semaphore::new(1));
        let chunks=[Ok::<_,std::io::Error>(axum::body::Bytes::from_static(b"\0first")),
            Ok(axum::body::Bytes::from_static(b"second\xff"))];
        let body=axum::body::Body::from_stream(futures_util::stream::iter(chunks));
        let (bytes,permit)=collect_bundle(body,budget.clone(),13).await.unwrap();
        assert_eq!(&bytes[..],b"\0firstsecond\xff");
        drop(permit);
        let stalled=futures_util::stream::pending::<Result<axum::body::Bytes,std::io::Error>>();
        let response=collect_bundle_with_idle(axum::body::Body::from_stream(stalled),budget.clone(),
            64,std::time::Duration::ZERO).await.unwrap_err();
        assert_eq!(response.status(),StatusCode::REQUEST_TIMEOUT);
        assert_eq!(budget.available_permits(),1);
    }

    #[tokio::test]
    async fn stateless_bundle_collection_releases_oversized_http_frame_owners_per_chunk() {
        use std::sync::atomic::{AtomicUsize,Ordering};
        struct Frame { data:Vec<u8>, live:Arc<AtomicUsize> }
        impl AsRef<[u8]> for Frame {
            fn as_ref(&self)->&[u8] {&self.data}
        }
        impl Drop for Frame {
            fn drop(&mut self) {self.live.fetch_sub(1,Ordering::SeqCst);}
        }
        let live=Arc::new(AtomicUsize::new(0));
        let observed=live.clone();
        let chunks=futures_util::stream::iter(0..32u8).map(move |value| {
            assert_eq!(observed.load(Ordering::SeqCst),0,"Previous receive allocation is still pinned");
            observed.fetch_add(1,Ordering::SeqCst);
            let bytes=bytes::Bytes::from_owner(Frame {
                data:vec![value;64*1024],live:observed.clone(),
            });
            Ok::<_,std::io::Error>(bytes.slice(..1024))
        });
        let (bytes,_permit)=collect_bundle(axum::body::Body::from_stream(chunks),
            Arc::new(tokio::sync::Semaphore::new(1)),32*1024).await.unwrap();
        assert_eq!(live.load(Ordering::SeqCst),0);
        for (index,chunk) in bytes.chunks_exact(1024).enumerate() {
            assert!(chunk.iter().all(|value|usize::from(*value)==index));
        }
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
