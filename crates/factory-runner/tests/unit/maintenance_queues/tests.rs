use super::*;
    use axum::{routing::{get,post},Router};
use clap::Parser;
use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};

#[tokio::test]
async fn authenticated_idle_sse_clears_only_queue_errors_without_receiving_work_or_polling() {
    use axum::response::sse::{Event,Sse};
    use futures_util::stream;
    let calls=Arc::new(AtomicUsize::new(0));
    let route=get({
        let calls=calls.clone();
        move || {
            calls.fetch_add(1,Ordering::SeqCst);
            async {
                Sse::new(stream::once(async {Ok::<_,std::convert::Infallible>(Event::default().comment("connected"))})
                    .chain(stream::pending()))
            }
        }
    });
    let router=Router::new()
        .route("/v1/runners/{runner}/runtime-cleanups",route.clone())
        .route("/v1/runners/{runner}/agent-session-deletions",route.clone())
        .route("/v1/runners/{runner}/direct-discard",route.clone())
        .route("/v1/runners/{runner}/draft-reset",route.clone())
        .route("/v1/runners/{runner}/publication-recovery",route.clone())
        .route("/v1/runners/{runner}/review-snapshot-recovery",route.clone())
        .route("/v1/runners/{runner}/input-purges",route);
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let args=Args::parse_from(["runner","--id",&factory_core::RunnerId::new().to_string(),
        "--name","maintenance-test","--server",&endpoint,"--managed-opencode","unused","--no-intents"]);
    let temp=tempfile::tempdir().unwrap();
    let journal=Journal::open(&temp.path().join("journal"),&endpoint,args.id).unwrap();
    let client=FactoryClient::new(&endpoint,"test-maintenance-queues-token-at-least-32").unwrap();
    let health=Health::default();
    for queue in [Queue::Runtime,Queue::Session,Queue::Direct,Queue::Draft,Queue::Publication,Queue::ReviewSnapshot,Queue::InputPurge] {
        health.deferred(&format!("{} queue",queue.label()),Err(factory_protocol::client::ClientError::Transport("connection reset".into()).into())).unwrap();
    }
    health.deferred(Queue::Session.label(),Err(anyhow::anyhow!("Native session deletion failed"))).unwrap();
    crate::lifecycle::scope(async {
        tokio::select! {
            result=run(&client,&journal,&args,RegistrationId::new(),&health)=>panic!("Idle queues returned: {result:?}"),
            outcome=tokio::time::timeout(Duration::from_secs(2),async {
                let mut changed=health.changed();
                while health.issues().iter().any(|issue|issue.operation.ends_with(" queue")) {
                    changed.changed().await.unwrap();
                }
                assert_eq!(health.issues()[0].message,"Native session deletion failed");
                tokio::time::sleep(Duration::from_millis(40)).await;
                assert_eq!(calls.load(Ordering::SeqCst),7,"Reconnection must not add probes or empty receives");
            })=>outcome.unwrap(),
        }
        assert_eq!(health.issues().len(),1);
        Ok(())
    }).await.unwrap();
    server.abort();
}

#[tokio::test]
async fn empty_maintenance_queues_wait_independently_and_cancel_without_detaching_workers() {
    let calls=Arc::new(AtomicUsize::new(0));
    let entered=Arc::new(tokio::sync::Notify::new());
    let route=get({
        let (calls,entered)=(calls.clone(),entered.clone());
        move || {
            let (calls,entered)=(calls.clone(),entered.clone());
            async move {
                calls.fetch_add(1,Ordering::SeqCst);
                entered.notify_one();
                std::future::pending::<()>().await;
                axum::Json(serde_json::Value::Null)
            }
        }
    });
    let router=Router::new()
        .route("/v1/runners/{runner}/runtime-cleanups",route.clone())
        .route("/v1/runners/{runner}/agent-session-deletions",route.clone())
        .route("/v1/runners/{runner}/direct-discard",route.clone())
        .route("/v1/runners/{runner}/draft-reset",route.clone())
        .route("/v1/runners/{runner}/publication-recovery",route.clone())
        .route("/v1/runners/{runner}/review-snapshot-recovery",route)
        .route("/v1/runners/{runner}/validations/next",post({
            let (calls,entered)=(calls.clone(),entered.clone());
            move || {
                calls.fetch_add(1,Ordering::SeqCst);
                entered.notify_one();
                async {std::future::pending::<()>().await;axum::Json(serde_json::Value::Null)}
            }
        }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let args=Args::parse_from(["runner","--id",&factory_core::RunnerId::new().to_string(),
        "--name","maintenance-test","--server",&endpoint,"--managed-opencode","unused-in-idle-test"]);
    let temp=tempfile::tempdir().unwrap();
    let journal=Journal::open(&temp.path().join("journal"),&endpoint,args.id).unwrap();
    let client=FactoryClient::new(&endpoint,"test-maintenance-queues-token-at-least-32").unwrap();
    let health=Health::default();
    crate::lifecycle::scope(async {
        tokio::select! {
            result=run(&client,&journal,&args,RegistrationId::new(),&health)=>{
                panic!("Queues ended before cancellation: {result:?}");
            },
            _=async {
                loop {
                    let changed=entered.notified();
                    if calls.load(Ordering::SeqCst)==7 {break;}
                    tokio::time::timeout(Duration::from_secs(2),changed).await.unwrap();
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
                assert_eq!(calls.load(Ordering::SeqCst),7,"Empty receives must remain in flight");
            }=>{},
        }
        Ok(())
    }).await.unwrap();
    server.abort();
}
