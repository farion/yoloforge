use anyhow::{ensure, Result};
use factory_core::{valid_repo_skill_id, LocalMcp, RegistrationId, RemoteMcpRef, RunnerCommand};
use factory_opencode::OpenCodeClient;
use factory_protocol::client::{ClientError, FactoryClient};
use factory_protocol::mcp::{LocalMcpProbeStatus as ProbeStatus, LocalMcpProbeView};
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};

pub fn name(mcp: &LocalMcp) -> Result<String> {
    ensure!(valid_repo_skill_id(&mcp.id), "Ungültige lokale MCP-ID");
    let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&mcp.command)?));
    Ok(format!("yf-{}-{}", mcp.id, &digest[..12]))
}

pub fn remote_name(mcp: &RemoteMcpRef) -> Result<String> {
    ensure!(valid_repo_skill_id(&mcp.id), "Ungültige Remote-MCP-ID");
    Ok(format!("yfr-{}-{}", mcp.id, mcp.revision.0))
}

pub async fn test_next(factory: &FactoryClient, args: &crate::Args, registration: RegistrationId) {
    let Ok(Some(probe)) = tokio::time::timeout(
        Duration::from_secs(5),
        factory.take_local_mcp_probe(args.id, registration),
    )
    .await
    .unwrap_or_else(|_| Ok(None)) else {
        return;
    };
    let status = test_program(args.opencode_registration.as_deref(), &probe.command).await;
    let _ = factory
        .finish_local_mcp_probe(
            args.id,
            registration,
            &LocalMcpProbeView {
                id: probe.id,
                status,
            },
        )
        .await;
}

async fn test_program(registration: Option<&Path>, command: &[String]) -> ProbeStatus {
    if !executable(command) {
        return ProbeStatus::ProgramMissing;
    }
    let Some(registration) = registration else {
        return ProbeStatus::Unavailable;
    };
    let Ok(client) = OpenCodeClient::from_registration(registration) else {
        return ProbeStatus::Unavailable;
    };
    let Some(parent) = registration.parent() else {
        return ProbeStatus::Unavailable;
    };
    let Ok(temp) = tempfile::Builder::new()
        .prefix("mcp-probe-")
        .tempdir_in(parent)
    else {
        return ProbeStatus::Unavailable;
    };
    let Some(directory) = temp.path().to_str() else {
        return ProbeStatus::Unavailable;
    };
    if crate::managed_opencode::validate_workspace(temp.path()).is_err() {
        return ProbeStatus::Unavailable;
    }
    let result = tokio::time::timeout(Duration::from_secs(14), async {
        client
            .connect_local_mcp(directory, "yf-local-probe", command)
            .await?;
        loop {
            let status = client.local_mcp_statuses(directory).await?;
            match status.get("yf-local-probe").map(String::as_str) {
                Some("connected") => return Ok(ProbeStatus::Connected),
                Some("pending") => tokio::time::sleep(Duration::from_millis(150)).await,
                _ => return Ok(ProbeStatus::Unavailable),
            }
        }
    })
    .await;
    client.remove_local_mcp_probe(directory).await;
    let status: anyhow::Result<_> = result.unwrap_or(Ok(ProbeStatus::Unavailable));
    status.unwrap_or(ProbeStatus::Unavailable)
}

fn executable(command: &[String]) -> bool {
    let executable = Path::new(command.first().map_or("", String::as_str));
    executable.is_absolute()
        && factory_platform::is_executable(executable)
}

#[derive(Debug)]
pub(crate) struct RemoteAccessDenied(pub String);

impl std::fmt::Display for RemoteAccessDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Factory denied the pinned Remote-MCP access")
    }
}
impl std::error::Error for RemoteAccessDenied {}

