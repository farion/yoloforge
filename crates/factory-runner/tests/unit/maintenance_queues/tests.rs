use super::*;
    use axum::{routing::{get,post},Router};
use clap::Parser;
use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};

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
