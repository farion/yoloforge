use super::*;
use axum::{extract::Request, response::IntoResponse, Json, Router};
use clap::Parser;
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

#[test]
fn controller_reattachment_requires_exact_native_identity_prompt_and_tool_denials() {
    let command:RunnerCommand=serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"role":"reviewer","read_only":true,"prompt":"review",
            "profile":{"provider_id":"openai","model_id":"explicit","toolchain":"","start_command":"","test_command":""}}
    })).unwrap();
    let permissions = factory_opencode::session_permissions(true, None, &[], &[], false).unwrap();
    let plan = crate::workspace::Plan {
        spec: WorkspaceSpec {
            project_id: ProjectId::new(),
            branch: "review".into(),
            base_branch: "main".into(),
            target_git: None,
            checkpoint: None,
            setup: None,
        },
        repository: "/repo".into(),
        common_dir: "/repo/.git".into(),
        path: "/work/review".into(),
        commit: "a".repeat(40),
        ready: true,
    };
    let session = json!({"id":command.session_id(),"metadata":{"factory_command":command.id},
        "location":{"directory":"/work/review"},"model":{"providerID":"openai","id":"explicit"},
        "permissions":permissions});
    let prompt = json!({"type":"user","text":"review"});
    let matches = |session: &serde_json::Value, prompt: Option<&serde_json::Value>| {
        controller_receipt_matches(&command, &plan, session, prompt, Some(&permissions))
    };
    assert!(matches(&session, Some(&prompt)));
    for pointer in [
        "/id",
        "/metadata/factory_command",
        "/location/directory",
        "/model/providerID",
        "/model/id",
    ] {
        let mut changed = session.clone();
        *changed.pointer_mut(pointer).unwrap() = json!("different");
        assert!(!matches(&changed, Some(&prompt)), "{pointer}");
    }
    let mut changed = session.clone();
    changed["permissions"] = json!([]);
    assert!(!matches(&changed, Some(&prompt)));
    assert!(
        !matches(&session, None),
        "An absent message is not a delivery receipt"
    );
    assert!(!matches(
        &session,
        Some(&json!({"type":"user","text":"other"}))
    ));
    assert!(!matches(
        &session,
        Some(&json!({"type":"assistant","text":"review"}))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_journal_observation_is_read_only_and_never_releases_success() {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let stream = StreamId::new();
    let id = CommandId::new();
    let session = agent_session_id(id);
    let root = dir.path().join("work");
    let workspace = root.join(stream.to_string().replace('-', ""));
    let legacy_workspace = root.join(stream.to_string());
    let legacy = Arc::new(AtomicBool::new(false));
    let writes = Arc::new(AtomicUsize::new(0));
    let mismatch = Arc::new(AtomicBool::new(false));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let w = writes.clone();
    let m = mismatch.clone();
    let l = legacy.clone();
    let app = Router::new().fallback(move |request: Request| {
        let session = session.clone(); let w = w.clone(); let m = m.clone();
        let workspace = if l.load(Ordering::SeqCst) {legacy_workspace.clone()} else {workspace.clone()};
        async move {
            if request.method() != axum::http::Method::GET {
                w.fetch_add(1, Ordering::SeqCst);
                return axum::http::StatusCode::METHOD_NOT_ALLOWED.into_response();
            }
            let path = request.uri().path();
            Json(if path.ends_with(&format!("/session/{session}")) {
                json!({"data":{"id":session,"metadata":{"factory_command":id},"location":{"directory":workspace},
                    "permissions":factory_opencode::session_permissions(true,None,&[],&[],false),
                    "model":{"providerID":"openai","id":if m.load(Ordering::SeqCst) {"other"} else {"explicit"}},"outcome":"succeeded"}})
            } else if path.ends_with("/active") {json!({"data":{}})}
            else if path.contains("/message/") {json!({"data":{"type":"user","text":"task"}})}
            else {json!({"data":[]})}).into_response()
        }
    });
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let reg = dir.path().join("registration");
    std::fs::write(
        &reg,
        json!({"url":endpoint,"password":"fixture"}).to_string(),
    )
    .unwrap();
    let command: RunnerCommand = serde_json::from_value(json!({"id":id,"runner_id":runner,"stream_id":stream,"ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"prompt":"task","profile":{"provider_id":"openai","model_id":"explicit","toolchain":"","start_command":"","test_command":""}}})).unwrap();
    let journal =
        crate::journal::Journal::open(&dir.path().join("db"), "http://factory.invalid", runner)
            .unwrap();
    let record = journal.receive(command).unwrap();
    assert!(record.recovery_required);
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "fixture",
        "--workspace-root",
        root.to_str().unwrap(),
        "--opencode-registration",
        reg.to_str().unwrap(),
    ])
    .unwrap();
    let observed = observe(&record, &args).await;
    assert_eq!(observed.phase, AgentPhase::Unknown);
    assert!(observed.summary.contains("prompt_projected=true"));
    assert!(observed.summary.contains("outcome=succeeded"));
    assert!(record.agent.is_none() && record.result.is_none());
    legacy.store(true, Ordering::SeqCst);
    assert!(
        observe(&record, &args)
            .await
            .summary
            .contains("prompt_projected=true"),
        "Both journalled legacy paths and current compact worktree paths remain valid"
    );
    mismatch.store(true, Ordering::SeqCst);
    assert!(observe(&record, &args)
        .await
        .summary
        .contains("identity differs"));
    let mut worker = record.clone();
    assert!(
        !restore_controller(&journal, &mut worker, &args)
            .await
            .unwrap(),
        "A missing worker journal must never authorize a replay"
    );
    mismatch.store(false, Ordering::SeqCst);
    legacy.store(false, Ordering::SeqCst);
    let restored_journal = crate::journal::Journal::open(
        &dir.path().join("controller-db"),
        "http://factory.invalid",
        runner,
    )
    .unwrap();
    let mut command = record.command.clone();
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = "reviewer".into();
    spec.read_only = true;
    let workspace_spec = WorkspaceSpec {
        project_id: ProjectId::new(),
        branch: "review".into(),
        base_branch: "main".into(),
        setup: None,
        checkpoint: None,
        target_git: None,
    };
    command.workspace_spec = Some(workspace_spec.clone());
    let mut controller = restored_journal.receive(command.clone()).unwrap();
    assert!(
        !restore_controller(&restored_journal, &mut controller, &args)
            .await
            .unwrap(),
        "A missing workspace binding cannot be invented from the native path"
    );
    restored_journal
        .save_workspace_plan(
            &crate::workspace::key(&command),
            &crate::workspace::Plan {
                spec: workspace_spec,
                repository: root.clone(),
                common_dir: root.join(".git"),
                path: root.join(stream.to_string().replace('-', "")),
                commit: "a".repeat(40),
                ready: true,
            },
        )
        .unwrap();
    mismatch.store(true, Ordering::SeqCst);
    assert!(
        !restore_controller(&restored_journal, &mut controller, &args)
            .await
            .unwrap()
    );
    assert!(controller.recovery_required && controller.agent.is_none());
    mismatch.store(false, Ordering::SeqCst);
    assert!(
        restore_controller(&restored_journal, &mut controller, &args)
            .await
            .unwrap()
    );
    let replay = restored_journal.receive(command).unwrap();
    assert!(!replay.recovery_required);
    let execution = replay.agent.unwrap();
    assert!(execution.session_attempted && execution.prompt_attempted);
    assert_eq!(execution.input_prompt.as_deref(), Some("task"));
    assert!(
        !restore_controller(&restored_journal, &mut controller, &args)
            .await
            .unwrap()
    );
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    server.abort();
}
