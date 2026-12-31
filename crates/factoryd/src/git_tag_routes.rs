//! Dedicated background sync transport, separate from frontend view loading.
use super::*;
use axum::body::Body;
use factory_protocol::project_sync::{TagDownload, Tags};

pub(super) async fn list(State(app): State<App>, Path(project): Path<ProjectId>) -> Response {
    db_call(RequestId::new(), move || app.store.git_tags(project)).await
}

pub(super) async fn upload(
    State(_app): State<App>,
    Path(_project): Path<ProjectId>,
    _body: Body,
) -> Response {
    crate::project_sync_routes::git_upgrade_required()
}

pub(super) async fn download(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Json(selected): Json<TagDownload>,
) -> Response {
    let _ = (app, project, selected);
    crate::project_sync_routes::git_upgrade_required()
}

pub(super) async fn publish(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Json(tags): Json<Tags>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.publish_git_tags(project, tags)
    })
    .await
}

pub(super) async fn runner_list(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = runner_access(&app, runner, &headers).await {
        return *error;
    }
    list(State(app), Path(project)).await
}
pub(super) async fn runner_upload(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(error) = runner_access(&app, runner, &headers).await {
        return *error;
    }
    let _ = (project, body);
    crate::project_sync_routes::git_upgrade_required()
}
pub(super) async fn runner_download(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    selected: Json<TagDownload>,
) -> Response {
    if let Err(error) = runner_access(&app, runner, &headers).await {
        return *error;
    }
    download(State(app), Path(project), selected).await
}
pub(super) async fn runner_publish(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    tags: Json<Tags>,
) -> Response {
    if let Err(error) = runner_access(&app, runner, &headers).await {
        return *error;
    }
    publish(State(app), Path(project), tags).await
}
