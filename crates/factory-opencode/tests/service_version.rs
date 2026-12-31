use axum::{extract::Request, response::IntoResponse, Json, Router};
use factory_core::OpenCodeStatus;
use factory_opencode::{distribution::VERSION, OpenCodeClient};
use serde_json::json;
use std::sync::{Arc, Mutex};

#[tokio::test]
async fn service_version_gate_rejects_old_servers_before_any_project_or_session_request() {
    for version in [
        None,
        Some("1.4.1"),
        Some("2.0.27"),
        Some("2.4.0"),
        Some(VERSION),
        Some("2.5.0"),
    ] {
        let paths = Arc::new(Mutex::new(Vec::new()));
        let requested = paths.clone();
        let router = Router::new().fallback(move |request: Request| {
            requested
                .lock()
                .unwrap()
                .push(request.uri().path().to_owned());
            async move {
                if request.uri().path() == "/api/info" {
                    if let Some(version) = version {
                        return Json(json!({"version":version})).into_response();
                    }
                }
                axum::http::StatusCode::NOT_FOUND.into_response()
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = OpenCodeClient::from_credentials(
            format!("http://{}", listener.local_addr().unwrap()),
            "test".into(),
        )
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let supported = matches!(version, Some(v) if v == VERSION || v == "2.5.0");
        assert_eq!(
            matches!(client.status().await, OpenCodeStatus::Ready { .. }),
            supported
        );
        if supported {
            client.require_supported_service().await.unwrap();
        } else {
            let directory = tempfile::tempdir().unwrap();
            let errors = [
                client.require_supported_service().await.err().unwrap(),
                client
                    .readiness(directory.path().to_str().unwrap(), "", "")
                    .await
                    .err()
                    .unwrap(),
                client
                    .project_terminal_command(directory.path())
                    .await
                    .err()
                    .unwrap(),
                client
                    .terminal_command("ses_test", directory.path())
                    .await
                    .err()
                    .unwrap(),
            ];
            for error in errors {
                let error = error.to_string();
                assert!(
                    error.contains(VERSION) && error.contains("aktualisieren"),
                    "{error}"
                );
            }
        }
        assert!(
            paths.lock().unwrap().iter().all(|path| path == "/api/info"),
            "An old service must never trigger endpoint probing or session access"
        );
        server.abort();
    }
}
