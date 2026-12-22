//! Adapter for the native OpenCode V2 HTTP API.
//! Credentials remain separate from Factory authentication and never implement Debug.
use anyhow::{ensure, Context, Result};
use factory_core::{OpenCodeStatus, QuestionKind, QuestionState};
use reqwest::{Client, Method, StatusCode, Url};
use serde::Deserialize;
use std::{fs, path::Path, time::Duration};

pub mod distribution;
pub mod isolated_runtime;
pub mod token_saving;
pub mod turn_signal;
pub mod rtk;
pub mod native_access;
mod request_error;
pub use request_error::RequestFailure;

fn supported_version(version: &str) -> bool {
    let mut parts = version.trim().split(['-', '+']).next().unwrap_or("").split('.');
    matches!(
        (parts.next(), parts.next().and_then(|v| v.parse::<u32>().ok()),
         parts.next().and_then(|v| v.parse::<u32>().ok()), parts.next()),
        (Some("2"), Some(minor), Some(patch), None) if minor > 0 || patch >= 27
    )
}

#[test]
fn native_v2_versions_are_not_pinned_to_one_patch() {
    for version in ["2.0.27", "2.0.99", "2.4.1", "2.9.0+build"] {
        assert!(supported_version(version), "{version}");
    }
    for version in ["1.4.1", "2.0.26", "3.0.0", "2.1", "not-a-version"] {
        assert!(!supported_version(version), "{version}");
    }
}
mod excerpt;
mod admission;
pub use admission::validate_prompt_input;
mod interactive;
mod continuity;
pub use interactive::{interactive_turn, InteractiveTurn};
mod live_output;
mod statistics;
mod conversation_order;
pub use statistics::NativeStatisticsPage;
pub use live_output::LiveOutput;

#[derive(Clone, Deserialize, PartialEq, Eq)]
struct ServiceRegistration {
    url: String,
    password: String,
}

#[derive(Clone)]
pub struct OpenCodeClient {
    client: Client,
    registration: ServiceRegistration,
}

/// Registration rejection, distinct from a transport failure. In particular,
/// authentication/permission errors must never be treated as transient outages.
#[derive(Debug)]
pub struct McpRegistrationRejected(pub StatusCode);

impl std::fmt::Display for McpRegistrationRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OpenCode hat die MCP-Registrierung abgelehnt (HTTP {})", self.0)
    }
}
impl std::error::Error for McpRegistrationRejected {}

pub fn retryable_mcp_registration(error: &anyhow::Error) -> bool {
    if let Some(rejected) = error.downcast_ref::<McpRegistrationRejected>() {
        return rejected.0.is_server_error()
            || matches!(rejected.0, StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS);
    }
    error.downcast_ref::<reqwest::Error>().is_some_and(|e|
        e.is_connect() || e.is_timeout() || e.is_request() || e.is_body())
}

#[tokio::test]
async fn mcp_registration_preserves_disconnect_and_timeout_causes() {
    for timeout in [false, true] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            // Read the request, then either drop the connection or hold it open.
            use tokio::io::AsyncReadExt;
            let mut buffer = [0; 4096];
            let _ = socket.read(&mut buffer).await;
            if timeout { std::future::pending::<()>().await; }
        });
        let client = OpenCodeClient::with_credentials(url, "test".into(), Duration::from_millis(100)).unwrap();
        let error = client.connect_local_mcp("/prepared", "yf-test", &["test".into()]).await.unwrap_err();
        assert!(retryable_mcp_registration(&error), "{error:#}");
        let cause = error.downcast_ref::<reqwest::Error>().expect("typed transport cause preserved");
        assert_eq!(cause.is_timeout(), timeout);
        assert!(format!("{error:#}").contains("yf-test"));
        assert!(error.chain().count() > 1);
        server.abort();
    }
}

#[test]
fn mcp_registration_retries_transient_http_errors_but_not_permissions() {
    for (status, retry) in [(408, true), (429, true), (500, true), (503, true),
        (400, false), (401, false), (403, false), (404, false)] {
        let error = anyhow::Error::new(McpRegistrationRejected(StatusCode::from_u16(status).unwrap()));
        assert_eq!(retryable_mcp_registration(&error), retry);
        assert!(error.to_string().contains(&status.to_string()));
    }
}

