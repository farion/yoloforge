#[tokio::test(flavor = "multi_thread")]
async fn old_opencode_is_rejected_without_startup_reporting_or_protocol_fallback() {
    use axum::{extract::Request, response::IntoResponse, Json, Router};
    use clap::Parser;
    for version in [None, Some("1.4.1"), Some("2.0.27"), Some("2.4.0")] {
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed = requests.clone();
        let router = Router::new().fallback(move |request: Request| {
            observed
                .lock()
                .unwrap()
                .push(request.uri().path().to_owned());
            async move {
                if request.uri().path() == "/api/info" {
                    if let Some(version) = version {
                        return Json(serde_json::json!({"version":version})).into_response();
                    }
                }
                axum::http::StatusCode::NOT_FOUND.into_response()
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let directory = tempfile::tempdir().unwrap();
        let registration = directory.path().join("service.json");
        std::fs::write(
            &registration,
            serde_json::json!({"url":endpoint,"password":"test"}).to_string(),
        )
        .unwrap();
        let command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
            "ownership_epoch":1, "kind":"run_agent", "state":"accepted", "created_unix_ms":1,
            "agent_spec":{"prompt":"Do not send to an old service","profile":ExecutionProfile::default()}
        })).unwrap();
        let journal = Journal::open(
            &directory.path().join("journal.db"),
            "http://factory.invalid",
            command.runner_id,
        )
        .unwrap();
        let mut record = journal.receive(command.clone()).unwrap();
        let args = Args::try_parse_from([
            "factory-runner",
            "--id",
            &command.runner_id.to_string(),
            "--name",
            "test",
            "--server",
            "http://factory.invalid",
            "--opencode-registration",
            registration.to_str().unwrap(),
        ])
        .unwrap();
        let mut checked = None;
        let result = super::startup::advance_with_startup(
            &journal,
            &mut record,
            &args,
            None,
            &crate::startup::Updates::default(),
            &mut checked,
            None,
        )
        .await
        .unwrap();
        assert_eq!(result.phase, AgentPhase::Failed);
        assert!(
            result
                .summary
                .contains(factory_opencode::distribution::VERSION)
                && result.summary.contains("aktualisieren"),
            "{}",
            result.summary
        );
        assert!(record.agent.is_none() && checked.is_none());
        assert_eq!(*requests.lock().unwrap(), vec!["/api/info"]);
        record.agent = Some(
            serde_json::from_value(serde_json::json!({
                "workspace":{"path":"/prepared","branch":"main","base_commit":"a".repeat(40)},
                "endpoint":endpoint,"session_attempted":true,"prompt_attempted":true,
                "input_prompt":"Previously delivered prompt"
            }))
            .unwrap(),
        );
        let retained = serde_json::to_value(&record.agent).unwrap();
        let result = super::startup::advance_with_startup(
            &journal,
            &mut record,
            &args,
            None,
            &crate::startup::Updates::default(),
            &mut checked,
            None,
        )
        .await
        .unwrap();
        assert_eq!(result.phase, AgentPhase::Failed);
        assert!(result.summary.contains("aktualisieren"));
        assert_eq!(
            serde_json::to_value(&record.agent).unwrap(),
            retained,
            "Version rejection must not recreate or rewrite retained execution"
        );
        assert_eq!(*requests.lock().unwrap(), vec!["/api/info", "/api/info"]);
        server.abort();
    }
}
