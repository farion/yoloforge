use super::*;
#[derive(serde::Deserialize)]
pub(super) struct Cursor {
    #[serde(default)]
    after: u64,
    through_revision: Option<u64>,
}
pub(super) async fn read(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    Query(query): Query<Cursor>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.archive(id, query.after, query.through_revision)
    })
    .await
}
pub(super) async fn write(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<ReportArchive>, JsonRejection>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid archive batch",
        );
    };
    let store = app.store.clone();
    drop(guard);
    let response = db_call(RequestId::new(), move || {
        store.report_archive(runner, id, body)
    })
    .await;
    response
}
pub(super) async fn pending_order(State(app):State<App>,Path(runner):Path<RunnerId>,headers:HeaderMap)->Response {
    let _guard=match work_routes::runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    // Compatibility for older Runners: the repair queue has been retired.
    // Beyond runner authentication, no store lease or history query is needed.
    Json(Option::<factory_core::conversation_order::ArchiveOrderRepair>::None).into_response()
}
pub(super) async fn report_order(State(app):State<App>,Path((runner,id)):Path<(RunnerId,CommandId)>,
    headers:HeaderMap,Json(body):Json<factory_core::conversation_order::ArchiveOrderReport>)->Response {
    let _guard=match work_routes::runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    // An in-flight legacy report must not rewrite a now-stable archive.
    let _=(id,body);
    Json(true).into_response()
}
pub(super) async fn statistics_source(State(app):State<App>,Path((runner,id)):Path<(RunnerId,CommandId)>,
    headers:HeaderMap,Json(body):Json<factory_protocol::statistics::ReportNativeStatistics>)->Response {
    let guard=match work_routes::runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let store=app.store.clone();
    drop(guard);
    let response=db_call(RequestId::new(),move||store.report_native_statistics(runner,id,body)).await;
    response
}

#[tokio::test]
async fn stateless_prepared_deletion_returns_a_distinct_import_fence() {
    let response=db_error(StoreError::SessionPurging,RequestId::new());
    assert_eq!(response.status(),StatusCode::CONFLICT);
    let body=axum::body::to_bytes(response.into_body(),4096).await.unwrap();
    let error:ApiError=serde_json::from_slice(&body).unwrap();
    assert_eq!(error.code,ErrorCode::SessionPurging);
    assert!(error.message.contains("stop historical imports"));
}
#[derive(serde::Deserialize)]
pub(super) struct StatisticsPaths { ownership_epoch:u64,#[serde(default)] after:String }
pub(super) async fn statistics_paths(State(app):State<App>,Path((runner,id)):Path<(RunnerId,CommandId)>,
    headers:HeaderMap,Query(query):Query<StatisticsPaths>)->Response {
    let guard=match work_routes::runner_access(&app,runner,&headers).await {Ok(g)=>g,Err(e)=>return *e};
    let store=app.store.clone();
    drop(guard);
    let response=db_call(RequestId::new(),move||store.native_statistics_paths(runner,id,query.ownership_epoch,&query.after)).await;
    response
}

#[derive(serde::Deserialize)]
pub(super) struct SubagentsQuery { after: Option<String>, before: Option<u64> }

pub(super) async fn subagents(State(app): State<App>, Path(id): Path<CommandId>, Query(query): Query<SubagentsQuery>) -> Response {
    db_call(RequestId::new(), move || app.store.subagents(id, query.after)).await
}

pub(super) async fn subagent_window(State(app): State<App>, Path((id, child)): Path<(CommandId,String)>,
    Query(query): Query<SubagentsQuery>) -> Response {
    db_call(RequestId::new(), move || app.store.subagent_window(id,&child,query.before)).await
}

pub(super) async fn write_subagent(State(app): State<App>, Path((runner,id)): Path<(RunnerId,CommandId)>, headers: HeaderMap,
    Json(body): Json<factory_protocol::subagents::ReportSubagent>) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await { Ok(g) => g, Err(e) => return *e };
    let store = app.store.clone();
    drop(guard);
    let response = db_call(RequestId::new(), move || store.report_subagent(runner,id,body)).await;
    response
}

pub(super) async fn scan_subagent(State(app): State<App>, Path((runner,id)): Path<(RunnerId,CommandId)>, headers: HeaderMap,
    Json(body): Json<factory_protocol::subagents::SubagentScanPage>) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await { Ok(g) => g, Err(e) => return *e };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.scan_subagent(runner,id,body)).await
}

pub(super) async fn write_subagent_asset(State(app): State<App>, Path((runner,id)): Path<(RunnerId,CommandId)>, headers: HeaderMap,
    Json(body): Json<factory_protocol::subagents::SubagentAssetChunk>) -> Response {
    let _guard = match work_routes::runner_access(&app, runner, &headers).await { Ok(g) => g, Err(e) => return *e };
    let store = app.store.clone();
    drop(_guard);
    db_call(RequestId::new(), move || store.report_subagent_asset(runner,id,body)).await
}

pub(super) async fn subagent_asset_chunk(State(app): State<App>, Path((root,sha,offset)): Path<(CommandId,String,u64)>) -> Response {
    db_call(RequestId::new(),move || app.store.subagent_asset_chunk(root,&sha,offset)).await
}

pub(super) async fn files(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    Query(query): Query<Cursor>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.archive_blobs(id, query.through_revision)
    })
    .await
}
pub(super) async fn file_chunk(
    State(app): State<App>,
    Path((id, hash, offset)): Path<(CommandId, String, u64)>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.archive_blob_chunk(id, &hash, offset)
    })
    .await
}
pub(super) async fn write_file(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<ReportArchiveBlob>, JsonRejection>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid archive file chunk",
        );
    };
    let store = app.store.clone();
    drop(guard);
    let response = db_call(RequestId::new(), move || {
        store.report_archive_blob(runner, id, body)
    })
    .await;
    response
}
#[derive(serde::Deserialize)]
pub(super) struct RunnerCursor {
    ownership_epoch: u64,
    #[serde(default)]
    after: u64,
    through_revision: Option<u64>,
}
pub(super) async fn runner_read(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<RunnerCursor>,
) -> Response {
    let guard = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let store = app.store.clone();
    drop(guard);
    let response = db_call(RequestId::new(), move || {
        store.require_archive_access(runner, id, query.ownership_epoch)?;
        store.archive(id, query.after, query.through_revision)
    })
    .await;
    response
}
