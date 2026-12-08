//! Starts the Claude Code sidecar (backends/claude-code) for a runner or factoryd.
use crate::{AgentBackend, Backend, BackendKind};
use anyhow::{bail, ensure, Context, Result};
use factory_core::OpenCodeStatus;
use std::{path::Path, time::{Duration, Instant}};

/// Mirrors PASS_THROUGH in backends/claude-code/src/main.ts plus what Node itself needs:
/// Factory credentials in the caller's environment never reach the sidecar.
const PASS_THROUGH: &[&str] = &["PATH", "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TMPDIR", "TERM",
    "CLAUDE_CONFIG_DIR", "ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL",
    "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "AWS_REGION", "AWS_PROFILE", "CLOUD_ML_REGION", "ANTHROPIC_VERTEX_PROJECT_ID",
    "HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY", "NO_PROXY", "https_proxy", "http_proxy", "all_proxy", "no_proxy",
    "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS", "LC_CTYPE", "LC_MESSAGES",
    "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN", "AWS_CONFIG_FILE", "GOOGLE_APPLICATION_CREDENTIALS",
    "FACTORY_CLAUDE_BIN", "DEBUG_CLAUDE_AGENT_SDK", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "USERPROFILE", "APPDATA", "LOCALAPPDATA"];
const PASS_PREFIXES: &[&str] = &["CARGO_", "RUSTUP_", "XDG_"];

fn passed(key: &str) -> bool {
    PASS_THROUGH.contains(&key) || PASS_PREFIXES.iter().any(|prefix| key.starts_with(prefix))
}

/// Starts `node <sidecar>/src/main.ts` and waits until its fresh registration answers as Ready.
/// Port 0 reuses the port of the previous start: journaled executions pin the endpoint URL.
pub async fn start(sidecar: &Path, port: u16, registration: &Path) -> Result<tokio::process::Child> {
    let sidecar = sidecar.canonicalize().with_context(|| format!("Claude-Code-Sidecar fehlt: {}", sidecar.display()))?;
    let entry = sidecar.join("src").join("main.ts");
    ensure!(entry.is_file() && sidecar.join("node_modules").is_dir(),
        "Claude-Code-Sidecar unvollständig: {} (npm ci in backends/claude-code ausführen)", sidecar.display());
    let registration = std::path::absolute(registration)?;
    let registration = registration.as_path();
    let root = registration.parent().context("Missing sidecar runtime directory")?;
    factory_platform::private_dir(root)?;
    let state = root.join("state");
    factory_platform::private_dir(&state)?;
    let port_file = root.join("port");
    let port = if port != 0 { port } else {
        std::fs::read_to_string(&port_file).ok().and_then(|p| p.trim().parse().ok()).unwrap_or(0)
    };
    match std::fs::remove_file(registration) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let node = std::env::var_os("FACTORY_NODE_BIN").unwrap_or_else(|| "node".into());
    let mut child = tokio::process::Command::new(node)
        .arg(&entry)
        .arg("--registration").arg(registration)
        .arg("--state").arg(&state)
        .arg("--port").arg(port.to_string())
        .arg("--exit-on-stdin-eof")
        .current_dir(&sidecar)
        .env_clear()
        .envs(std::env::vars_os().filter(|(key, _)| key.to_str().is_some_and(passed)))
        .stdin(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("Node.js für den Claude-Code-Sidecar nicht startbar (FACTORY_NODE_BIN oder PATH prüfen)")?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait()? {
            bail!("Claude-Code-Sidecar beendet beim Start: {status}");
        }
        if let Some(url) = ready(registration, child.id()).await {
            let port = reqwest::Url::parse(&url)?.port().context("Sidecar-URL ohne Port")?;
            std::fs::write(&port_file, port.to_string())?;
            return Ok(child);
        }
        ensure!(Instant::now() < deadline, "Claude-Code-Sidecar nicht rechtzeitig bereit");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn ready(registration: &Path, pid: Option<u32>) -> Option<String> {
    let value = serde_json::from_slice::<serde_json::Value>(&std::fs::read(registration).ok()?).ok()?;
    if value["pid"].as_u64().is_none() || value["pid"].as_u64() != pid.map(u64::from) {
        return None;
    }
    match Backend::from_registration(registration) {
        Ok(backend) => (backend.kind() == BackendKind::ClaudeCode
            && matches!(backend.status().await, OpenCodeStatus::Ready { .. })).then(|| backend.endpoint().to_owned()),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn factory_credentials_stay_out_of_the_sidecar_environment() {
        assert!(super::passed("PATH") && super::passed("CARGO_HOME") && super::passed("FACTORY_CLAUDE_BIN"));
        for key in ["FACTORY_TOKEN", "FACTORY_TOKEN_FILE", "FACTORY_MODEL_KEY", "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_AUTH_TOKEN"] {
            assert!(!super::passed(key), "{key}");
        }
    }
}
