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

pub(crate) fn missing_executable(mcps: &[LocalMcp]) -> Option<&LocalMcp> {
    mcps.iter().find(|mcp| !executable(&mcp.command))
}

#[derive(Debug)]
pub(crate) struct RemoteAccessDenied(pub String);

impl std::fmt::Display for RemoteAccessDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Factory denied the pinned Remote-MCP access")
    }
}
impl std::error::Error for RemoteAccessDenied {}

type StateMap = std::collections::BTreeMap<String, String>;

/// One location snapshot per pass, invalidated only by an attempted connection.
pub(crate) struct Statuses<'a> {
    client: &'a OpenCodeClient,
    directory: &'a str,
    allowed: &'a [String],
    states: Option<StateMap>,
}

impl<'a> Statuses<'a> {
    pub fn new(client: &'a OpenCodeClient, directory: &'a str, allowed: &'a [String]) -> Self {
        Self { client, directory, allowed, states: None }
    }

    async fn get(&mut self) -> Result<&StateMap> {
        if self.states.is_none() {
            let states = self.client.local_mcp_statuses(self.directory).await?;
            ensure!(states.keys().all(|name| self.allowed.contains(name)),
                "OpenCode meldet nicht freigegebene MCPs in dieser Location");
            self.states = Some(states);
        }
        Ok(self.states.as_ref().unwrap())
    }
}

pub async fn prepare_remote(
    statuses: &mut Statuses<'_>,
    factory: &FactoryClient,
    registration: RegistrationId,
    command: &RunnerCommand,
    names: &[String],
    retry: bool,
    replace: bool,
    startup: &crate::startup::Updates,
) -> Result<Option<String>> {
    if names.is_empty() { return Ok(None); }
    let states = statuses.get().await?.clone();
    let mut attempted = false;
    let mcps = &command
        .agent_spec
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Missing agent spec"))?
        .remote_mcps;
    for (mcp, name) in mcps.iter().zip(names) {
        let state = states.get(name).map(String::as_str);
        let lease = || async {
            match factory.remote_mcp_lease(command.runner_id, registration, command.id, &mcp.id).await {
                Ok(lease) => Ok(lease),
                Err(ClientError::Http { status, .. }) if status.as_u16() == 403 => Err(RemoteAccessDenied(mcp.id.clone()).into()),
                Err(error) => Err(anyhow::Error::from(error)),
            }
        };
        // Revalidate even a connected transport before authorizing a new prompt;
        // a grant or credential revision may have changed during startup.
        if !replace && state == Some("connected") {
            lease().await?;
            continue;
        }
        if !retry || (!replace && state == Some("pending")) {
            return Ok(Some(mcp.name.clone()));
        }
        let (url, token) = lease().await?;
        startup.show("mcp", &mcp.name);
        attempted = true;
        statuses.states = None;
        statuses.client
            .connect_remote_mcp(statuses.directory, name, &url, &token)
            .await?;
    }
    if attempted {
        let statuses = statuses.get().await?;
        if let Some(mcp) = mcps.iter().zip(names).find_map(|(mcp, name)| {
            (statuses.get(name).map(String::as_str) != Some("connected")).then(|| mcp.name.clone())
        }) {
            return Ok(Some(mcp));
        }
    }
    Ok(None)
}

