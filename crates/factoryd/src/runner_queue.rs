//! The existing committed-event feed also invalidates runner maintenance queues.
//! A long poll holds neither a database connection nor an execution lane.
use crate::*;

#[derive(Default,serde::Deserialize)]
pub(crate) struct Wait {
    #[serde(default)]
    pub wait_seconds:u8,
}

pub(crate) async fn receive<T,F>(
    app:&App,runner:RunnerId,headers:&HeaderMap,wait:Wait,
    read:F,ready:impl Fn(&T)->bool,
)->Response
where T:serde::Serialize+Send+'static,
    F:Fn(store::Store)->std::result::Result<(T,Option<u64>),store::StoreError>+Clone+Send+'static,
{
    let deadline=tokio::time::Instant::now()
        +std::time::Duration::from_secs(u64::from(wait.wait_seconds.min(20)));
    let result=crate::work_wakeup::receive_scheduled(
        app.store.events_changed(),deadline,|| {
            let read=read.clone();
            async move {
                let guard=work_routes::runner_access(app,runner,headers).await.map_err(|e|*e)?;
                drop(guard);
                let store=app.store.clone();
                match tokio::task::spawn_blocking(move ||read(store)).await {
                    Ok(Ok((value,due)))=>Ok((value,due.map(|due|tokio::time::Instant::now()
                        +std::time::Duration::from_millis(due.saturating_sub(crate::unix_ms()))))),
                    Ok(Err(error))=>Err(db_error(error,RequestId::new())),
                    Err(_)=>Err(db_error(store::StoreError::Internal,RequestId::new())),
                }
            }
        },|value,_|ready(value)).await;
    match result {
        Ok(value)=>([("x-factory-queue-wakeup","1")],Json(value)).into_response(),
        Err(response)=>response,
    }
}
