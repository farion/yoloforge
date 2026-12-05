use super::*;
use factory_protocol::project_sync as wire;
use axum::body::Body;

pub(super) async fn target(State(app): State<App>,Path(project): Path<ProjectId>) -> Response {
    db_call(RequestId::new(),move ||app.store.main_target(project)).await
}

pub(super) async fn set_target(State(app): State<App>,Path(project): Path<ProjectId>,
    axum::Extension(principal): axum::Extension<Principal>,Json(input): Json<wire::SetMainTarget>) -> Response {
    if principal.role!=DeviceRole::Admin {
        return error(StatusCode::FORBIDDEN,ErrorCode::Unauthorized,"Only an admin may change the publication destination");
    }
    db_call(input.request_id,move ||app.store.set_main_target(project,input)).await
}

pub(super) async fn next(State(app): State<App>,Path(runner): Path<RunnerId>,headers: HeaderMap) -> Response {
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    db_call(RequestId::new(),move ||app.store.next_main_delivery(runner)).await
}

pub(super) async fn receipt(State(app): State<App>,Path((runner,request)): Path<(RunnerId,RequestId)>,
    headers: HeaderMap,Json(input): Json<wire::MainDeliveryReceipt>) -> Response {
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    db_call(request,move ||app.store.finish_main_delivery(runner,request,input)).await
}

#[derive(serde::Deserialize)]
pub(super) struct Offer {oid:String,lease:RequestId}

pub(super) async fn offer(State(app): State<App>,Path((runner,request)): Path<(RunnerId,RequestId)>,
    headers: HeaderMap,Query(input): Query<Offer>,body: Body) -> Response {
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    let bundle=match project_sync_routes::integration_bundle(body).await {
        Ok(bundle)=>bundle,Err(error)=>return db_error(error,request),
    };
    if let Err(error)=runner_access(&app,runner,&headers).await {return *error;}
    db_call(request,move ||app.store.offer_main_delivery(runner,request,input.lease,&input.oid,&bundle)).await
}
