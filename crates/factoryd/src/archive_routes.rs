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
        return invalid_request("Invalid archive batch");
    };
    let store = app.store.clone();
    drop(guard);
    let response = db_call(RequestId::new(), move || {
        store.report_archive(runner, id, body)
    })
    .await;
    response
}
pub(super) async fn statistics_source(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<factory_protocol::statistics::ReportNativeStatistics>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.report_native_statistics(runner, id, body),
    )
    .await
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/archive_routes/support/stateless_prepared_deletion_returns_a_distinct_import_fence.rs"));
#[derive(serde::Deserialize)]
pub(super) struct StatisticsPaths {
    ownership_epoch: u64,
    #[serde(default)]
    after: String,
    through: Option<u64>,
    #[serde(default)]
    wait_seconds: u8,
}
pub(super) async fn statistics_paths(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    axum::Extension(principal): axum::Extension<Principal>,
    headers: HeaderMap,
    Query(query): Query<StatisticsPaths>,
) -> Response {
    crate::runner_queue::receive(
        &app,
        runner,
        &headers,
        principal,
        crate::runner_queue::Wait {
            wait_seconds: query.wait_seconds,
        },
        "statistics",
        move |store| {
            Ok((
                store.native_statistics_paths(
                    runner,
                    id,
                    query.ownership_epoch,
                    &query.after,
                    query.through,
                )?,
                None,
            ))
        },
        |page: &factory_protocol::statistics::NativeStatisticsPaths| page.ready,
    )
    .await
}

#[derive(serde::Deserialize)]
pub(super) struct SubagentsQuery {
    after: Option<String>,
    before: Option<u64>,
}

pub(super) async fn subagents(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    Query(query): Query<SubagentsQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.subagents(id, query.after)
    })
    .await
}

pub(super) async fn subagent_window(
    State(app): State<App>,
    Path((id, child)): Path<(CommandId, String)>,
    Query(query): Query<SubagentsQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.subagent_window(id, &child, query.before)
    })
    .await
}

pub(super) async fn write_subagent(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<factory_protocol::subagents::ReportSubagent>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.report_subagent(runner, id, body),
    )
    .await
}

pub(super) async fn navigation(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<factory_protocol::subagents::NavigationReport>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.report_navigation(runner, id, body),
    )
    .await
}
pub(super) async fn navigation_inventory(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    Json(body): Json<factory_protocol::subagents::NavigationInventory>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.navigation_inventory(runner, body),
    )
    .await
}

#[derive(serde::Deserialize)]
pub(super) struct NavigationQuery {
    ownership_epoch: u64,
}
pub(super) async fn navigation_cache(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Query(query): Query<NavigationQuery>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || {
            app.store
                .navigation_cache(runner, id, query.ownership_epoch)
        },
    )
    .await
}

pub(super) async fn shell(
    State(app): State<App>,
    Path((id, shell)): Path<(CommandId, String)>,
) -> Response {
    db_call(RequestId::new(), move || app.store.native_shell(id, &shell)).await
}

pub(super) async fn scan_subagent(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<factory_protocol::subagents::SubagentScanPage>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.scan_subagent(runner, id, body),
    )
    .await
}

pub(super) async fn write_subagent_asset(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    Json(body): Json<factory_protocol::subagents::SubagentAssetChunk>,
) -> Response {
    runner_db_call(
        &app.registry,
        runner,
        &headers,
        RequestId::new(),
        move || app.store.report_subagent_asset(runner, id, body),
    )
    .await
}

pub(super) async fn subagent_asset_chunk(
    State(app): State<App>,
    Path((root, sha, offset)): Path<(CommandId, String, u64)>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.subagent_asset_chunk(root, &sha, offset)
    })
    .await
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
        return invalid_request("Invalid archive file chunk");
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
    supplement_only: u8,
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
    let header = factory_core::conversation_order::BODY_HEADER;
    if headers.get(header).is_some_and(|v| v == "1") {
        let mut response = db_call(RequestId::new(), move || {
            store.archive_inventory(runner, id, query.ownership_epoch)
        })
        .await;
        response
            .headers_mut()
            .insert(header, axum::http::HeaderValue::from_static("1"));
        return response;
    }
    let response = db_call(RequestId::new(), move || {
        store.archive_page(
            id,
            query.after,
            query.through_revision,
            Some((runner, query.ownership_epoch)),
            query.supplement_only == 1,
        )
    })
    .await;
    response
}