/// Returns the first incomplete connection. No tools are invoked here.
pub async fn prepare(
    statuses: &mut Statuses<'_>,
    mcps: &[LocalMcp],
    names: &[String],
    reconnect: bool,
    startup: &crate::startup::Updates,
) -> Result<Option<String>> {
    if names.is_empty() { return Ok(None); }
    let states = statuses.get().await?.clone();
    for (mcp, name) in mcps.iter().zip(names) {
        let state = states.get(name).map(String::as_str);
        if state == Some("connected") {
            continue;
        }
        if reconnect && state != Some("pending") && executable(&mcp.command) {
            startup.show("mcp", &mcp.name);
            statuses.states = None;
            statuses.client
                .connect_local_mcp(statuses.directory, name, &mcp.command)
                .await?;
            let states = statuses.get().await?;
            if let Some(waiting) = mcps.iter().zip(names).find_map(|(mcp, name)| {
                (states.get(name).map(String::as_str) != Some("connected")).then(|| mcp.name.clone())
            }) {
                return Ok(Some(waiting));
            }
            return Ok(None);
        }
        return Ok(Some(mcp.name.clone()));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::Request, response::IntoResponse, Json, Router};
    use factory_core::{CommandId, RunnerId, StreamId};
    use serde_json::json;
    use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst}};

    #[tokio::test]
    async fn project_granted_remote_connects_on_a_new_runner_without_device_activation() {
        let runner = RunnerId::new();
        let id = CommandId::new();
        let command: RunnerCommand = serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"profile":{"provider_id":"test","model_id":"test","toolchain":"","start_command":"","test_command":""},
                "prompt":"test","remote_mcps":[{"id":"github","name":"GitHub","revision":2}]}
        })).unwrap();
        let name = remote_name(&command.agent_spec.as_ref().unwrap().remote_mcps[0]).unwrap();
        let connected = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(AtomicUsize::new(0));
        let app = Router::new().fallback({
            let (name, connected, connections) = (name.clone(), connected.clone(), connections.clone());
            move |request: Request| {
                let (name, connected, connections) = (name.clone(), connected.clone(), connections.clone());
                async move {
                    match request.uri().path() {
                        "/api/mcp" => Json(json!({"location":{"directory":"C:/prepared"},"data":[
                            {"name":name,"status":{"status":if connected.load(SeqCst) {"connected"} else {"disabled"}}}
                        ]})).into_response(),
                        path if path.ends_with("/mcp/github") => Json(json!({
                            "path":format!("/mcp-runtime/{runner}/{id}/github"),"token":"a".repeat(64)
                        })).into_response(),
                        path if path == format!("/api/experimental/mcp/{name}") => {
                            connections.fetch_add(1, SeqCst);
                            connected.store(true, SeqCst);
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
        let names = vec![name];
        let mut statuses = Statuses::new(&client, "C:/prepared", &names);
        assert_eq!(prepare_remote(&mut statuses, &factory, RegistrationId::new(), &command,
            &names, true, false, &crate::startup::Updates::default()).await.unwrap(), None);
        assert_eq!(connections.load(SeqCst), 1);
        assert!(connected.load(SeqCst));
        server.abort();
    }

    #[tokio::test]
    async fn local_and_remote_share_one_snapshot_but_remote_access_is_revalidated() {
        let reads = Arc::new(AtomicUsize::new(0));
        let leases = Arc::new(AtomicUsize::new(0));
        let allowed = Arc::new(AtomicBool::new(true));
        let runner = RunnerId::new();
        let id = CommandId::new();
        let command: RunnerCommand = serde_json::from_value(json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"profile":{"provider_id":"test","model_id":"test","toolchain":"","start_command":"","test_command":""},"prompt":"test",
                "remote_mcps":[{"id":"github","name":"GitHub","revision":1}]}
        })).unwrap();
        let local = LocalMcp { id: "local".into(), name: "Local".into(),
            command: vec![std::env::current_exe().unwrap().to_string_lossy().into()],
            runners: vec![runner], all_runners: false, excluded_runners: Vec::new() };
        let local_name = name(&local).unwrap();
        let remote_name = remote_name(&command.agent_spec.as_ref().unwrap().remote_mcps[0]).unwrap();
        let names = [local_name.clone(), remote_name.clone()];
        let connected = Arc::new(AtomicBool::new(true));
        let app = Router::new().fallback({
            let (reads, leases, allowed, connected) = (reads.clone(), leases.clone(), allowed.clone(), connected.clone());
            move |request: Request| {
                let (reads, leases, allowed, connected, local, remote) =
                    (reads.clone(), leases.clone(), allowed.clone(), connected.clone(), local_name.clone(), remote_name.clone());
                async move {
                    match request.uri().path() {
                        "/api/mcp" => {
                            reads.fetch_add(1, SeqCst);
                            assert!(request.uri().query().unwrap_or_default().contains("prepared"));
                            Json(json!({"location":{"directory":"/prepared"},"data":[
                                {"name":local,"status":{"status":if connected.load(SeqCst) {"connected"} else {"disabled"}}},
                                {"name":remote,"status":{"status":"connected"}}
                            ]})).into_response()
                        }
                        path if path.ends_with("/mcp/github") => {
                            leases.fetch_add(1, SeqCst);
                            if allowed.load(SeqCst) {
                                Json(json!({"path":format!("/mcp-runtime/{runner}/{id}/github"),"token":"a".repeat(64)})).into_response()
                            } else { axum::http::StatusCode::FORBIDDEN.into_response() }
                        }
                        path if path == format!("/api/experimental/mcp/{local}") => {
                            connected.store(true, SeqCst);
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
        let startup = crate::startup::Updates::default();
        let mut empty = Statuses::new(&client, "/prepared", &[]);
        assert_eq!(prepare(&mut empty, &[], &[], true, &startup).await.unwrap(), None);
        assert_eq!(prepare_remote(&mut empty, &factory, registration, &command, &[], true, false, &startup).await.unwrap(), None);
        let mut statuses = Statuses::new(&client, "/prepared", &names);
        assert_eq!(reads.load(SeqCst), 0);
        assert_eq!(prepare(&mut statuses, std::slice::from_ref(&local), &names, true, &startup).await.unwrap(), None);
        assert_eq!(prepare_remote(&mut statuses, &factory, registration, &command, &names[1..], true, false, &startup).await.unwrap(), None);
        assert_eq!(reads.load(SeqCst), 1);
        assert_eq!(leases.load(SeqCst), 1);
        connected.store(false, SeqCst);
        allowed.store(false, SeqCst);
        let mut statuses = Statuses::new(&client, "/prepared", &names);
        assert_eq!(prepare(&mut statuses, &[local], &names, true, &startup).await.unwrap(), None);
        let denied = prepare_remote(&mut statuses, &factory, registration, &command, &names[1..], true, false, &startup).await.unwrap_err();
        assert!(denied.is::<RemoteAccessDenied>());
        assert_eq!(reads.load(SeqCst), 3, "retry pass plus one refresh after the local connection");
        assert_eq!(leases.load(SeqCst), 2);
        server.abort();
    }
}
