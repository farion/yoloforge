//! Smoke test: Rust client against the real sidecar process with a scripted model
//! (backends/claude-code/test/mock-sidecar.ts). No model, no network, no database.
//! Skips with a message when Node.js or the sidecar's node_modules are missing.
use factory_agent_backend::{AgentBackend, Backend, BackendKind, LATEST_ASSISTANT};
use factory_core::{native_archive::NativeArchiveMessage, OpenCodeStatus, QuestionKind, QuestionState};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};

const SESSION: &str = "ses_factory_0123456789abcdef0123456789abcdef";
const PROMPT: &str = "msg_factory_0001";

struct Sidecar(Child, PathBuf);

impl Drop for Sidecar {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn start(sidecar: &Path) -> Option<(Sidecar, PathBuf, PathBuf)> {
    if !sidecar.join("node_modules").is_dir() || Command::new("node").arg("--version").output().is_err() {
        eprintln!("SKIP: Node.js oder backends/claude-code/node_modules fehlt (npm ci)");
        return None;
    }
    let root = std::env::temp_dir().join(format!("cc-smoke-{}", std::process::id()));
    let (state, worktree) = (root.join("state"), root.join("worktree"));
    std::fs::create_dir_all(&state).unwrap();
    std::fs::create_dir_all(&worktree).unwrap();
    assert!(Command::new("git").args(["init", "-q", "-b", "factory/stream"]).arg(&worktree).status().unwrap().success());
    let registration = root.join("registration.json");
    let child = Command::new("node").arg("test/mock-sidecar.ts").arg("--registration").arg(&registration)
        .arg("--state").arg(&state).current_dir(sidecar).spawn().unwrap();
    Some((Sidecar(child, root), registration, worktree))
}

async fn until<T>(what: &str, mut probe: impl AsyncFnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(value) = probe().await {
            return value;
        }
        assert!(Instant::now() < deadline, "timeout: {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn next_permission(backend: &Backend) -> Value {
    until("permission request", async || {
        backend.session_items(SESSION, "permission").await.unwrap().as_array().unwrap().first().cloned()
    }).await
}

#[tokio::test(flavor = "multi_thread")]
async fn session_prompt_permission_and_handoff_through_the_sidecar() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../backends/claude-code");
    let Some((_sidecar, registration, worktree)) = start(&dir) else { return };
    until("registration", async || registration.is_file().then_some(())).await;
    let backend = Backend::from_registration(&registration).unwrap();
    assert_eq!(backend.kind(), BackendKind::ClaudeCode);
    assert!(matches!(backend.status().await, OpenCodeStatus::Ready { .. }));

    let rules = json!([{"action":"factory_handoff","resource":"*","effect":"ask"}]);
    let directory = worktree.to_str().unwrap();
    let rejected = backend.create_session(SESSION, directory, "cmd-1", "factory-openai-x", "gpt", None, false).await.unwrap_err();
    assert!(rejected.downcast_ref::<factory_agent_backend::Rejected>().is_some());
    for _ in 0..2 {
        backend.create_session(SESSION, directory, "cmd-1", "anthropic", "claude-mock", Some(rules.clone()), false).await.unwrap();
    }
    assert_eq!(backend.session(SESSION).await.unwrap().unwrap()["permissions"], rules);

    assert!(backend.prompt_with_materialized_files(SESSION, "msg_factory_q", "x", &[], &[], true).await.is_err());
    backend.prompt_with_materialized_files(SESSION, PROMPT, "Implementiere X", &[], &[], false).await.unwrap();

    let fetch = next_permission(&backend).await;
    assert_eq!(fetch["action"], "webfetch", "Bash is allowed by the baseline, WebFetch must ask");
    let fetch_id = fetch["id"].as_str().unwrap();
    assert_eq!(backend.reply_question(SESSION, QuestionKind::Permission, fetch_id, &json!({"decision":"maybe"})).await.unwrap(), QuestionState::Rejected);
    assert_eq!(backend.reply_question(SESSION, QuestionKind::Permission, fetch_id, &json!({"decision":"once"})).await.unwrap(), QuestionState::Answered);

    let handoff = until("handoff request", async || {
        let item = backend.session_items(SESSION, "permission").await.unwrap().as_array().unwrap().first().cloned()?;
        (item["action"] == "factory_handoff").then_some(item)
    }).await;
    assert_eq!(handoff["metadata"], json!({"factory_handoff":{}}));
    assert!(backend.question_detail(SESSION, QuestionKind::Permission, handoff["id"].as_str().unwrap()).await.unwrap().is_some());
    backend.reply_question(SESSION, QuestionKind::Permission, handoff["id"].as_str().unwrap(), &json!({"decision":"once"})).await.unwrap();

    let session = until("outcome", async || {
        backend.session(SESSION).await.unwrap().filter(|s| s["outcome"].is_string())
    }).await;
    assert_eq!(session["outcome"], "succeeded");
    assert!(!backend.active(SESSION).await.unwrap());
    assert_eq!(backend.session_items(SESSION, LATEST_ASSISTANT).await.unwrap()[0]["finish"], "stop");
    assert_eq!(backend.message(SESSION, PROMPT).await.unwrap().unwrap()["type"], "user");

    let (mut all, mut cursor) = (Vec::new(), None);
    loop {
        let (page, next) = backend.archive_page(SESSION, cursor.as_deref()).await.unwrap();
        all.extend(page);
        if next.is_none() { break; }
        cursor = next;
    }
    assert!(all.iter().all(|m| NativeArchiveMessage::from_wire(m).is_ok()));
    let text = serde_json::to_string(&all).unwrap();
    for expected in ["Bash:allow", "WebFetch:allow", "Bash:deny", "factory_handoff:allow", "Fertig."] {
        assert!(text.contains(expected), "transcript lacks {expected}");
    }
    let (excerpt, _, _) = backend.excerpt(SESSION, PROMPT).await.unwrap();
    assert!(!excerpt.is_empty());

    backend.set_session_archived(SESSION, true).await.unwrap();
    assert!(backend.session(SESSION).await.unwrap().unwrap()["time"]["archived"].is_number());
    backend.delete_session(SESSION).await.unwrap();
    assert!(backend.session(SESSION).await.unwrap().is_none());
}
