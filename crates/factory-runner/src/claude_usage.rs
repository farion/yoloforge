//! Read-only account quotas. Consent is the runner's existing Claude login directory.
//! Tokens never leave this process except in the HTTPS request to Anthropic.
use factory_protocol::provider_usage::{ProviderUsage, UsageIssue, UsageWindow};
use serde_json::Value;
use std::{path::Path, time::Duration};

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn failed(issue: UsageIssue) -> ProviderUsage {
    ProviderUsage {
        issue: Some(issue),
        checked_unix_ms: Some(now()),
        ..Default::default()
    }
}

fn window(
    value: &Value,
    percent: &str,
    duration: u64,
    scope: Option<String>,
) -> Option<UsageWindow> {
    let used = value[percent]
        .as_f64()
        .filter(|used| used.is_finite() && (0.0..=100.0).contains(used))?;
    let reset = chrono::DateTime::parse_from_rfc3339(value["resets_at"].as_str()?)
        .ok()?
        .timestamp_millis()
        .try_into()
        .ok()?;
    Some(UsageWindow {
        scope,
        duration_seconds: duration,
        remaining_percent: 100.0 - used,
        resets_unix_ms: Some(reset),
    })
}

fn parse(value: &Value, checked: u64) -> ProviderUsage {
    let mut sample = ProviderUsage {
        checked_unix_ms: Some(checked),
        ..Default::default()
    };
    for (key, duration, scope) in [
        ("five_hour", 18_000, None),
        ("seven_day", 604_800, None),
        ("seven_day_sonnet", 604_800, Some("Sonnet")),
        ("seven_day_opus", 604_800, Some("Opus")),
    ] {
        if let Some(window) = window(
            &value[key],
            "utilization",
            duration,
            scope.map(str::to_owned),
        ) {
            sample.windows.push(window);
        }
    }
    // Newer accounts may report named limits instead of the flat buckets.
    for limit in value["limits"].as_array().into_iter().flatten() {
        let (duration, scope) = match limit["kind"].as_str() {
            Some("session")
                if !sample
                    .windows
                    .iter()
                    .any(|w| w.scope.is_none() && w.duration_seconds == 18_000) =>
            {
                (18_000, None)
            }
            Some("weekly_all")
                if !sample
                    .windows
                    .iter()
                    .any(|w| w.scope.is_none() && w.duration_seconds == 604_800) =>
            {
                (604_800, None)
            }
            Some("weekly_scoped") => {
                let Some(name) = limit["scope"]["model"]["display_name"]
                    .as_str()
                    .filter(|name| name.len() <= 120)
                else {
                    continue;
                };
                if sample
                    .windows
                    .iter()
                    .any(|w| w.scope.as_deref() == Some(name))
                {
                    continue;
                }
                (604_800, Some(name.to_owned()))
            }
            _ => continue,
        };
        if sample.windows.len() >= 16 {
            break;
        }
        if let Some(window) = window(limit, "percent", duration, scope) {
            sample.windows.push(window);
        }
    }
    if sample.windows.iter().all(|window| window.scope.is_some()) {
        sample.issue = Some(UsageIssue::NotReported);
    }
    sample
}

fn token(bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let oauth = &value["claudeAiOauth"];
    if oauth["expiresAt"]
        .as_u64()
        .is_some_and(|expires| expires <= now())
    {
        return None;
    }
    oauth["accessToken"]
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

#[cfg(any(target_os = "macos", test))]
fn keychain_services(directory: &Path, default: Option<&Path>) -> Vec<String> {
    use sha2::{Digest, Sha256};
    let hash = format!(
        "{:x}",
        Sha256::digest(directory.to_string_lossy().as_bytes())
    );
    let mut services = vec![format!("Claude Code-credentials-{}", &hash[..8])];
    // Never fall back to another profile. The plain service belongs only to
    // the default ~/.claude login created without CLAUDE_CONFIG_DIR.
    if default == Some(directory) {
        services.push("Claude Code-credentials".into());
    }
    services
}

async fn login_token(directory: &Path) -> Option<String> {
    #[cfg(target_os = "macos")]
    for service in keychain_services(
        directory,
        std::env::var_os("HOME")
            .map(|home| std::path::PathBuf::from(home).join(".claude"))
            .as_deref(),
    ) {
        let mut command = tokio::process::Command::new("/usr/bin/security");
        command
            .args(["find-generic-password", "-s", &service, "-w"])
            .kill_on_drop(true);
        if let Some(user) = std::env::var_os("USER") {
            command.arg("-a").arg(user);
        }
        if let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(3), command.output()).await
        {
            if output.status.success() {
                if let Some(token) = token(&output.stdout) {
                    return Some(token);
                }
            }
        }
    }
    use tokio::io::AsyncReadExt;
    let mut bytes = Vec::new();
    tokio::fs::File::open(directory.join(".credentials.json"))
        .await
        .ok()?
        .take(64 * 1024)
        .read_to_end(&mut bytes)
        .await
        .ok()?;
    token(&bytes)
}

async fn fetch(client: &reqwest::Client, endpoint: &str, token: &str) -> ProviderUsage {
    let response = client
        .get(endpoint)
        .bearer_auth(token)
        .header("anthropic-beta", "oauth-2025-04-20")
        .timeout(Duration::from_secs(8))
        .send()
        .await;
    let issue = match response {
        Ok(response) if matches!(response.status().as_u16(), 401 | 403) => {
            UsageIssue::AuthenticationRequired
        }
        Ok(mut response) if response.status().is_success() => {
            let mut bytes = Vec::new();
            loop {
                match response.chunk().await {
                    Ok(Some(chunk)) if bytes.len() + chunk.len() <= 64 * 1024 => {
                        bytes.extend_from_slice(&chunk)
                    }
                    Ok(None) => {
                        return serde_json::from_slice(&bytes)
                            .ok()
                            .map(|value| parse(&value, now()))
                            .unwrap_or_else(|| failed(UsageIssue::RequestFailed))
                    }
                    _ => return failed(UsageIssue::RequestFailed),
                }
            }
        }
        _ => UsageIssue::RequestFailed,
    };
    failed(issue)
}

pub(crate) async fn sample(settings: &Path, client: &reqwest::Client) -> ProviderUsage {
    let directory = tokio::fs::read(settings)
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|settings| {
            settings["claude_agent_config_dir"]
                .as_str()
                .map(std::path::PathBuf::from)
        })
        .filter(|directory| directory.is_absolute());
    let Some(directory) = directory else {
        return failed(UsageIssue::AuthenticationRequired);
    };
    let Some(token) = login_token(&directory).await else {
        return failed(UsageIssue::AuthenticationRequired);
    };
    fetch(client, "https://api.anthropic.com/api/oauth/usage", &token).await
}

#[cfg(test)]
#[path = "../tests/unit/claude_usage/tests.rs"]
mod tests;
