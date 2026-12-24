use super::*;
async fn collect_bundle(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
    owner: Option<(RunnerId,CommandId)>,
) -> Result<(axum::body::Bytes,tokio::sync::OwnedSemaphorePermit),Response> {
    collect_bundle_with_limits(body,budget,limit,std::time::Duration::from_secs(30),
        std::time::Duration::from_secs(300),owner).await
}

#[cfg(test)]
async fn collect_bundle_with_idle(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
    idle: std::time::Duration,
) -> Result<(axum::body::Bytes,tokio::sync::OwnedSemaphorePermit),Response> {
    collect_bundle_with_limits(body,budget,limit,idle,std::time::Duration::from_secs(300),None).await
}

async fn collect_bundle_with_limits(
    body: axum::body::Body,
    budget: Arc<tokio::sync::Semaphore>,
    limit: usize,
    idle: std::time::Duration,
    total: std::time::Duration,
    owner: Option<(RunnerId,CommandId)>,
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
    eprintln!("snapshot_upload phase=receiving owner={owner:?}");
    let deadline=tokio::time::Instant::now()+total;
    let mut stream=body.into_data_stream();
    let mut bytes=bytes::BytesMut::new();
    loop {
        let next=tokio::time::timeout_at(deadline, tokio::time::timeout(idle,stream.next())).await;
        let next=match next {
            Ok(next) => next,
            Err(_) => {
                eprintln!("snapshot_upload phase=transfer_timeout owner={owner:?} bytes={}",bytes.len());
                return Err(error(StatusCode::REQUEST_TIMEOUT,ErrorCode::InvalidRequest,
                    "Snapshot upload exceeded the 300-second transfer limit; retry this upload"));
            },
        };
        let chunk=match next {
            Ok(Some(Ok(chunk))) => chunk,
            Ok(None) => break,
            Ok(Some(Err(cause))) => {
                eprintln!("snapshot_upload phase=receive_failed owner={owner:?} bytes={} cause={cause:?}",bytes.len());
                return Err(error(StatusCode::BAD_REQUEST,ErrorCode::InvalidRequest,
                    &format!("Snapshot upload connection failed: {cause}; retry this upload")));
            },
            Err(_) => {
                eprintln!("snapshot_upload phase=idle_timeout owner={owner:?} bytes={}",bytes.len());
                return Err(error(StatusCode::REQUEST_TIMEOUT,ErrorCode::InvalidRequest,
                    "Snapshot upload made no progress for 30 seconds; retry this upload"));
            },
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
pub(super) async fn receipt(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<Epoch>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    if !guard.entries[&runner].input.capabilities.iter().any(|capability| capability == CHECKPOINT_CAPABILITY) {
        return error(StatusCode::CONFLICT,ErrorCode::WorkConflict,"Runner lacks checkpoint capability");
    }
    drop(guard);
    db_call(RequestId::new(), move ||
        app.store.snapshot_bundle_receipt(runner, id, query.epoch, query.snapshot.as_deref())).await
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
        app.bundle_uploads.clone(),CHECKPOINT_BUNDLE_LIMIT,Some((runner,id))).await {
        Ok(upload) => upload,
        Err(response) => return response,
    };
    let store = app.store.clone();
    eprintln!("snapshot_upload phase=database_queued runner={runner} command={id} bytes={}",bytes.len());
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
mod tests {
    use super::*;
    use futures_util::StreamExt;
    #[tokio::test]
    async fn stateless_bundle_budget_rejects_before_reading_and_releases_after_drop() {
        let budget=Arc::new(tokio::sync::Semaphore::new(1));
        let (bytes,permit)=collect_bundle(axum::body::Body::from("first"),budget.clone(),64,None).await.unwrap();
        assert_eq!(&bytes[..],b"first");
        let unread=futures_util::stream::poll_fn(|_| -> std::task::Poll<Option<Result<axum::body::Bytes,std::io::Error>>> {
            panic!("Busy uploads must not read or allocate their body")
        });
        let response=collect_bundle(axum::body::Body::from_stream(unread),budget.clone(),64,None).await.unwrap_err();
        assert_eq!(response.status(),StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[axum::http::header::RETRY_AFTER],"2");
        drop(permit);
        let (_,permit)=collect_bundle(axum::body::Body::from("retry"),budget.clone(),64,None).await.unwrap();
        drop(permit);
        let response=collect_bundle(axum::body::Body::from("too large"),budget.clone(),4,None).await.unwrap_err();
        assert_eq!(response.status(),StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(budget.available_permits(),1);
    }

    #[tokio::test]
    async fn stateless_cancelled_bundle_client_cannot_admit_another_running_database_upload() {
        let budget=Arc::new(tokio::sync::Semaphore::new(1));
        let (_,permit)=collect_bundle(axum::body::Body::empty(),budget.clone(),64,None).await.unwrap();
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
        let (bytes,permit)=collect_bundle(body,budget.clone(),13,None).await.unwrap();
        assert_eq!(&bytes[..],b"\0firstsecond\xff");
        drop(permit);
        let stalled=futures_util::stream::pending::<Result<axum::body::Bytes,std::io::Error>>();
        let response=collect_bundle_with_idle(axum::body::Body::from_stream(stalled),budget.clone(),
            64,std::time::Duration::ZERO).await.unwrap_err();
        assert_eq!(response.status(),StatusCode::REQUEST_TIMEOUT);
        assert_eq!(budget.available_permits(),1);
    }

    #[tokio::test]
    async fn stateless_bundle_trickling_and_aborted_uploads_automatically_readmit_retry() {
        let budget=Arc::new(tokio::sync::Semaphore::new(1));
        let trickle=futures_util::stream::unfold((),|()|async {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            Some((Ok::<_,std::io::Error>(axum::body::Bytes::from_static(b"x")),()))
        });
        let response=collect_bundle_with_limits(axum::body::Body::from_stream(trickle),
            budget.clone(),64,std::time::Duration::from_secs(1),
            std::time::Duration::from_millis(25),None).await.unwrap_err();
        assert_eq!(response.status(),StatusCode::REQUEST_TIMEOUT);
        assert_eq!(budget.available_permits(),1);
        let (entered,wait)=tokio::sync::oneshot::channel();
        let mut entered=Some(entered);
        let stalled=futures_util::stream::poll_fn(move |_| {
            if let Some(entered)=entered.take() {let _=entered.send(());}
            std::task::Poll::Pending::<Option<Result<axum::body::Bytes,std::io::Error>>>
        });
        let worker=tokio::spawn(collect_bundle(axum::body::Body::from_stream(stalled),budget.clone(),64,None));
        wait.await.unwrap();
        assert_eq!(budget.available_permits(),0);
        worker.abort();
        assert!(worker.await.unwrap_err().is_cancelled());
        let (_,permit)=collect_bundle(axum::body::Body::from("original journal bytes"),
            budget.clone(),64,None).await.unwrap();
        drop(permit);
        let failed=futures_util::stream::iter([Err::<axum::body::Bytes,_>(
            std::io::Error::new(std::io::ErrorKind::ConnectionReset,"peer reset fixture"))]);
        let response=collect_bundle(axum::body::Body::from_stream(failed),budget.clone(),64,None).await.unwrap_err();
        assert_eq!(response.status(),StatusCode::BAD_REQUEST);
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
            Arc::new(tokio::sync::Semaphore::new(1)),32*1024,None).await.unwrap();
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
    drop(guard);
    db_call(RequestId::new(), move || {
        store.runner_checkpoint(runner, id, query.epoch)
    })
    .await
}
