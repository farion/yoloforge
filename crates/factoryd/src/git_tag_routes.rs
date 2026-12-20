//! Dedicated background sync transport, separate from frontend view loading.
use super::*;
use axum::body::Body;
use factory_platform::git_tags::Tags;
use factory_protocol::project_sync::TagDownload;
use futures_util::StreamExt;
use tokio_util::io::ReaderStream;

pub(super) async fn list(State(app): State<App>, Path(project): Path<ProjectId>) -> Response {
    db_call(RequestId::new(),move ||app.store.git_tags(project)).await
}

pub(super) async fn upload(State(app): State<App>, Path(project): Path<ProjectId>, body: Body) -> Response {
    let request=RequestId::new();
    let bundle=match crate::project_sync_routes::integration_bundle(body).await {
        Ok(bundle)=>bundle,Err(error)=>return db_error(error,request),
    };
    db_call(request,move ||app.store.import_git_tags(project,&bundle)).await
}

pub(super) async fn download(State(app): State<App>, Path(project): Path<ProjectId>,
    Json(selected): Json<TagDownload>) -> Response {
    match tokio::task::spawn_blocking(move ||app.store.git_tag_bundle(project,selected)).await {
        Ok(Ok((directory,file,len)))=>{
            let stream=ReaderStream::with_capacity(tokio::fs::File::from_std(file),64*1024)
                .map(move |chunk| {let _keep_alive=&directory;chunk});
            ([(axum::http::header::CONTENT_LENGTH,len.to_string())],Body::from_stream(stream)).into_response()
        }
        Ok(Err(error))=>db_error(error,RequestId::new()),
        Err(_)=>db_error(StoreError::Internal,RequestId::new()),
    }
}

pub(super) async fn publish(State(app): State<App>, Path(project): Path<ProjectId>,
    Json(tags): Json<Tags>) -> Response {
    db_call(RequestId::new(),move ||app.store.publish_git_tags(project,tags)).await
}

pub(super) async fn runner_list(State(app): State<App>, Path((runner,project)): Path<(RunnerId,ProjectId)>,
    headers: HeaderMap) -> Response {
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    list(State(app),Path(project)).await
}
pub(super) async fn runner_upload(State(app): State<App>, Path((runner,project)): Path<(RunnerId,ProjectId)>,
    headers: HeaderMap, body: Body) -> Response {
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    let request=RequestId::new();
    let bundle=match crate::project_sync_routes::integration_bundle(body).await {
        Ok(bundle)=>bundle,Err(error)=>return db_error(error,request),
    };
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    db_call(request,move ||app.store.import_git_tags(project,&bundle)).await
}
pub(super) async fn runner_download(State(app): State<App>, Path((runner,project)): Path<(RunnerId,ProjectId)>,
    headers: HeaderMap, selected: Json<TagDownload>) -> Response {
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    download(State(app),Path(project),selected).await
}
pub(super) async fn runner_publish(State(app): State<App>, Path((runner,project)): Path<(RunnerId,ProjectId)>,
    headers: HeaderMap, tags: Json<Tags>) -> Response {
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    publish(State(app),Path(project),tags).await
}
