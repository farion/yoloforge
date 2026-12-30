use super::*;
use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};

#[tokio::test(flavor="multi_thread")]
async fn damaged_watcher_target_does_not_block_another_copy_and_recovers_automatically() {
    use axum::{routing::{get,put},Json,Router};
    let bad=ProjectId::new();
    let healthy=ProjectId::new();
    let directory=tempfile::tempdir().unwrap();
    let broken=directory.path().join("broken");
    let good=directory.path().join("healthy");
    std::fs::create_dir(&broken).unwrap();
    std::fs::create_dir(&good).unwrap();
    std::fs::write(broken.join(".git"),"invalid gitdir").unwrap();
    let reads=Arc::new(AtomicUsize::new(0));
    let reports=Arc::new(AtomicUsize::new(0));
    let mut app=Router::new();
    for id in [bad,healthy] {
        app=app.route(&format!("/v1/projects/{id}/local-sync"),get({
            let reads=reads.clone();
            move || {
                if id==healthy {reads.fetch_add(1,Ordering::SeqCst);}
                async {Json(project_sync::CheckoutState {head:None,branch:"main".into(),conflicted:false})}
            }
        })).route(&format!("/v1/projects/{id}/local-targets"),put({
            let reports=reports.clone();
            move || {
                let attempt=reports.fetch_add(1,Ordering::SeqCst);
                async move {(if attempt==0 {axum::http::StatusCode::SERVICE_UNAVAILABLE} else {axum::http::StatusCode::OK},Json(()))}
            }
        }));
    }
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap();});
    let client=FactoryClient::new(&url,&"x".repeat(32)).unwrap();
    let (tx,rx)=mpsc::channel();
    let sender=Sender {wake:Default::default(),id:RequestId::new(),tx,ctx:egui::Context::default(),generation:0,local_readers:None};
    let permits=Arc::new(tokio::sync::Semaphore::new(2));
    let (online,_) = tokio::sync::watch::channel(true);
    let mut jobs=tokio::task::JoinSet::new();
    for (project,path) in [(bad,broken.clone()),(healthy,good)] {
        let copy=crate::persistence::LocalCopy {project,path:path.to_str().unwrap().into(),server:url.clone(),import_existing:false};
        jobs.spawn(local_copies::copy_worker(client.clone(),copy,sender.clone(),None,"Desktop".into(),
            Default::default(),Default::default(),permits.clone(),online.subscribe()));
    }
    tokio::time::timeout(Duration::from_secs(3),async {
        loop {
            if let Ok(envelope)=rx.try_recv() {
                if matches!(envelope.event,Event::LocalTarget(id,report) if id==healthy && report.phase==project_sync::TargetPhase::Waiting) {break;}
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await.unwrap();
    std::fs::remove_file(broken.join(".git")).unwrap();
    tokio::time::timeout(Duration::from_secs(3),async {
        loop {
            if let Ok(envelope)=rx.try_recv() {
                if matches!(envelope.event,Event::LocalTarget(id,report) if id==bad && report.phase==project_sync::TargetPhase::Waiting) {break;}
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await.unwrap();
    assert!(reports.load(Ordering::SeqCst)>=2,"failed report delivery is retried");
    assert!(reads.load(Ordering::SeqCst)<=2,"the broken copy never wakes/rechecks the healthy copy");
    jobs.abort_all();
    while jobs.join_next().await.is_some() {}
    server.abort();
}