fn claude_agent_model_ids(value: &serde_json::Value) -> Result<Vec<String>> {
    let models = value["data"].as_array().context("Invalid OpenCode model catalog")?;
    let mut ids: Vec<_> = models.iter()
        .filter(|model| model["providerID"] == "claude-agent" && model["enabled"] == true)
        .filter_map(|model| model["id"].as_str().map(str::to_owned))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

/// An unexpected response shape is an error, so a caller never adds a credential blindly.
fn claude_agent_has_connection(value: &serde_json::Value) -> Result<bool> {
    let integrations = value["data"].as_array().context("OpenCode-Integrationsliste ohne data")?;
    Ok(integrations.iter().any(|integration| integration["id"] == "claude-agent"
        && integration["connections"].as_array().is_some_and(|connections| !connections.is_empty())))
}

/// OpenCode stores the Claude Code login reference even when that login is missing and marks it
/// `needs_auth`; its message names the `claude auth login` command for the configured directory.
fn claude_agent_login_problem(value: &serde_json::Value) -> Result<Option<String>> {
    let integrations = value["data"].as_array().context("OpenCode-Integrationsliste ohne data")?;
    Ok(integrations.iter().filter(|integration| integration["id"] == "claude-agent")
        .flat_map(|integration| integration["connections"].as_array().into_iter().flatten())
        .find(|connection| connection["status"]["status"] == "needs_auth")
        .map(|connection| connection["status"]["message"].as_str().unwrap_or("needs_auth").to_owned()))
}

#[test]
fn claude_agent_login_problem_reports_only_unauthenticated_references() {
    let missing = serde_json::json!({"data":[{"id":"claude-agent","connections":[{"id":"c",
        "status":{"status":"needs_auth","message":"Claude Code is not logged in."}}]}]});
    assert_eq!(claude_agent_login_problem(&missing).unwrap().as_deref(), Some("Claude Code is not logged in."));
    let healthy = serde_json::json!({"data":[{"id":"claude-agent","connections":[{"id":"c","status":{"status":"connected"}}]}]});
    assert_eq!(claude_agent_login_problem(&healthy).unwrap(), None);
    let ready = serde_json::json!({"data":[{"id":"claude-agent","connections":[{"id":"c"}]},
        {"id":"openai","connections":[{"id":"o","status":{"status":"needs_auth","message":"x"}}]}]});
    assert_eq!(claude_agent_login_problem(&ready).unwrap(), None);
    assert!(claude_agent_login_problem(&serde_json::json!({})).is_err());
}

#[test]
fn claude_agent_connection_is_detected_only_for_claude_agent() {
    let connected = serde_json::json!({"data":[{"id":"openai","connections":[{"id":"a"}]},
        {"id":"claude-agent","connections":[{"type":"credential","id":"cred_1","method":"external"}]}]});
    assert!(claude_agent_has_connection(&connected).unwrap());
    assert!(!claude_agent_has_connection(&serde_json::json!({"data":[{"id":"claude-agent","connections":[]},
        {"id":"openai","connections":[{"id":"a"}]}]})).unwrap());
    assert!(!claude_agent_has_connection(&serde_json::json!({"data":[]})).unwrap());
    assert!(claude_agent_has_connection(&serde_json::json!({"items":[]})).is_err());
}

#[test]
fn claude_catalog_uses_enabled_native_ids_not_provider_ids_or_variants() {
    let catalog = serde_json::json!({"data":[
        {"providerID":"claude-agent","id":"opus","modelID":"upstream","enabled":true,"variants":{"high":{}}},
        {"providerID":"claude-agent","id":"sonnet","enabled":true},
        {"providerID":"claude-agent","id":"opus","enabled":true},
        {"providerID":"claude-agent","id":"haiku","enabled":false},
        {"providerID":"anthropic","id":"opus-api","enabled":true}
    ]});
    assert_eq!(claude_agent_model_ids(&catalog).unwrap(), ["opus", "sonnet"]);
    assert!(claude_agent_model_ids(&serde_json::json!({})).is_err());
}

#[tokio::test]
async fn session_escape_interrupt_stops_without_resuming_pending_input() {
    use axum::{extract::Query, routing::post, Json, Router};
    use std::{collections::BTreeMap, sync::{Arc, Mutex}};
    let queries = Arc::new(Mutex::new(Vec::new()));
    let observed = queries.clone();
    let router = Router::new().route("/api/session/ses_test/interrupt", post(
        move |Query(query): Query<BTreeMap<String, String>>| {
            observed.lock().unwrap().push(query["resume"].clone());
            async { Json(serde_json::json!({"data":{"interrupted":true}})) }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(format!("http://{}", listener.local_addr().unwrap()), "test".into()).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    client.interrupt_turn("ses_test").await.unwrap();
    assert!(client.interrupt_and_resume("ses_test").await.unwrap());
    assert_eq!(*queries.lock().unwrap(), ["false", "true"],
        "ESC must stop; only an explicit interrupt-and-resume may continue steering/control input");
    assert!(client.interrupt_turn("../other").await.is_err());
    server.abort();
}

#[tokio::test]
async fn session_escape_interrupt_retries_failed_delivery_but_never_a_later_turn() {
    use axum::{http::StatusCode, routing::{get, post}, Json, Router};
    use std::sync::{Arc, Mutex};
    // Failed delivery remains retryable. An idle retry is a native no-op;
    // a newer turn must never receive the old interruption.
    let state = Arc::new(Mutex::new((100.0, true, 0)));
    let native = state.clone();
    let calls = state.clone();
    let router = Router::new()
        .route("/api/session/ses_test", get(move || {
            let busy = native.lock().unwrap().0;
            async move { Json(serde_json::json!({"data":{"id":"ses_test","time":{"busy":busy}}})) }
        }))
        .route("/api/session/ses_test/interrupt", post(move || {
            let mut state = calls.lock().unwrap();
            state.2 += 1;
            let interrupted = state.1;
            let status = if state.2 == 1 { StatusCode::SERVICE_UNAVAILABLE } else {
                state.1 = false;
                StatusCode::OK
            };
            async move { (status, Json(serde_json::json!({"data":{"interrupted":interrupted}}))) }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OpenCodeClient::from_credentials(format!("http://{}", listener.local_addr().unwrap()), "test".into()).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    assert!(client.interrupt_turn_if_current("ses_test", 100.0).await.is_err());
    client.interrupt_turn_if_current("ses_test", 100.0).await.unwrap();
    assert_eq!(state.lock().unwrap().2, 2);
    // Simulate retry after losing the delivery/settlement acknowledgement.
    client.interrupt_turn_if_current("ses_test", 100.0).await.unwrap();
    assert_eq!(*state.lock().unwrap(), (100.0, false, 3), "Idle retry must remain a native no-op");
    *state.lock().unwrap() = (200.0, true, 3);
    client.interrupt_turn_if_current("ses_test", 100.0).await.unwrap();
    assert_eq!(*state.lock().unwrap(), (200.0, true, 3), "An old ESC may not stop a later native turn");
    client.interrupt_turn_if_current("ses_test", 200.0).await.unwrap();
    assert_eq!(*state.lock().unwrap(), (200.0, false, 4), "A new ESC can stop the new turn");
    server.abort();
}

#[tokio::test]
async fn session_escape_interrupt_requires_a_native_receipt() {
    use axum::{routing::post, Json, Router};
    for router in [
        Router::new(),
        Router::new().route("/api/session/ses_test/interrupt", post(|| async {
            Json(serde_json::json!({"data":{}}))
        })),
    ] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = OpenCodeClient::from_credentials(format!("http://{}", listener.local_addr().unwrap()), "test".into()).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        assert!(client.interrupt_turn("ses_test").await.is_err(),
            "A missing endpoint or malformed receipt must not silently settle ESC");
        server.abort();
    }
}

#[tokio::test]
async fn claude_catalog_uses_the_registered_opencode_server() {
    use axum::{http::{HeaderMap, StatusCode}, routing::get, Json, Router};
    let server = Router::new().route("/api/model", get(|headers: HeaderMap| async move {
        if headers.get("authorization").and_then(|value| value.to_str().ok())
            != Some("Basic b3BlbmNvZGU6Y2F0YWxvZy10ZXN0") {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(Json(serde_json::json!({"data":[{"providerID":"claude-agent","id":"runner-model","enabled":true}]})))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "catalog-test".into()).unwrap();
    let result = client.claude_agent_models(None).await;
    server.abort();
    assert_eq!(result.unwrap(), ["runner-model"]);
}

#[tokio::test]
async fn live_archive_shows_new_prompt_without_traversing_older_pages() {
    use axum::{extract::Query, routing::get, Json, Router};
    use serde_json::json;
    use std::collections::BTreeMap;
    let server = Router::new().route("/api/session/ses_test/message", get(
        |Query(query): Query<BTreeMap<String, String>>| async move {
            assert_eq!(query.get("limit").map(String::as_str), Some("16"));
            assert_eq!(query.get("factory_archive").map(String::as_str), Some("1"));
            Json(match (query.get("order").map(String::as_str), query.get("cursor").map(String::as_str)) {
                (Some("desc"), None) => json!({"data":[{"id":"reply"},{"id":"current-prompt"}],"positions":{"reply":49,"current-prompt":47},"cursor":{"next":"older"}}),
                (Some("asc"), None) => json!({"data":[{"id":"old-prompt"}],"positions":{"old-prompt":0},"cursor":{"next":"newer"}}),
                (None, Some("newer")) => json!({"data":[{"id":"current-prompt"},{"id":"reply"}],"positions":{"reply":49,"current-prompt":47},"cursor":{"next":null}}),
                _ => panic!("unexpected archive request: {query:?}"),
            })
        },
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "test".into()).unwrap();
    let live = client.live_archive_page("ses_test").await.unwrap();
    let mut expected=vec![json!({"id":"current-prompt"}), json!({"id":"reply"})];
    for (message,position) in expected.iter_mut().zip([47,49]) {factory_core::conversation_order::wrap(message,position);}
    assert_eq!(live, expected);
    let (old, next) = client.archive_page("ses_test", None).await.unwrap();
    let mut expected=json!({"id":"old-prompt"});
    factory_core::conversation_order::wrap(&mut expected,0);
    assert_eq!(old, vec![expected]);
    assert_eq!(client.archive_page("ses_test", next.as_deref()).await.unwrap(), (live, None));
    server.abort();
}

#[tokio::test]
async fn archive_and_excerpt_timeouts_are_retryable_observations_not_runner_failures() {
    use axum::{routing::get, Router};
    let app = Router::new().route("/api/session/ses_test/message", get(|| async {
        std::future::pending::<()>().await;
        StatusCode::OK
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut client = OpenCodeClient::from_credentials(url, "test".into()).unwrap();
    client.client = Client::builder().timeout(Duration::from_millis(50)).build().unwrap();
    let errors = [
        client.archive_page("ses_test", Some("next-page")).await.err().unwrap(),
        client.excerpt("ses_test", "msg_test").await.err().unwrap(),
    ];
    server.abort();
    for error in errors {
        assert!(error.downcast_ref::<ObservationReadFailed>().is_some(), "{error:#}");
    }
}

#[tokio::test]
async fn switches_model_and_checks_the_native_session_receipt() {
    use axum::{http::StatusCode, routing::get, Json, Router};
    use std::sync::{Arc, Mutex};
    let active = Arc::new(Mutex::new(serde_json::json!({"providerID":"old","id":"old"})));
    let read = Arc::clone(&active);
    let server = Router::new().route("/api/session/ses_test/model", axum::routing::post(
        move |Json(body): Json<serde_json::Value>| async move {
            if body["model"]["id"] != "ignored" { *active.lock().unwrap() = body["model"].clone(); }
            StatusCode::NO_CONTENT
        },
    )).route("/api/session/ses_test",get(move || async move {
        Json(serde_json::json!({"data":{"id":"ses_test","model":*read.lock().unwrap()}}))
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url,"test".into()).unwrap();
    client.set_session_model("ses_test","provider","selected").await.unwrap();
    assert!(client.set_session_model("ses_test","provider","ignored").await.is_err());
    server.abort();
}

#[tokio::test]
async fn engineer_readiness_requires_native_registration_at_the_exact_location() {
    use axum::{extract::Query, http::StatusCode, response::IntoResponse, routing::get, Json, Router};
    use std::sync::{Arc,Mutex};
    let registered=Arc::new(Mutex::new(false));
    let selected=registered.clone();
    let app=Router::new().route("/api/agent/factory-project-engineer",get(move |Query(query):Query<std::collections::HashMap<String,String>>| {
        assert_eq!(query.get("location[directory]").unwrap(),"/factory/project");
        let active=*selected.lock().unwrap();
        async move {
            if !active {return StatusCode::NOT_FOUND.into_response();}
            Json(serde_json::json!({"location":{"directory":"/factory/project"},"data":{
                "id":factory_protocol::releases::ENGINEER_AGENT,"mode":"primary"
            }})).into_response()
        }
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    let error=client.require_engineer_agent("/factory/project").await.unwrap_err();
    assert!(error.to_string().contains("kein Prompt gesendet"));
    *registered.lock().unwrap()=true;
    client.require_engineer_agent("/factory/project").await.unwrap();
    server.abort();
}

#[tokio::test]
async fn unchanged_session_permissions_are_read_only() {
    use axum::{routing::get, Json, Router};
    let rules=serde_json::json!([{"action":"read","resource":"*","decision":"allow"}]);
    let persisted=rules.clone();
    // No PATCH route: an unnecessary write would fail with HTTP 405.
    let app=Router::new().route("/api/session/ses_permissions",get(move || {
        let permissions=persisted.clone();
        async move {Json(serde_json::json!({"data":{"id":"ses_permissions","permissions":permissions}}))}
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    client.ensure_session_permissions("ses_permissions",&rules).await.unwrap();
    client.ensure_session_permissions("ses_permissions",&rules).await.unwrap();
    server.abort();
}

#[tokio::test]
async fn engineer_creation_selects_its_native_agent_and_keeps_rejection_details() {
    use axum::{http::StatusCode, routing::post, Json, Router};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let attempts=Arc::new(AtomicUsize::new(0));
    let calls=attempts.clone();
    let app=Router::new().route("/api/session",post(move |Json(body):Json<serde_json::Value>| {
        assert_eq!(body["agent"],factory_protocol::releases::ENGINEER_AGENT);
        assert_eq!(body["location"]["directory"],"/factory/project");
        assert_eq!(body["metadata"]["factory_command"],"command");
        calls.fetch_add(1,Ordering::SeqCst);
        async {
            (StatusCode::BAD_REQUEST,Json(serde_json::json!({"issues":[{
                "path":["model","id"],"code":"invalid_type","input":"secret","message":"secret"
            }]})))
        }
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
    let task=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    let error=client.create_engineer_session("ses_test","/factory/project","command","provider","model",
        serde_json::json!([])).await.unwrap_err();
    let failure=error.downcast_ref::<RequestFailure>().unwrap();
    assert!(failure.permanent());
    assert!(failure.to_string().contains("POST /api/session (model.id: invalid_type)"));
    assert!(!failure.to_string().contains("secret"));
    assert_eq!(attempts.load(Ordering::SeqCst),1,"A rejected request is not repeated by the adapter");
    task.abort();
}

#[tokio::test]
async fn engineer_agent_switch_preserves_history_and_requires_confirmation() {
    use axum::{http::StatusCode, routing::{get, post}, Json, Router};
    use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}};
    let active=Arc::new(Mutex::new("build".to_owned()));
    let read=active.clone();
    let update=active.clone();
    let ignored=Arc::new(AtomicBool::new(false));
    let reject=ignored.clone();
    let writes=Arc::new(AtomicUsize::new(0));
    let count=writes.clone();
    let session=Router::new().route("/api/session/ses_engineer",get(move || {
        let agent=read.lock().unwrap().clone();
        async move { Json(serde_json::json!({"data":{"id":"ses_engineer","agent":agent,
            "metadata":{"factory_command":"original"},"title":"Existing conversation"}})) }
    })).route("/api/session/ses_engineer/agent",post(move |Json(body):Json<serde_json::Value>| {
        assert_eq!(body,serde_json::json!({"agent":factory_protocol::releases::ENGINEER_AGENT}));
        count.fetch_add(1,Ordering::SeqCst);
        if !reject.load(Ordering::SeqCst) {
            *update.lock().unwrap()=body["agent"].as_str().unwrap().into();
        }
        async { StatusCode::NO_CONTENT }
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,session).await.unwrap()});
    let client=OpenCodeClient::from_credentials(url,"test".into()).unwrap();
    client.set_engineer_agent("ses_engineer").await.unwrap();
    client.set_engineer_agent("ses_engineer").await.unwrap();
    assert_eq!(writes.load(Ordering::SeqCst),1,"already selected agents need no new switch");
    let session=client.session("ses_engineer").await.unwrap().unwrap();
    assert_eq!(session["metadata"]["factory_command"],"original");
    assert_eq!(session["title"],"Existing conversation");
    ignored.store(true,Ordering::SeqCst);
    // A server acknowledging but not persisting a selection must not admit input.
    *active.lock().unwrap()="build".into();
    assert!(client.set_engineer_agent("ses_engineer").await.is_err());
    server.abort();
}

impl OpenCodeClient {
    /// A local, user-facing entry into OpenCode's provider and MCP sign-in UI.
    pub async fn project_terminal_command(
        &self,
        directory: &Path,
    ) -> Result<std::process::Command> {
        ensure!(
            matches!(self.status().await, OpenCodeStatus::Ready { .. }),
            "OpenCode-Service nicht erreichbar oder inkompatibel"
        );
        let directory = fs::canonicalize(directory)?;
        ensure!(directory.is_dir(), "Projektarbeitsordner fehlt");
        let mut command = std::process::Command::new("opencode");
        command
            .args(["--server", self.registration.url.as_str()])
            .arg(&directory)
            .current_dir(directory)
            .env("OPENCODE_PASSWORD", &self.registration.password)
            .env_remove("FACTORY_TOKEN")
            .env_remove("FACTORY_TOKEN_FILE");
        Ok(command)
    }
    /// Read-only status, deliberately not a paid model probe or credential export.
    pub async fn readiness(&self, directory: &str, provider: &str, model: &str) -> Result<String> {
        ensure!(
            matches!(self.status().await, OpenCodeStatus::Ready { .. }),
            "OpenCode-Service nicht erreichbar oder inkompatibel"
        );
        let mut lines = vec!["OpenCode-V2-Service erreichbar".to_string()];
        if provider.is_empty() || model.is_empty() {
            lines.push("Projektmodell fehlt: Provider-ID und Modell-ID explizit konfigurieren. Kein automatisches Ersatzmodell.".into());
        } else {
            lines.push(format!("Projektmodell: {provider}/{model}"));
        }
        for (path, label) in [("/api/integration", "Anmeldungen"), ("/api/mcp", "MCP")] {
            let value = self.location_get(path, directory).await?;
            let items = value
                .as_array()
                .context("Invalid OpenCode status response")?;
            if items.is_empty() {
                lines.push(format!("{label}: keine Eintraege"));
            }
            for item in items {
                if path == "/api/mcp" {
                    let name = item["name"].as_str().unwrap_or("?");
                    let status = item["status"]["status"].as_str().unwrap_or("unknown");
                    lines.push(format!(
                        "MCP {name}: {status}{}",
                        if status == "needs_auth" {
                            " — in OpenCode /mcps anmelden"
                        } else {
                            ""
                        }
                    ));
                } else {
                    let name = item["name"].as_str().unwrap_or("?");
                    let count = item["connections"].as_array().map_or(0, Vec::len);
                    if count == 0 && !item["id"].as_str().is_some_and(|id| id == provider) {
                        continue;
                    }
                    let needs_auth = item["connections"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|c| c["status"]["status"] == "needs_auth"));
                    lines.push(format!(
                        "Anmeldung {name}: {}",
                        if needs_auth {
                            "Anmeldung abgelaufen oder erforderlich — OpenCode oeffnen"
                        } else if count == 0 {
                            "keine Verbindung hinterlegt"
                        } else {
                            "Verbindung hinterlegt (kein Modellaufruf getestet)"
                        }
                    ));
                }
            }
        }
        lines.push("\nOAuth/Provider und MCP-Anmeldung: Projektliste → o → OpenCode-Anmeldedialoge.\nStatus erneut mit r pruefen. Hinterlegte Verbindungen beweisen keine gueltigen Tokens oder Modellverfuegbarkeit.".into());
        Ok(lines
            .join("\n")
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .collect())
    }
    async fn location_get(&self, path: &str, directory: &str) -> Result<serde_json::Value> {
        let response = self
            .client
            .get(format!(
                "{}{}",
                self.registration.url.trim_end_matches('/'),
                path
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("location[directory]", directory)])
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("OpenCode-Verbindung nicht verfuegbar"))?;
        ensure!(
            response.status().is_success(),
            "OpenCode-Status HTTP {}",
            response.status().as_u16()
        );
        let value: serde_json::Value = response
            .json()
            .await
            .context("Invalid OpenCode status response")?;
        ensure!(
            value["location"]["directory"] == directory,
            "OpenCode-Status gehoert zu anderem Projektordner"
        );
        Ok(value["data"].clone())
    }
    pub async fn claude_agent_models(&self, directory: Option<&str>) -> Result<Vec<String>> {
        let response = self.client
            .get(format!("{}/api/model", self.registration.url.trim_end_matches('/')))
            .query(&directory.map(|directory| [("location[directory]", directory)]))
            .basic_auth("opencode", Some(&self.registration.password))
            .timeout(std::time::Duration::from_secs(3))
            .send().await?.error_for_status()?;
        claude_agent_model_ids(&response.json().await?)
    }

    /// Whether OpenCode already holds a Claude Agent credential; credentials are not per directory.
    pub async fn claude_agent_connected(&self, directory: &str) -> Result<bool> {
        claude_agent_has_connection(&self.integrations(directory).await?)
    }

    /// OpenCode's reason why the linked Claude Code login cannot be used, if any.
    pub async fn claude_agent_login_problem(&self, directory: &str) -> Result<Option<String>> {
        claude_agent_login_problem(&self.integrations(directory).await?)
    }

    async fn integrations(&self, directory: &str) -> Result<serde_json::Value> {
        let response = self.client
            .get(format!("{}/api/integration", self.registration.url.trim_end_matches('/')))
            .query(&[("location[directory]", directory)])
            .basic_auth("opencode", Some(&self.registration.password))
            .timeout(std::time::Duration::from_secs(3))
            .send().await?.error_for_status()?;
        Ok(response.json().await?)
    }

    /// Connects Claude Agent for this project directory to the Claude Code login on this machine.
    pub async fn connect_claude_agent(&self, directory: &str) -> Result<()> {
        self.client
            .post(format!("{}/api/integration/claude-agent/connect/external", self.registration.url.trim_end_matches('/')))
            .query(&[("location[directory]", directory)])
            .basic_auth("opencode", Some(&self.registration.password))
            .json(&serde_json::json!({"methodID": "claude-login"}))
            .timeout(std::time::Duration::from_secs(10))
            .send().await?.error_for_status()
            .context("OpenCode konnte Claude Agent nicht verbinden")?;
        Ok(())
    }

    pub async fn default_model(&self, directory: &str) -> Result<(String, String)> {
        let response = self
            .client
            .get(format!(
                "{}/api/model/default",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("location[directory]", directory)])
            .send()
            .await?;
        ensure!(
            response.status().is_success(),
            "OpenCode default model unavailable"
        );
        let value: serde_json::Value = response.json().await?;
        ensure!(
            value["location"]["directory"] == directory,
            "Default model belongs to another location"
        );
        let model = &value["data"];
        let provider = model["providerID"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("No default provider; OpenCode sign-in required")?;
        let id = model["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("No default model; OpenCode sign-in required")?;
        Ok((provider.into(), id.into()))
    }
    pub async fn compact(&self, session: &str, id: &str) -> Result<factory_core::CompactionState> {
        use factory_core::CompactionState;
        safe_id(session)?;
        safe_id(id)?;
        let response = self
            .client
            .post(format!(
                "{}/api/session/{session}/compact",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .json(&serde_json::json!({"id":id,"delivery":"steer"}))
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Compaction delivery uncertain"))?;
        if matches!(
            response.status(),
            StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND
        ) {
            return Ok(CompactionState::Rejected);
        }
        ensure!(
            response.status().is_success(),
            "Compaction admission uncertain"
        );
        let value: serde_json::Value = response
            .json()
            .await
            .map_err(|_| anyhow::anyhow!("Compaction admission response invalid"))?;
        ensure!(
            value["data"]["id"] == id
                && value["data"]["sessionID"] == session
                && value["data"]["type"] == "compaction",
            "Compaction admission identity differs"
        );
        Ok(CompactionState::Admitted)
    }
    pub async fn compaction_state(
        &self,
        session: &str,
        id: &str,
    ) -> Result<factory_core::CompactionState> {
        use factory_core::CompactionState;
        if let Some(message) = self.message(session, id).await? {
            ensure!(
                message["id"] == id
                    && message["type"] == "compaction"
                    && message["reason"] == "manual",
                "Compaction message identity differs"
            );
            return Ok(match message["status"].as_str() {
                Some("running") => CompactionState::Running,
                Some("completed") => CompactionState::Succeeded,
                Some("failed") => CompactionState::Failed,
                _ => anyhow::bail!("Unknown compaction message state"),
            });
        }
        let inbox = self.session_items(session, "inbox").await?;
        if let Some(item) = inbox
            .as_array()
            .context("Invalid compaction inbox")?
            .iter()
            .find(|v| v["id"] == id)
        {
            ensure!(
                item["type"] == "compaction" && item["sessionID"] == session,
                "Compaction inbox identity differs"
            );
            return Ok(CompactionState::Admitted);
        }
        Ok(CompactionState::Unknown)
    }
    /// Lossless projected message page, oldest first. Opaque cursors are not combined with order.
    pub async fn archive_page(
        &self,
        session: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<serde_json::Value>, Option<String>)> {
        self.archive_page_in_order(session, cursor, "asc").await
    }

    /// Sample the live end of a shared session in chronological order.
    pub async fn live_archive_page(&self, session: &str) -> Result<Vec<serde_json::Value>> {
        let (mut messages, _) = self.archive_page_in_order(session, None, "desc").await?;
        messages.reverse();
        Ok(messages)
    }

    async fn archive_page_in_order(
        &self,
        session: &str,
        cursor: Option<&str>,
        order: &str,
    ) -> Result<(Vec<serde_json::Value>, Option<String>)> {
        safe_id(session)?;
        let mut request = self
            .client
            .get(format!(
                "{}/api/session/{session}/message",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("limit", "16"), ("factory_archive", "1")]);
        request = if let Some(cursor) = cursor {
            request.query(&[("cursor", cursor)])
        } else {
            request.query(&[("order", order)])
        };
        let mut response = request.send().await
            .context(ObservationReadFailed("OpenCode archive transport unavailable".into()))?;
        if !response.status().is_success() {
            return Err(ObservationReadFailed(format!("OpenCode archive HTTP {}", response.status().as_u16())).into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await
            .context(ObservationReadFailed("OpenCode archive response interrupted".into()))? {
            ensure!(
                bytes.len() + chunk.len() <= 8 * 1024 * 1024 - 4096,
                "Archive page exceeds 8 MiB; no truncation applied"
            );
            bytes.extend_from_slice(&chunk);
        }
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        let mut messages = value["data"]
            .as_array()
            .context("Archive messages missing")?
            .clone();
        ensure!(messages.len() <= 16, "Archive page limit exceeded");
        let cursors = value["cursor"]
            .as_object()
            .context("Archive cursor missing")?;
        let next = match cursors.get("next") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(s)) if s.len() <= 4096 => Some(s.clone()),
            _ => anyhow::bail!("Invalid archive cursor"),
        };
        ensure!(
            next.as_deref() != cursor || next.is_none(),
            "Archive cursor did not advance"
        );
        self.attach_positions(&value,&mut messages)?;
        Ok((messages, next))
    }
    /// Newest page only; return oldest-to-newest for display. Never interpret a failed read as empty.
    pub async fn excerpt(
        &self,
        session: &str,
        prompt_id: &str,
    ) -> Result<(Vec<factory_core::ExcerptMessage>, bool, Option<String>)> {
        safe_id(session)?;
        let mut response = self
            .client
            .get(format!(
                "{}/api/session/{session}/message?order=desc&limit=32",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .send()
            .await.context(ObservationReadFailed("OpenCode excerpt transport unavailable".into()))?;
        if !response.status().is_success() {
            return Err(ObservationReadFailed(format!("OpenCode excerpt HTTP {}", response.status().as_u16())).into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await
            .context(ObservationReadFailed("OpenCode excerpt response interrupted".into()))? {
            ensure!(
                bytes.len() + chunk.len() <= 8 * 1024 * 1024,
                "Session excerpt response too large"
            );
            bytes.extend_from_slice(&chunk);
        }
        let page = serde_json::from_slice(&bytes)?;
        let older_prompt_confirmed = excerpt::prompt_may_be_on_older_page(&page)
            && self.message(session, prompt_id).await.ok().flatten()
                .is_some_and(|message| message["id"] == prompt_id && message["type"] == "user");
        let activity = excerpt::activity(&page, prompt_id, older_prompt_confirmed);
        let (messages, older_omitted) = excerpt::project(page)?;
        Ok((messages, older_omitted, activity))
    }
    pub async fn interrupt(&self, session: &str) -> Result<()> {
        safe_id(session)?;
        self.request(
            Method::POST,
            &format!("/api/session/{session}/interrupt?resume=false"),
            None,
        )
        .await?;
        Ok(())
    }
    /// Stop the running turn without automatically resuming pending input.
    /// Explicit interrupt-and-resume delivery uses `interrupt_and_resume` instead.
    pub async fn interrupt_turn(&self, session: &str) -> Result<()> {
        safe_id(session)?;
        let value = self.request(Method::POST,
            &format!("/api/session/{session}/interrupt?resume=false"), None).await?
            .context("Native interruption endpoint is unavailable")?;
        ensure!(value["interrupted"].as_bool().or_else(|| value["data"]["interrupted"].as_bool()).is_some(),
            "Invalid native interruption response");
        Ok(())
    }

    /// A retry must stop only the turn pinned before the first delivery attempt.
    /// In particular, a lost response is not permission to stop a newer turn.
    pub async fn interrupt_turn_if_current(&self, session: &str, busy: f64) -> Result<()> {
        let current = self.session(session).await?.context("OpenCode interrupt session missing")?;
        ensure!(current["id"] == session, "OpenCode interrupt session identity differs");
        // The native interrupt endpoint is authoritative and already no-ops at
        // idle. An extra activity read can suppress a requested stop during a
        // transition and let the caller settle it without ever dispatching it.
        if current.pointer("/time/busy").and_then(serde_json::Value::as_f64) == Some(busy) {
            self.interrupt_turn(session).await?;
        }
        Ok(())
    }
    pub async fn question_detail(
        &self,
        session: &str,
        kind: QuestionKind,
        id: &str,
    ) -> Result<Option<serde_json::Value>> {
        safe_id(session)?;
        safe_id(id)?;
        let resource = match kind {
            QuestionKind::Form => "form",
            QuestionKind::Permission => "permission",
        };
        Ok(self
            .request(
                Method::GET,
                &format!("/api/session/{session}/{resource}/{id}"),
                None,
            )
            .await?
            .map(|v| v["data"].clone()))
    }
    pub async fn reply_question(
        &self,
        session: &str,
        kind: QuestionKind,
        id: &str,
        answer: &serde_json::Value,
    ) -> Result<QuestionState> {
        safe_id(session)?;
        safe_id(id)?;
        let resource = match kind {
            QuestionKind::Form => "form",
            QuestionKind::Permission => "permission",
        };
        let body = if kind == QuestionKind::Form {
            serde_json::json!({"answer":answer})
        } else {
            answer.clone()
        };
        let response = self
            .client
            .post(format!(
                "{}/api/session/{session}/{resource}/{id}/reply",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .json(&body)
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Question reply transport uncertain"))?;
        Ok(if response.status().is_success() {
            QuestionState::Answered
        } else if response.status() == StatusCode::BAD_REQUEST {
            QuestionState::Rejected
        } else {
            QuestionState::Unknown
        })
    }
    pub fn endpoint(&self) -> &str {
        &self.registration.url
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<Option<serde_json::Value>> {
        let observing = method == Method::GET;
        let mut request = self
            .client
            .request(
                method.clone(),
                format!("{}{}", self.registration.url.trim_end_matches('/'), path),
            )
            .basic_auth("opencode", Some(&self.registration.password));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .await
            .map_err(|_| {
                if observing {
                    anyhow::Error::new(ObservationReadFailed("OpenCode read transport unavailable".into()))
                } else {
                    anyhow::anyhow!("OpenCode transport unavailable")
                }
            })?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let response=match RequestFailure::check_response(response,method,path).await {
            Ok(response)=>response,
            Err(failure)=>{
                let diagnostic = failure.to_string();
                let error = anyhow::Error::new(failure);
                return Err(if observing { error.context(ObservationReadFailed(diagnostic)) } else { error });
            }
        };
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(Some(serde_json::Value::Null));
        }
        Ok(Some(response.json().await.map_err(|_| {
            if observing {
                anyhow::Error::new(ObservationReadFailed("Invalid OpenCode read response".into()))
            } else {
                anyhow::anyhow!("Invalid OpenCode response")
            }
        })?))
    }
    pub async fn session(&self, id: &str) -> Result<Option<serde_json::Value>> {
        safe_id(id)?;
        Ok(self
            .request(Method::GET, &format!("/api/session/{id}"), None)
            .await?
            .map(|v| v["data"].clone()))
    }

    pub async fn delete_session(&self, id: &str) -> Result<()> {
        safe_id(id)?;
        self.request(Method::DELETE, &format!("/api/session/{id}"), None).await?;
        ensure!(self.session(id).await?.is_none(), "OpenCode session removal not confirmed");
        Ok(())
    }

    /// Delete only an idle Factory-owned session at the expected location.
    /// Missing sessions make a lost delete receipt safe to retry.
    pub async fn delete_idle_factory_session(&self, id: &str, owner: &str,
        matches_location: impl FnOnce(&serde_json::Value) -> bool) -> Result<()> {
        let Some(session) = self.session(id).await? else { return Ok(()); };
        ensure!(matches_factory_session(&session, id, owner) && matches_location(&session),
            "OpenCode-Session entspricht nicht der registrierten Ausführung");
        ensure!(!self.active(id).await?, "OpenCode-Session ist noch aktiv");
        for kind in ["inbox", "form", "permission"] {
            ensure!(self.session_items(id, kind).await?.as_array().is_some_and(|items| items.is_empty()),
                "OpenCode-Session hat noch offene Eingaben");
        }
        self.ensure_no_session_children(id).await?;
        self.delete_session(id).await
    }
    /// Session deletion cascades to children. Refuse rather than erase an unscoped fork.
    pub async fn ensure_no_session_children(&self, id: &str) -> Result<()> {
        safe_id(id)?;
        let response = self.request(Method::GET, &format!("/api/session?parentID={id}&limit=1"), None)
            .await?.context("OpenCode child-session query unavailable")?;
        ensure!(response["data"].as_array().is_some_and(|children| children.is_empty())
            && response["cursor"]["next"].is_null(),
            "Die Session hat verknüpfte Kind-Sessions. Diese zuerst unabhängig sichern und ihre Löschung ausdrücklich freigeben.");
        Ok(())
    }

    pub async fn session_children(&self, id: &str, cursor: Option<&str>) -> Result<(Vec<serde_json::Value>, Option<String>)> {
        safe_id(id)?;
        let mut query = self.client.get(format!("{}/api/session",self.registration.url.trim_end_matches('/')))
            .basic_auth("opencode", Some(&self.registration.password)).query(&[("parentID",id),("limit","16")]);
        if let Some(cursor) = cursor { query = query.query(&[("cursor",cursor)]); }
        let response = query.send().await?.error_for_status()?;
        let value: serde_json::Value = response.json().await?;
        let children = value["data"].as_array().context("Child session page missing")?.clone();
        ensure!(children.len() <= 16 && children.iter().all(|c|c["parentID"]==id), "Unexpected child session page");
        let next = match value["cursor"].get("next") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(next)) if next.len() <= 4096 && Some(next.as_str()) != cursor => Some(next.clone()),
            _ => anyhow::bail!("Invalid child session cursor"),
        };
        Ok((children,next))
    }
    /// Open the original terminal client on an existing, location-checked session.
    /// Credentials are inherited through the child environment, never command-line arguments.
    pub async fn terminal_command(
        &self,
        id: &str,
        directory: &Path,
    ) -> Result<std::process::Command> {
        ensure!(
            matches!(self.status().await, OpenCodeStatus::Ready { .. }),
            "OpenCode-Service nicht erreichbar oder inkompatibel"
        );
        let session = self.session(id).await?.context(
            "Session existiert in diesem OpenCode-Service nicht; keine neue Session angelegt",
        )?;
        ensure!(
            session["id"].as_str() == Some(id),
            "OpenCode returned a different session"
        );
        let actual = session["location"]["directory"]
            .as_str()
            .context("Session location missing")?;
        ensure!(
            fs::canonicalize(actual)? == fs::canonicalize(directory)?,
            "Session und Arbeitsordner stimmen nicht ueberein"
        );
        let mut command = std::process::Command::new("opencode");
        command
            .args(["--server", self.registration.url.as_str(), "--session", id])
            .arg(directory)
            .current_dir(directory)
            .env("OPENCODE_PASSWORD", &self.registration.password)
            .env_remove("FACTORY_TOKEN")
            .env_remove("FACTORY_TOKEN_FILE");
        Ok(command)
    }
    pub async fn create_session(
        &self,
        id: &str,
        directory: &str,
        command: &str,
        provider: &str,
        model: &str,
        permissions: Option<serde_json::Value>,
        direct: bool,
    ) -> Result<()> {
        self.create_session_as(id,directory,command,provider,model,permissions,direct,"build").await
    }

    pub async fn create_engineer_session(&self, id: &str, directory: &str, command: &str,
        provider: &str, model: &str, permissions: serde_json::Value) -> Result<()> {
        self.create_session_as(id,directory,command,provider,model,Some(permissions),false,
            factory_protocol::releases::ENGINEER_AGENT).await
    }

    async fn create_session_as(&self, id: &str, directory: &str, command: &str,
        provider: &str, model: &str, permissions: Option<serde_json::Value>, direct: bool, agent: &str) -> Result<()> {
        safe_id(id)?;
        let mut metadata = serde_json::json!({"factory_command":command});
        if direct {
            metadata["factory_direct"] = serde_json::Value::Bool(true);
        }
        let result = self
            .request(
                Method::POST,
                "/api/session",
                Some(serde_json::json!({
                    "id":id,"agent":agent,
                    "location":{"directory":directory},"model":{"providerID":provider,"id":model},
                    "metadata":metadata,
                    "permissions": permissions
                })),
            )
            .await?;
        ensure!(
            result
                .as_ref()
                .and_then(|v| v.pointer("/data/id"))
                .and_then(|v| v.as_str())
                == Some(id),
            "Session creation not confirmed"
        );
        Ok(())
    }

    pub async fn repo_skill_paths(&self, directory: &str) -> Result<serde_json::Value> {
        self.location_get("/api/skill", directory).await
    }

    /// Configuration hot reload can lag a file write. Never submit model input
    /// until the native location has actually registered the Engineer.
    pub async fn require_engineer_agent(&self, directory: &str) -> Result<()> {
        let id=factory_protocol::releases::ENGINEER_AGENT;
        let agent=self.location_get(&format!("/api/agent/{id}"),directory).await
            .context("Factory-Engineer ist an diesem OpenCode-Workspace nicht registriert; kein Prompt gesendet")?;
        ensure!(agent["id"]==id && agent["mode"]=="primary",
            "OpenCode hat die Factory-Engineer-Registrierung nicht bestätigt; kein Prompt gesendet");
        Ok(())
    }

    /// Reconcile rules without rewriting an already matching session.
    pub async fn ensure_session_permissions(&self, id: &str, permissions: &serde_json::Value) -> Result<()> {
        safe_id(id)?;
        if self.session(id).await?.as_ref().is_some_and(|session|
            session["id"] == id && session.get("permissions") == Some(permissions)) { return Ok(()); }
        self.set_session_permissions(id, permissions).await
    }

    /// Explicit updates must be acknowledged even if existing rules match.
    pub async fn set_session_permissions(&self, id: &str, permissions: &serde_json::Value) -> Result<()> {
        safe_id(id)?;
        // Native V2 session.update acknowledges with 204 No Content. Confirm
        // the persisted rules with a separate read, not a nonexistent PATCH body.
        self.request(Method::PATCH, &format!("/api/session/{id}"),
            Some(serde_json::json!({"permissions":permissions}))).await?
            .context("OpenCode session missing while updating permissions")?;
        let updated = self.session(id).await?;
        ensure!(updated.as_ref().is_some_and(|session|
            session["id"] == id && session.get("permissions") == Some(permissions)),
            "OpenCode did not confirm the session permissions");
        Ok(())
    }

    /// Switch existing Engineer sessions too, without replacing their history.
    pub async fn set_engineer_agent(&self, id: &str) -> Result<()> {
        safe_id(id)?;
        let session = self.session(id).await?.context("OpenCode Engineer session missing")?;
        let agent = factory_protocol::releases::ENGINEER_AGENT;
        if session["agent"] == agent { return Ok(()); }
        self.request(Method::POST, &format!("/api/session/{id}/agent"),
            Some(serde_json::json!({"agent":agent}))).await?
            .context("OpenCode Engineer session missing while switching agent")?;
        let updated = self.session(id).await?;
        ensure!(updated.is_some_and(|session| session["id"] == id && session["agent"] == agent),
            "OpenCode did not confirm the Engineer agent");
        Ok(())
    }

    pub async fn set_session_model(&self, id: &str, provider: &str, model: &str) -> Result<()> {
        safe_id(id)?;
        self.request(Method::POST, &format!("/api/session/{id}/model"),
            Some(serde_json::json!({"model":{"providerID":provider,"id":model}}))).await?
            .context("OpenCode session missing while updating model")?;
        let updated = self.session(id).await?;
        ensure!(updated.is_some_and(|session| session["id"] == id && session["model"]["providerID"] == provider
            && session["model"]["id"] == model), "OpenCode did not confirm the session model");
        Ok(())
    }

    pub async fn local_mcp_statuses(&self, directory: &str) -> Result<std::collections::BTreeMap<String, String>> {
        let data = self.location_get("/api/mcp", directory).await?;
        data.as_array().context("MCP status list missing")?.iter().map(|entry| {
            Ok((
                entry["name"].as_str().context("MCP name missing")?.to_owned(),
                entry["status"]["status"].as_str().context("MCP status missing")?.to_owned(),
            ))
        }).collect()
    }

    pub async fn connect_local_mcp(&self, directory: &str, name: &str, command: &[String]) -> Result<()> {
        self.connect_mcp(directory, name, serde_json::json!({"type":"local","command":command,
            "codemode":false,"pool":false,"timeout":{"startup":5000,"catalog":5000}})).await
    }

    pub async fn connect_remote_mcp(&self, directory: &str, name: &str, url: &str, token: &str) -> Result<()> {
        self.connect_mcp(directory, name, serde_json::json!({"type":"remote","url":url,
            "headers":{"Authorization":format!("Bearer {token}")},"oauth":false,
            "codemode":false,"pool":false,"timeout":{"startup":8000,"catalog":8000}})).await
    }

    pub async fn remove_local_mcp_probe(&self, directory: &str) {
        // Fixed name; this endpoint is used only in a fresh, private probe location.
        let _ = self.client.delete(format!(
            "{}/api/experimental/mcp/yf-local-probe", self.registration.url.trim_end_matches('/')
        )).basic_auth("opencode", Some(&self.registration.password))
            .query(&[("location[directory]", directory)])
            .timeout(std::time::Duration::from_secs(4)).send().await;
    }

    async fn connect_mcp(&self, directory: &str, name: &str, config: serde_json::Value) -> Result<()> {
        ensure!(!name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'), "Invalid MCP name");
        let response = self.client.put(format!(
            "{}/api/experimental/mcp/{name}", self.registration.url.trim_end_matches('/')
        )).basic_auth("opencode", Some(&self.registration.password))
            .query(&[("location[directory]", directory)])
            .json(&serde_json::json!({"config":config}))
            .send().await.map_err(|error| error.without_url())
            .with_context(|| format!("OpenCode MCP-Registrierung für {name} nicht erreichbar"))?;
        if response.status() != StatusCode::NO_CONTENT {
            return Err(McpRegistrationRejected(response.status()).into());
        }
        Ok(())
    }
    /// Archive without deleting history. Repeating this update is a native no-op.
    pub async fn archive_session(&self, session: &str) -> Result<()> {
        self.set_session_archived(session, true).await
    }
    pub async fn set_session_archived(&self, session: &str, archived: bool) -> Result<()> {
        safe_id(session)?;
        let updated = self
            .request(
                Method::PATCH,
                &format!("/api/session/{session}"),
                Some(serde_json::json!({"archived": archived})),
            )
            .await?;
        ensure!(
            updated.is_some(),
            "OpenCode session disappeared while changing archive state"
        );
        Ok(())
    }
    pub async fn prompt(&self, session: &str, id: &str, text: &str) -> Result<()> {
        self.prompt_with_images(session, id, text, &[]).await
    }
    pub async fn prompt_with_images(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
    ) -> Result<()> {
        self.prompt_with_files(session, id, text, images, &[]).await
    }
    pub async fn prompt_with_files(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
    ) -> Result<()> {
        self.submit_prompt(session, id, text, images, files, false, false, true).await
    }

    pub async fn queue_prompt_with_files(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
    ) -> Result<()> {
        self.submit_prompt(session, id, text, images, files, true, false, true).await
    }

    /// Runner already verified and materialized files; text contains their usable local paths.
    /// Preserve original digests for receipt reconciliation, but do not send opaque binaries
    /// to the model provider as native attachments.
    pub async fn prompt_with_materialized_files(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
        queue: bool,
    ) -> Result<()> {
        self.submit_prompt(session, id, text, images, files, queue, true, true).await
    }

    /// Admit input without starting execution. The caller must explicitly wake
    /// this exact item after checking for cancellation.
    pub async fn stage_materialized_prompt(&self, session: &str, id: &str, text: &str,
        images: &[factory_core::PromptImage], files: &[factory_core::PromptFile]) -> Result<()> {
        self.submit_prompt(session, id, text, images, files, true, true, false).await
    }

    async fn submit_prompt(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
        queue: bool,
        materialized: bool,
        resume: bool,
    ) -> Result<()> {
        safe_id(session)?;
        safe_id(id)?;
        factory_core::validate_images(images).map_err(anyhow::Error::msg)?;
        factory_core::validate_files(files).map_err(anyhow::Error::msg)?;
        let mut body = serde_json::json!({"id":id,"text":text});
        if !resume { body["resume"] = serde_json::json!(false); }
        body["delivery"] = serde_json::json!(if queue { "queue" } else { "steer" });
        if !images.is_empty() || !files.is_empty() {
            body["files"] = serde_json::json!(images
                .iter()
                .map(|i| serde_json::json!({"uri":i.uri(),"name":i.name}))
                .chain(
                    files
                        .iter()
                        .filter(|f| !materialized || (
                            (f.mime.starts_with("text/") || matches!(f.mime.as_str(), "application/pdf" | "application/json"))
                            && f.data.len() <= factory_core::IMAGE_BYTES * 4 / 3 + 4
                        ))
                        .map(|f| serde_json::json!({"uri":f.uri(),"name":f.name}))
                )
                .collect::<Vec<_>>());
            body["metadata"] =
                serde_json::json!({"factory_images":factory_core::image_digest(images)});
            if !files.is_empty() {
                body["metadata"]["factory_files"] =
                    serde_json::json!(factory_core::files_digest(files));
            }
        }
        let value = self
            .request(
                Method::POST,
                &format!("/api/session/{session}/prompt"),
                Some(body),
            )
            .await?;
        ensure!(
            value
                .as_ref()
                .and_then(|v| v.pointer("/data/id"))
                .and_then(|v| v.as_str())
                == Some(id),
            "Prompt admission not confirmed"
        );
        ensure!(
            value
                .as_ref()
                .and_then(|v| v.pointer("/data/payload/text"))
                .and_then(|v| v.as_str())
                == Some(text),
            "Prompt payload differs"
        );
        Ok(())
    }
    pub async fn steer_inbox_prompt(&self, session: &str, id: &str) -> Result<bool> {
        self.set_inbox_prompt_delivery(session, id, "steer").await
    }

    /// Change custody of the existing inbox item, never submit another message.
    /// A missing item may already have been consumed; callers must reconcile history.
    pub async fn set_inbox_prompt_delivery(&self, session: &str, id: &str, delivery: &str) -> Result<bool> {
        safe_id(session)?;
        safe_id(id)?;
        ensure!(matches!(delivery, "queue" | "steer"), "Invalid inbox delivery");
        let inbox = self.session_items(session, "inbox").await?;
        let item = inbox.as_array().context("Invalid OpenCode inbox")?.iter().find(|item| item["id"] == id);
        let Some(item) = item else { return Ok(false) };
        if item["delivery"] == delivery {
            return self.resume_existing_inbox_prompt(session, id, delivery, item).await;
        }
        // Native PATCH is a transition, not an idempotent setter: repeating
        // steer -> steer (or queue -> queue) returns 409 in OpenCode 2.4.1.
        let response = self.client.patch(format!("{}/api/session/{session}/inbox/{id}",
            self.registration.url.trim_end_matches('/')))
            .basic_auth("opencode", Some(&self.registration.password))
            .json(&serde_json::json!({"delivery":delivery})).send().await?;
        if response.status().is_success() { return Ok(true); }
        if matches!(response.status(), StatusCode::CONFLICT | StatusCode::NOT_FOUND) {
            // Execution or another delivery pass can consume/change this item
            // between GET and PATCH. Reconcile only this identity, never replay it.
            let inbox = self.session_items(session, "inbox").await?;
            let item = inbox.as_array().context("Invalid OpenCode inbox")?.iter().find(|item| item["id"] == id);
            let Some(item) = item else { return Ok(false) };
            if item["delivery"] == delivery {
                return self.resume_existing_inbox_prompt(session, id, delivery, item).await;
            }
        }
        anyhow::bail!("OpenCode inbox delivery HTTP {}", response.status().as_u16())
    }

    async fn resume_existing_inbox_prompt(&self, session: &str, id: &str, delivery: &str,
        item: &serde_json::Value) -> Result<bool> {
        if delivery == "queue" { return Ok(true); }
        ensure!(item["type"] == "user", "Only user prompts support idempotent inbox wake");
        // Native prompt admission reconciles the SAME ID and wakes execution.
        // Keep the entire original payload, including native attachments.
        let mut body = item["payload"].clone();
        ensure!(body.is_object(), "Invalid OpenCode inbox payload");
        body["id"] = serde_json::json!(id);
        body["delivery"] = serde_json::json!(delivery);
        body["resume"] = serde_json::json!(true);
        let receipt = self.request(Method::POST, &format!("/api/session/{session}/prompt"), Some(body)).await?;
        ensure!(receipt.as_ref().is_some_and(|value| value["data"]["id"] == id
            && value["data"]["payload"] == item["payload"]), "OpenCode inbox wake receipt differs");
        Ok(true)
    }

    /// Native interruption preserves changes and resumes only steering/control input.
    /// External work is not guaranteed to stop when this request completes.
    pub async fn interrupt_and_resume(&self, session: &str) -> Result<bool> {
        safe_id(session)?;
        let value=self.request(Method::POST, &format!("/api/session/{session}/interrupt?resume=true"), None).await?
            .context("Native interruption endpoint is unavailable")?;
        value["interrupted"].as_bool().or_else(||value["data"]["interrupted"].as_bool())
            .context("Invalid native interruption response")
    }

    pub async fn cancel_inbox_prompt(&self, session: &str, id: &str) -> Result<()> {
        safe_id(session)?;
        safe_id(id)?;
        self.request(Method::DELETE, &format!("/api/session/{session}/inbox/{id}"), None).await?;
        Ok(())
    }

    pub async fn message(&self, session: &str, id: &str) -> Result<Option<serde_json::Value>> {
        safe_id(session)?;
        safe_id(id)?;
        Ok(self
            .request(
                Method::GET,
                &format!("/api/session/{session}/message/{id}"),
                None,
            )
            .await?
            .map(|v| v["data"].clone()))
    }
    pub async fn session_items(&self, session: &str, kind: &str) -> Result<serde_json::Value> {
        safe_id(session)?;
        ensure!(
            matches!(
                kind,
                "inbox" | "form" | "permission" | "message?limit=1" | "message?type=assistant&order=desc&limit=1"
            ),
            "Invalid session resource"
        );
        let value = self
            .request(Method::GET, &format!("/api/session/{session}/{kind}"), None)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Session resource missing"))?;
        ensure!(
            value["data"].is_array(),
            "Invalid session resource response"
        );
        Ok(value["data"].clone())
    }
    pub async fn active(&self, session: &str) -> Result<bool> {
        let value = self
            .request(Method::GET, "/api/session/active", None)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Active sessions unavailable"))?;
        let data = value["data"]
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Invalid active sessions response"))?;
        Ok(data.contains_key(session))
    }
    pub fn from_registration(path: &Path) -> Result<Self> {
        let registration: ServiceRegistration = serde_json::from_slice(&fs::read(path)?)?;
        Self::with_credentials(registration.url,registration.password,Duration::from_secs(3))
    }

    pub fn matches_registration(&self, path: &Path) -> bool {
        fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<ServiceRegistration>(&bytes).ok())
            .is_some_and(|registration| registration == self.registration)
    }

    /// Reuse a host-owned native service without writing another registration.
    pub fn from_credentials(url: String, password: String) -> Result<Self> {
        Self::with_credentials(url,password,Duration::from_secs(30))
    }

    fn with_credentials(url: String, password: String, timeout: Duration) -> Result<Self> {
        let registration=ServiceRegistration {url,password};
        let url = Url::parse(&registration.url)?;
        ensure!(
            url.scheme() == "http"
                && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
                && url.username().is_empty()
                && url.password().is_none()
                && url.path() == "/"
                && url.query().is_none()
                && url.fragment().is_none(),
            "OpenCode endpoint must be loopback HTTP"
        );
        ensure!(
            !registration.password.is_empty(),
            "OpenCode password is empty"
        );
        Ok(Self {
            client: Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(timeout)
                .build()?,
            registration,
        })
    }

    pub async fn status(&self) -> OpenCodeStatus {
        #[derive(Deserialize)]
        struct Info {
            version: String,
        }
        let response = self
            .client
            .get(format!(
                "{}/api/info",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .send()
            .await;
        let Ok(response) = response else {
            return OpenCodeStatus::Unavailable;
        };
        if !response.status().is_success() {
            return OpenCodeStatus::Unavailable;
        }
        let Ok(info) = response.json::<Info>().await else {
            return OpenCodeStatus::Unavailable;
        };
        if supported_version(&info.version) {
            OpenCodeStatus::Ready {
                version: info.version,
            }
        } else {
            OpenCodeStatus::Unsupported {
                version: info.version,
            }
        }
    }
}

pub const PROJECT_KNOWLEDGE_PLUGIN: &[u8] = include_bytes!("project_knowledge_tool.js");

pub fn discussion_permissions() -> serde_json::Value {
    // Native search tools check external_directory separately from their
    // search expression. Keep that check denied, and never allow shell.
    serde_json::json!([
        {"action":"*","resource":"*","effect":"deny"},
        {"action":"read","resource":"*","effect":"allow"},
        {"action":"glob","resource":"*","effect":"allow"},
        {"action":"grep","resource":"*","effect":"allow"},
        {"action":"question","resource":"*","effect":"allow"},
        {"action":"factory_turn_signal","resource":"*","effect":"allow"}
    ])
}

#[test]
fn discussion_only_allows_native_reads_search_and_questions() {
    let rules = discussion_permissions();
    let rules = rules.as_array().unwrap();
    assert_eq!(rules[0], serde_json::json!({"action":"*","resource":"*","effect":"deny"}));
    let allowed: Vec<_> = rules[1..].iter().map(|rule| {
        assert_eq!(rule["effect"], "allow");
        rule["action"].as_str().unwrap()
    }).collect();
    assert_eq!(allowed, ["read", "glob", "grep", "question", "factory_turn_signal"]);
}

pub fn session_permissions(read_only: bool, repo_skills: Option<&[String]>, factory_skills: &[String], local_mcps: &[String], managed: bool) -> Option<serde_json::Value> {
    if read_only {
        return Some(serde_json::json!([{"action":"*","resource":"*","effect":"deny"}]));
    }
    let mut rules = Vec::new();
    if let Some(skills) = repo_skills {
        rules.push(serde_json::json!({"action":"skill","resource":"*","effect":"deny"}));
        rules.extend(skills.iter().map(|id| serde_json::json!({"action":"skill","resource":id,"effect":"allow"})));
    }
    if managed {
        rules.push(serde_json::json!({"action":"skill","resource":format!("{}*",factory_core::FACTORY_SKILL_PREFIX),"effect":"deny"}));
        rules.extend(factory_skills.iter().map(|id| serde_json::json!({"action":"skill","resource":id,"effect":"allow"})));
    }
    for name in local_mcps {
        rules.push(serde_json::json!({"action":format!("{name}_*"),"resource":"*","effect":"allow"}));
        rules.push(serde_json::json!({"action":"opencode_list_mcp_resources","resource":name,"effect":"allow"}));
        rules.push(serde_json::json!({"action":"opencode_read_mcp_resource","resource":format!("{name}:*"),"effect":"allow"}));
    }
    (!rules.is_empty()).then_some(serde_json::Value::Array(rules))
}

fn safe_id(id: &str) -> Result<()> {
    ensure!(
        !id.is_empty()
            && id.len() < 200
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "Invalid OpenCode ID"
    );
    Ok(())
}
/// Failed native read, not an execution outcome or authorization to replay.
#[derive(Debug)]
pub struct ObservationReadFailed(pub String);
impl std::fmt::Display for ObservationReadFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for ObservationReadFailed {}
fn matches_factory_session(session: &serde_json::Value, id: &str, owner: &str) -> bool {
    session["id"] == id && session["metadata"]["factory_command"] == owner
}

#[cfg(test)]
#[test]
fn cleanup_rejects_an_unowned_or_mismatched_session() {
    let session = serde_json::json!({"id":"ses_owner","metadata":{"factory_command":"owner"}});
    assert!(matches_factory_session(&session, "ses_owner", "owner"));
    assert!(!matches_factory_session(&session, "ses_other", "owner"));
    assert!(!matches_factory_session(&session, "ses_owner", "other"));
    assert!(!matches_factory_session(&serde_json::json!({"id":"ses_owner"}), "ses_owner", "owner"));
}

#[tokio::test]
async fn cleanup_does_not_send_delete_for_an_active_session() {
    use axum::{routing::get, Json, Router};
    use serde_json::json;
    let server = Router::new()
        .route("/api/session/ses_owner", get(|| async { Json(json!({"data": {
            "id":"ses_owner", "metadata":{"factory_command":"owner"}, "location":{"directory":"/owned"}
        }})) }))
        .route("/api/session/active", get(|| async { Json(json!({"data":{"ses_owner":{}}})) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "cleanup-test".into()).unwrap();
    let error = client.delete_idle_factory_session("ses_owner", "owner", |session|
        session["location"]["directory"] == "/owned").await.unwrap_err();
    server.abort();
    assert_eq!(error.to_string(), "OpenCode-Session ist noch aktiv");
}

#[tokio::test]
async fn cleanup_deletes_only_after_safety_checks_and_retries_an_already_deleted_session() {
    use axum::{extract::Query, http::StatusCode, response::IntoResponse, routing::get, Json, Router};
    use serde_json::json;
    use std::{collections::HashMap, sync::{Arc, atomic::{AtomicUsize, Ordering}}};

    let deletes = Arc::new(AtomicUsize::new(0));
    let read = deletes.clone();
    let delete = deletes.clone();
    let server = Router::new()
        .route("/api/session/ses_old", get(move || async move {
            if read.load(Ordering::SeqCst) != 0 {
                return StatusCode::NOT_FOUND.into_response();
            }
            Json(json!({"data":{"id":"ses_old","metadata":{"factory_command":"root"},
                "location":{"directory":"/old-checkout"}}})).into_response()
        }).delete(move || async move {
            delete.fetch_add(1, Ordering::SeqCst);
            StatusCode::NO_CONTENT
        }))
        .route("/api/session/active", get(|| async { Json(json!({"data":{}})) }))
        .route("/api/session/ses_old/{resource}", get(|| async { Json(json!({"data":[]})) }))
        .route("/api/session", get(|Query(query): Query<HashMap<String, String>>| async move {
            assert_eq!(query.get("parentID").map(String::as_str), Some("ses_old"));
            Json(json!({"data":[],"cursor":{"next":null}}))
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let client = OpenCodeClient::from_credentials(url, "cleanup-test".into()).unwrap();
    assert!(client.delete_idle_factory_session("ses_old", "root", |_| false).await.is_err());
    assert_eq!(deletes.load(Ordering::SeqCst), 0);
    for _ in 0..2 {
        client.delete_idle_factory_session("ses_old", "root", |session|
            session["location"]["directory"] == "/old-checkout").await.unwrap();
    }
    assert_eq!(deletes.load(Ordering::SeqCst), 1);
    server.abort();
}