/// Authorize selected integrations before delivery, then register them in the
/// background. OpenCode's runtime PUT connects immediately and can wait for the
/// transport/catalog, so even its HTTP acknowledgement must not gate a prompt.
/// Dropping the returned task handles detaches them; tests can await completion.
pub async fn configure(
    client: &OpenCodeClient,
    directory: &str,
    factory: Option<(&FactoryClient, RegistrationId)>,
    command: &RunnerCommand,
) -> Result<Vec<tokio::task::JoinHandle<()>>> {
    let spec = command
        .agent_spec
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Missing agent spec"))?;
    let mut registrations = Vec::new();
    for mcp in &spec.remote_mcps {
        let (factory, registration) = factory
            .ok_or_else(|| anyhow::anyhow!("Factory MCP registration missing"))?;
        // Access must still be revalidated before every new prompt, even if
        // OpenCode already has a transport (or is still connecting it).
        let (url, token) = match factory.remote_mcp_lease(command.runner_id, registration, command.id, &mcp.id).await {
            Ok(lease) => lease,
            Err(ClientError::Http { status, .. }) if status.as_u16() == 403 =>
                return Err(RemoteAccessDenied(mcp.id.clone()).into()),
            Err(error) => return Err(error.into()),
        };
        registrations.push((remote_name(mcp)?, Some((url, token)), Vec::new()));
    }
    for mcp in &spec.local_mcps {
        registrations.push((name(mcp)?, None, mcp.command.clone()));
    }
    // Validate the entire selection and all Factory leases before starting any
    // registration. Never leave a partial selection running after access denial.
    Ok(registrations.into_iter().map(|(name, remote, command)| {
        let client = client.clone();
        let directory = directory.to_owned();
        tokio::spawn(async move {
            let result = if let Some((url, token)) = remote {
                client.connect_remote_mcp(&directory, &name, &url, &token).await
            } else {
                client.connect_local_mcp(&directory, &name, &command).await
            };
            if let Err(error) = result {
                eprintln!("OpenCode MCP-Registrierung für {name} fehlgeschlagen: {error:#}");
            }
        })
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Request, response::IntoResponse, Json, Router};
    use factory_core::{CommandId, RunnerId, StreamId};
    use serde_json::json;
    use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst}};

    #[tokio::test]
    async fn slow_local_and_remote_registration_does_not_delay_prompt() {
        let runner = RunnerId::new();
        let id = CommandId::new();
        let command: RunnerCommand = serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"profile":{"provider_id":"test","model_id":"test","toolchain":"","start_command":"","test_command":""},
                "prompt":"test","remote_mcps":[{"id":"github","name":"GitHub","revision":2}],
                "local_mcps":[{"id":"local","name":"Local","command":["missing-program"],
                    "all_runners":true,"runners":[]}]}
        })).unwrap();
        let local = name(&command.agent_spec.as_ref().unwrap().local_mcps[0]).unwrap();
        let name = remote_name(&command.agent_spec.as_ref().unwrap().remote_mcps[0]).unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let connections = Arc::new(AtomicUsize::new(0));
        let submitted = Arc::new(AtomicBool::new(false));
        let (release, waiting) = tokio::sync::watch::channel(false);
        let app = Router::new().fallback({
            let (name, reads, connections, submitted) = (name.clone(), reads.clone(), connections.clone(), submitted.clone());
            move |request: Request| {
                let (name, reads, connections, submitted) = (name.clone(), reads.clone(), connections.clone(), submitted.clone());
                let local = local.clone();
                let mut waiting = waiting.clone();
                async move {
                    match request.uri().path() {
                        "/api/mcp" => {
                            reads.fetch_add(1, SeqCst);
                            // A readiness check would hang instead of submitting.
                            std::future::pending::<axum::response::Response>().await
                        }
                        path if path.ends_with("/mcp/github") => Json(json!({
                            "path":format!("/mcp-runtime/{runner}/{id}/github"),"token":"a".repeat(64)
                        })).into_response(),
                        path if path == format!("/api/experimental/mcp/{name}")
                            || path == format!("/api/experimental/mcp/{local}") => {
                            connections.fetch_add(1, SeqCst);
                            // Unlike a status read, the registration request
                            // itself can wait on OpenCode's MCP handshake.
                            waiting.wait_for(|released| *released).await.unwrap();
                            axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response()
                        }
                        "/api/session/ses_test/prompt" => {
                            submitted.store(true, SeqCst);
                            Json(json!({"data":{"id":"msg_test","payload":{"text":"test"}}})).into_response()
                        }
                        _ => axum::http::StatusCode::NOT_FOUND.into_response(),
                    }
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = OpenCodeClient::from_credentials(url.clone(), "test".into()).unwrap();
        let factory = FactoryClient::new(&url, &"a".repeat(32)).unwrap();
        let tasks = tokio::time::timeout(Duration::from_secs(2), async {
            let tasks = configure(&client, "C:/prepared", Some((&factory, RegistrationId::new())), &command).await.unwrap();
            client.prompt("ses_test", "msg_test", "test").await.unwrap();
            tasks
        }).await.unwrap();
        assert!(submitted.load(SeqCst));
        release.send(true).unwrap();
        for task in tasks { task.await.unwrap(); }
        assert_eq!(connections.load(SeqCst), 2);
        assert_eq!(reads.load(SeqCst), 0);
        assert!(submitted.load(SeqCst));
        server.abort();
    }

    #[tokio::test]
    async fn only_selected_mcps_are_registered_and_remote_access_is_revalidated() {
        let reads = Arc::new(AtomicUsize::new(0));
        let leases = Arc::new(AtomicUsize::new(0));
        let allowed = Arc::new(AtomicBool::new(true));
        let runner = RunnerId::new();
        let id = CommandId::new();
        let mut command: RunnerCommand = serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"profile":{"provider_id":"test","model_id":"test","toolchain":"","start_command":"","test_command":""},"prompt":"test",
                "remote_mcps":[{"id":"github","name":"GitHub","revision":1}]}
        })).unwrap();
        let local = LocalMcp { id: "local".into(), name: "Local".into(),
            // Even a missing executable is OpenCode's connection error, not
            // a reason for the Runner to withhold the prompt.
            command: vec!["/missing/mcp-program".into()],
            runners: vec![runner], all_runners: false, excluded_runners: Vec::new() };
        let local_name = name(&local).unwrap();
        let remote_name = remote_name(&command.agent_spec.as_ref().unwrap().remote_mcps[0]).unwrap();
        command.agent_spec.as_mut().unwrap().local_mcps.push(local);
        let connections = Arc::new(AtomicUsize::new(0));
        let app = Router::new().fallback({
            let (reads, leases, allowed, connections) = (reads.clone(), leases.clone(), allowed.clone(), connections.clone());
            move |request: Request| {
                let (reads, leases, allowed, connections, local, remote) =
                    (reads.clone(), leases.clone(), allowed.clone(), connections.clone(), local_name.clone(), remote_name.clone());
                async move {
                    match request.uri().path() {
                        "/api/mcp" => {
                            reads.fetch_add(1, SeqCst);
                            assert!(request.uri().query().unwrap_or_default().contains("prepared"));
                            axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response()
                        }
                        path if path.ends_with("/mcp/github") => {
                            leases.fetch_add(1, SeqCst);
                            if allowed.load(SeqCst) {
                                Json(json!({"path":format!("/mcp-runtime/{runner}/{id}/github"),"token":"a".repeat(64)})).into_response()
                            } else { axum::http::StatusCode::FORBIDDEN.into_response() }
                        }
                        path if path == format!("/api/experimental/mcp/{local}")
                            || path == format!("/api/experimental/mcp/{remote}") => {
                            assert_eq!(request.method(), axum::http::Method::PUT);
                            assert!(request.uri().query().unwrap_or_default().contains("prepared"));
                            connections.fetch_add(1, SeqCst);
                            axum::http::StatusCode::NO_CONTENT.into_response()
                        }
                        _ => axum::http::StatusCode::NOT_FOUND.into_response(),
                    }
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = OpenCodeClient::from_credentials(url.clone(), "test".into()).unwrap();
        let factory = FactoryClient::new(&url, &"a".repeat(32)).unwrap();
        let registration = RegistrationId::new();
        let tasks = configure(&client, "/prepared", Some((&factory, registration)), &command).await.unwrap();
        for task in tasks { task.await.unwrap(); }
        assert_eq!(connections.load(SeqCst), 2, "only the selected local and remote MCP");
        assert_eq!(reads.load(SeqCst), 0);
        assert_eq!(leases.load(SeqCst), 1);
        allowed.store(false, SeqCst);
        let denied = configure(&client, "/prepared", Some((&factory, registration)), &command).await.unwrap_err();
        assert!(denied.is::<RemoteAccessDenied>());
        assert_eq!(reads.load(SeqCst), 0);
        assert_eq!(leases.load(SeqCst), 2);
        assert_eq!(connections.load(SeqCst), 2);
        command.agent_spec.as_mut().unwrap().local_mcps.clear();
        command.agent_spec.as_mut().unwrap().remote_mcps.clear();
        configure(&client, "/prepared", None, &command).await.unwrap();
        assert_eq!(connections.load(SeqCst), 2, "empty selection configures no MCPs");
        assert_eq!(leases.load(SeqCst), 2);
        server.abort();
    }
}
