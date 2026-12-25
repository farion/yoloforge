use super::{ClientError,Duration,FactoryClient,RegistrationId,RunnerId};
use axum::{routing::get,response::{IntoResponse,sse::{Event,KeepAlive,Sse}},Router};
use futures_util::StreamExt;

#[tokio::test]
async fn continuous_presence_keeps_the_http_body_open_and_reports_disconnect() {
    let (close,closed)=tokio::sync::oneshot::channel::<()>();
    let closed=std::sync::Arc::new(tokio::sync::Mutex::new(Some(closed)));
    let app=Router::new().route("/v1/runners/{runner}/presence",get(move || {
        let closed=closed.clone();
        async move {
            let closed=closed.lock().await.take().unwrap();
            let events=futures_util::stream::once(async {
                Ok::<_,std::convert::Infallible>(Event::default().event("connected").data("1"))
            }).chain(futures_util::stream::once(async move {
                let _=closed.await;
                Ok(Event::default().event("disconnected").data("1"))
            }));
            Sse::new(events).keep_alive(KeepAlive::new().interval(Duration::from_millis(5))).into_response()
        }
    }));
    let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address=socket.local_addr().unwrap();
    let server=tokio::spawn(async move {axum::serve(socket,app).await.unwrap()});
    let client=FactoryClient::new(&format!("http://{address}"),"test-runner-presence-token-0123456789").unwrap();
    let mut presence=client.runner_presence(RunnerId::new(),RegistrationId::new()).await.unwrap();
    assert!(tokio::time::timeout(Duration::from_millis(40),presence.wait()).await.is_err(),
        "Transport keepalives must not finish the presence connection");
    close.send(()).unwrap();
    assert!(matches!(tokio::time::timeout(Duration::from_secs(2),presence.wait()).await.unwrap(),Err(ClientError::Transport)));
    server.abort();
}
