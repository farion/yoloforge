use super::*;
use axum::{
    routing::{get, post},
    Json, Router,
};

async fn desktop_server(app: Router) -> (FactoryClient, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new_desktop(
        &format!("http://{}", listener.local_addr().unwrap()),
        &"x".repeat(32),
        RequestId::new(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (client, server)
}

#[tokio::test]
async fn cli_read_resumes_at_received_cursor_and_preserves_a_gap() {
    let project = ProjectId::new();
    let app = Router::new().route(
        &format!("/v1/projects/{project}/sync-cli"),
        get(|uri: axum::http::Uri| async move {
            assert_eq!(uri.query(), Some("after=1800000000000001"));
            Json(serde_json::json!({
                "cursor": 1800000000000009_u64,
                "truncated": true,
                "lines": [{"source":"Factory","text":"$ git merge-tree","at_ms": 42}]
            }))
        }),
    );
    let (client, server) = desktop_server(app).await;
    let page = client.sync_cli(project, 1800000000000001).await.unwrap();
    assert!(page.truncated);
    assert_eq!(page.cursor, 1800000000000009);
    assert_eq!(page.lines[0].text, "$ git merge-tree");
    server.abort();
}

#[tokio::test]
async fn desktop_stream_forwards_only_registered_projects_in_order() {
    let project = ProjectId::new();
    let (tx, mut rx) = tokio::sync::mpsc::channel(4);
    let app = Router::new().route(
        "/v1/projects/{id}/sync-cli",
        post(
            move |axum::extract::Path(id): axum::extract::Path<ProjectId>,
                  Json(batch): Json<Batch>| async move {
                tx.send((id, batch)).await.unwrap();
                StatusCode::NO_CONTENT
            },
        ),
    );
    let (client, server) = desktop_server(app).await;
    let forward = client.forward_sync_cli(None, "office", |id| id == project);
    tokio::select! {
        biased;
        _ = forward => unreachable!(),
        () = async {
            factory_platform::sync_cli::emit(&ProjectId::new().to_string(), "excluded");
            factory_platform::sync_cli::emit(&project.to_string(), "$ git fetch");
            factory_platform::sync_cli::emit(&project.to_string(), "Exit 0");
            let (id, batch) = tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.unwrap().unwrap();
            assert_eq!(id, project);
            assert_eq!(batch.name, "office");
            assert_eq!(batch.lines, ["$ git fetch", "Exit 0"]);
        } => {}
    }
    server.abort();
}
