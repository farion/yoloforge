use super::*;
#[tokio::test]
async fn prepared_project_readiness_needs_no_agent_or_factory_token() {
    use axum::{routing::get, Json, Router};
    use clap::Parser;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let reg = dir.path().join("service.json");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let location = dir.path().to_str().unwrap().to_string();
    let integrations = serde_json::json!({"location":{"directory":location},"data":[]});
    let mcp = integrations.clone();
    let app = Router::new()
        .route(
            "/api/info",
            get(|| async {
                Json(serde_json::json!({"version":factory_opencode::distribution::VERSION}))
            }),
        )
        .route(
            "/api/integration",
            get(move || async move { Json(integrations) }),
        )
        .route("/api/mcp", get(move || async move { Json(mcp) }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    std::fs::write(
        &reg,
        serde_json::json!({"url":endpoint,"password":"fixture"}).to_string(),
    )
    .unwrap();
    let runner = RunnerId::new();
    let id = CommandId::new();
    let journal = crate::journal::Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let command:RunnerCommand=serde_json::from_value(serde_json::json!({"id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,"kind":"prepare_workspace","state":"pending","created_unix_ms":1})).unwrap();
    let mut record = journal.receive(command).unwrap();
    record.result = Some(CommandOutput::Workspace {
        workspace: Workspace {
            path: location,
            branch: "main".into(),
            base_commit: "a".repeat(40),
        },
    });
    journal.save(&record).unwrap();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--server",
        "http://factory.invalid",
        "--journal",
        path.to_str().unwrap(),
        "--opencode-registration",
        reg.to_str().unwrap(),
        "--open-session",
        &id.to_string(),
        "--session-readiness",
    ])
    .unwrap();
    open(&args, id).await.unwrap();
    assert!(journal.record(id).unwrap().unwrap().agent.is_none());
    server.abort();
}
#[test]
fn inspection_does_not_take_runner_lock_or_create_missing_journal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal");
    let runner = RunnerId::new();
    let id = CommandId::new();
    assert!(read_record(&path, "http://factory", runner, id).is_err());
    assert!(!path.exists());
    let journal = crate::journal::Journal::open(&path, "http://factory", runner).unwrap();
    let command:RunnerCommand=serde_json::from_value(serde_json::json!({"id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1})).unwrap();
    journal.receive(command).unwrap();
    assert_eq!(
        read_record(&path, "http://factory/", runner, id)
            .unwrap()
            .command
            .id,
        id
    );
    assert!(read_record(&path, "http://other", runner, id).is_err());
    assert!(read_record(&path, "http://factory", RunnerId::new(), id).is_err());
    let prepared = CommandId::new();
    let command:RunnerCommand=serde_json::from_value(serde_json::json!({"id":prepared,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,"kind":"prepare_workspace","state":"pending","created_unix_ms":1})).unwrap();
    journal.receive(command).unwrap();
    let record = read_record(&path, "http://factory", runner, prepared).unwrap();
    assert_eq!(record.command.kind, CommandKind::PrepareWorkspace);
    assert!(record.agent.is_none());
}
#[tokio::test]
async fn fetch_uses_recorded_workspace_and_preserves_dirty_index_and_branch() {
    use clap::Parser;
    let dir = tempfile::tempdir().unwrap();
    fn git(path: &std::path::Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .current_dir(path)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().into()
    }
    let source = dir.path().join("source");
    std::fs::create_dir(&source).unwrap();
    git(&source, &["init", "-b", "main"]);
    git(
        &source,
        &["config", "user.email", "fixture@example.invalid"],
    );
    git(&source, &["config", "user.name", "Fixture"]);
    std::fs::write(source.join("file"), "base").unwrap();
    git(&source, &["add", "file"]);
    git(&source, &["commit", "-m", "base"]);
    let work = dir.path().join("work");
    git(
        dir.path(),
        &["clone", source.to_str().unwrap(), work.to_str().unwrap()],
    );
    let head = git(&work, &["rev-parse", "HEAD"]);
    git(
        &work,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    std::fs::write(work.join("file"), "staged").unwrap();
    git(&work, &["add", "file"]);
    std::fs::write(work.join("file"), "dirty").unwrap();
    let index = std::fs::read(work.join(".git/index")).unwrap();
    std::fs::write(source.join("file"), "upstream").unwrap();
    git(&source, &["commit", "-am", "advance"]);
    let upstream = git(&source, &["rev-parse", "HEAD"]);
    let runner = RunnerId::new();
    let id = CommandId::new();
    let path = dir.path().join("journal");
    let journal = crate::journal::Journal::open(&path, "http://factory.invalid", runner).unwrap();
    let command:RunnerCommand=serde_json::from_value(serde_json::json!({"id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,"kind":"prepare_workspace","state":"accepted","created_unix_ms":1})).unwrap();
    let mut record = journal.receive(command).unwrap();
    record.result = Some(CommandOutput::Workspace {
        workspace: Workspace {
            path: work.to_str().unwrap().into(),
            branch: "main".into(),
            base_commit: head.clone(),
        },
    });
    journal.save(&record).unwrap();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--server",
        "http://factory.invalid",
        "--journal",
        path.to_str().unwrap(),
        "--fetch-repository",
        &id.to_string(),
    ])
    .unwrap();
    for _ in 0..2 {
        fetch_repository(&args, id).await.unwrap();
    }
    assert_eq!(
        git(&work, &["rev-parse", "refs/remotes/origin/main"]),
        upstream
    );
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), head);
    assert_eq!(std::fs::read(work.join(".git/index")).unwrap(), index);
    assert_eq!(std::fs::read_to_string(work.join("file")).unwrap(), "dirty");
    git(&work, &["symbolic-ref", "HEAD", "refs/heads/changed"]);
    assert!(fetch_repository(&args, id).await.is_err());
}
