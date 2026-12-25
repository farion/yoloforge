use anyhow::{ensure, Result};
use factory_core::{valid_repo_skill_id, AgentSpec, LocalMcp, RegistrationId, RemoteMcpRef, RunnerCommand, RunnerId};
use factory_opencode::OpenCodeClient;
use factory_protocol::client::FactoryClient;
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

/// Unsupported or invalid optional integrations contribute no runtime grants.
/// They never invalidate the user's session or prompt.
pub(crate) fn runtime_names(spec: &AgentSpec, runner: RunnerId, managed: bool, contained: bool) -> Vec<String> {
    if !managed || contained || spec.read_only { return Vec::new(); }
    spec.local_mcps.iter().filter(|mcp| mcp.enabled_on(runner)).filter_map(|mcp| name(mcp).ok())
        .chain(spec.remote_mcps.iter().filter_map(|mcp| remote_name(mcp).ok())).collect()
}

pub async fn maintain(factory:&FactoryClient,args:&crate::Args,registration:RegistrationId)->Result<()> {
    if args.managed_opencode.is_none() {return std::future::pending().await;}
    let factory=factory.waiting_for_work(20);
    loop {
        if test_next(&factory,args,registration).await.is_err() {
            // Optional unsupported/unreachable MCP tooling never blocks work.
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    }
}

async fn test_next(factory: &FactoryClient, args: &crate::Args, registration: RegistrationId)
    ->Result<(),factory_protocol::client::ClientError> {
    let Some(probe)=factory.take_local_mcp_probe(args.id,registration).await? else {return Ok(());};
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
    Ok(())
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

/// Authorize and connect each optional integration independently in the background.
/// Neither a Factory lease nor OpenCode's transport may delay prompt delivery.
/// Dropping the returned task handles detaches them; tests can await completion.
pub async fn configure(
    client: &OpenCodeClient,
    directory: &str,
    factory: Option<(&FactoryClient, RegistrationId)>,
    command: &RunnerCommand,
) -> Result<Vec<crate::lifecycle::Task<()>>> {
    let spec = command
        .agent_spec
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Missing agent spec"))?;
    let mut tasks = Vec::new();
    for mcp in &spec.remote_mcps {
        let Some((factory, registration)) = factory else { continue; };
        let Ok(name) = remote_name(mcp) else { continue; };
        let (client, factory, directory, mcp) = (client.clone(), factory.clone(), directory.to_owned(), mcp.clone());
        let (runner, id) = (command.runner_id, command.id);
        tasks.push(crate::lifecycle::spawn(async move {
            // A denied lease skips only this MCP. The relay revalidates access
            // on every tool request, including previously connected transports.
            let result = async {
                let (url, token) = factory.remote_mcp_lease(runner, registration, id, &mcp.id).await?;
                client.connect_remote_mcp(&directory, &name, &url, &token).await
            }.await;
            if let Err(error) = result {
                eprintln!("Optionales MCP {name} ausgelassen: {error:#}");
            }
        }));
    }
    for mcp in &spec.local_mcps {
        if !mcp.enabled_on(command.runner_id) { continue; }
        let Ok(name) = name(mcp) else { continue; };
        let client = client.clone();
        let directory = directory.to_owned();
        let command = mcp.command.clone();
        tasks.push(crate::lifecycle::spawn(async move {
            let result = client.connect_local_mcp(&directory, &name, &command).await;
            if let Err(error) = result {
                eprintln!("OpenCode MCP-Registrierung für {name} fehlgeschlagen: {error:#}");
            }
        }));
    }
    Ok(tasks)
}

#[cfg(test)]
#[path = "../tests/unit/local_mcp/tests.rs"]
mod tests;
