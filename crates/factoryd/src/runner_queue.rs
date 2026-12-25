//! The existing committed-event feed also invalidates runner maintenance queues.
//! A long poll holds neither a database connection nor an execution lane.
use crate::*;

#[derive(Default,serde::Deserialize)]
pub(crate) struct Wait {
    #[serde(default)]
    pub wait_seconds:u8,
}

pub(crate) fn streaming(headers:&HeaderMap,seconds:u8)->bool {
    seconds>0 && headers.get(axum::http::header::ACCEPT)
        .and_then(|value|value.to_str().ok()).is_some_and(|value|value.split(',').any(|v|v.trim()=="text/event-stream"))
}

pub(crate) async fn receive<T,F>(
    app:&App,runner:RunnerId,headers:&HeaderMap,principal:Principal,wait:Wait,
    read:F,ready:impl Fn(&T)->bool+Send+Sync+'static,
)->Response
where T:serde::Serialize+Send+'static,
    F:Fn(store::Store)->std::result::Result<(T,Option<u64>),store::StoreError>+Clone+Send+Sync+'static,
{
    let streaming=streaming(headers,wait.wait_seconds);
    // A successful HTTP/SSE opening is also a receive-health observation.
    // Reject obsolete registrations before returning streaming headers.
    if let Err(response)=work_routes::runner_access(app,runner,headers).await {return *response;}
    let (app,headers)=(app.clone(),headers.clone());
    if streaming {
        return stream(async move {
            receive_value(&app,runner,&headers,Some(principal),3600,read,ready).await
        });
    }
    let result=receive_value(&app,runner,&headers,None,u64::from(wait.wait_seconds.min(20)),read,ready).await;
    match result {
        Ok(value)=>([("x-factory-queue-wakeup","1")],Json(value)).into_response(),
        Err(response)=>response,
    }
}

async fn receive_value<T,F>(
    app:&App,runner:RunnerId,headers:&HeaderMap,principal:Option<Principal>,seconds:u64,
    read:F,ready:impl Fn(&T)->bool+Send+Sync,
)->Result<T,Response>
where T:Send+'static,
    F:Fn(store::Store)->std::result::Result<(T,Option<u64>),store::StoreError>+Clone+Send+Sync+'static,
{
    let deadline=tokio::time::Instant::now()
        +std::time::Duration::from_secs(seconds);
    crate::work_wakeup::receive_scheduled(
        app.store.events_changed(),deadline,|| {
            let read=read.clone();
            let identity=principal.clone();
            async move {
                if app.stopping.load(std::sync::atomic::Ordering::Acquire) {
                    return Err(error(StatusCode::SERVICE_UNAVAILABLE,ErrorCode::Internal,"Server stopping"));
                }
                let guard=work_routes::runner_access(app,runner,headers).await.map_err(|e|*e)?;
                drop(guard);
                let store=app.store.clone();
                match tokio::task::spawn_blocking(move || {
                    if identity.is_some_and(|identity|!identity.active(&store)) {
                        return Err(store::StoreError::Forbidden("Runner credential revoked"));
                    }
                    read(store)
                }).await {
                    Ok(Ok((value,due)))=>Ok((value,due.map(|due|tokio::time::Instant::now()
                        +std::time::Duration::from_millis(due.saturating_sub(crate::unix_ms()))))),
                    Ok(Err(error))=>Err(db_error(error,RequestId::new())),
                    Err(_)=>Err(db_error(store::StoreError::Internal,RequestId::new())),
                }
            }
         },|value,_|ready(value)).await
}

pub(crate) fn stream<T:serde::Serialize+Send+'static>(
    result:impl std::future::Future<Output=Result<T,Response>>+Send+'static,
)->Response {
    use axum::response::sse::{Event,KeepAlive,Sse};
    let events=futures_util::stream::once(async move {
        let response=match result.await {
            Ok(value)=>match Event::default().event("queue").json_data(value) {
                Ok(event)=>return Ok::<_,std::convert::Infallible>(event),
                Err(_)=>error(StatusCode::INTERNAL_SERVER_ERROR,ErrorCode::Internal,"Queue serialization failed"),
            },
            Err(response)=>response,
        };
        let status=response.status().as_u16();
        let body=axum::body::to_bytes(response.into_body(),64*1024).await.unwrap_or_default();
        let error=serde_json::from_slice::<serde_json::Value>(&body).unwrap_or_default();
        Ok(Event::default().event("error").json_data(serde_json::json!({"status":status,"error":error}))
            .expect("JSON error envelope is serializable"))
    });
    ([("x-factory-queue-wakeup","1"),("x-accel-buffering","no")],
        Sse::new(events).keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(10)))).into_response()
}

#[cfg(test)]
#[path = "../tests/unit/runner_queue/tests.rs"]
mod tests;
