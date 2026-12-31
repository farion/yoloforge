use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[test]
fn configuring_another_copy_preserves_an_inflight_healthy_worker() {
    use axum::{
        routing::{get, put},
        Json, Router,
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let healthy = ProjectId::new();
    let bad = ProjectId::new();
    let directory = tempfile::tempdir().unwrap();
    let good = directory.path().join("healthy");
    let broken = directory.path().join("broken");
    std::fs::create_dir(&good).unwrap();
    std::fs::create_dir(&broken).unwrap();
    std::fs::write(broken.join(".git"), "invalid gitdir").unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let release = Arc::new(tokio::sync::Notify::new());
    let (send, started) = mpsc::channel();
    let app = Router::new()
        .route(
            &format!("/v1/projects/{healthy}/local-sync"),
            get({
                let reads = reads.clone();
                move || {
                    reads.fetch_add(1, Ordering::SeqCst);
                    async {
                        Json(project_sync::CheckoutState {
                            head: None,
                            branch: "main".into(),
                            conflicted: false,
                        })
                    }
                }
            }),
        )
        .route(
            &format!("/v1/projects/{healthy}/local-targets"),
            put({
                let release = release.clone();
                move || {
                    let release = release.clone();
                    send.send(()).unwrap();
                    async move {
                        release.notified().await;
                        Json(())
                    }
                }
            }),
        );
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = runtime.spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let copy = crate::persistence::LocalCopy {
        project: healthy,
        path: good.to_str().unwrap().into(),
        server: url.clone(),
        import_existing: false,
    };
    let other = crate::persistence::LocalCopy {
        project: bad,
        path: broken.to_str().unwrap().into(),
        server: url.clone(),
        import_existing: false,
    };
    let mut backend = Backend::new(egui::Context::default());
    backend.client = Some(FactoryClient::new(&url, &"x".repeat(32)).unwrap());
    backend.shared.borrow().reads.online.send_replace(true);
    backend.configure_local_copies(&url, std::slice::from_ref(&copy));
    started.recv_timeout(Duration::from_secs(3)).unwrap();
    backend.configure_local_copies(&url, &[copy, other]);
    release.notify_one();
    loop {
        let event = backend
            .rx
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .event;
        if matches!(event,Event::LocalTarget(id,report) if id==healthy && report.phase==project_sync::TargetPhase::Waiting)
        {
            break;
        }
    }
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "changing one configured checkout must not cancel/restart another"
    );
    drop(backend);
    server.abort();
}
