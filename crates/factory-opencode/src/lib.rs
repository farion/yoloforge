//! Adapter for the native OpenCode V2 HTTP API.
//! Credentials remain separate from Factory authentication and never implement Debug.
use anyhow::{ensure, Context, Result};
use factory_core::{OpenCodeStatus, QuestionKind, QuestionState};
use reqwest::{Client, Method, StatusCode, Url};
use serde::Deserialize;
use std::{fs, path::Path, time::Duration};

pub mod distribution;
pub mod isolated_runtime;
pub mod native_access;
mod request_error;
pub mod rtk;
pub mod token_saving;
pub mod turn_signal;
pub use request_error::RequestFailure;

fn supported_version(version: &str) -> bool {
    let release = |version: &str| {
        let mut parts = version.trim().split('+').next()?.split('.');
        let values = [parts.next()?, parts.next()?, parts.next()?];
        if parts.next().is_some()
            || values.iter().any(|v| {
                v.is_empty()
                    || !v.bytes().all(|b| b.is_ascii_digit())
                    || v.len() > 1 && v.starts_with('0')
            })
        {
            return None;
        }
        Some((
            values[0].parse::<u32>().ok()?,
            values[1].parse::<u32>().ok()?,
            values[2].parse::<u32>().ok()?,
        ))
    };
    let minimum = release(distribution::VERSION).expect("pinned OpenCode release");
    release(version).is_some_and(|version| version.0 == minimum.0 && version >= minimum)
}

pub fn upgrade_required(version: &str) -> String {
    format!("OpenCode {version} wird nicht unterstützt; OpenCode V2 auf mindestens {} aktualisieren. Keine ältere API wird verwendet.", distribution::VERSION)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/native_v2_versions_are_not_pinned_to_one_patch.rs"
));
mod admission;
mod excerpt;
pub use admission::validate_prompt_input;
mod continuity;
mod interactive;
pub use interactive::{interactive_turn, InteractiveTurn};
mod conversation_order;
mod live_output;
mod navigation;
mod statistics;
pub use live_output::LiveOutput;
pub use navigation::NativeNavigation;
pub use statistics::NativeStatisticsPage;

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
impl std::error::Error for McpRegistrationRejected {}

impl std::fmt::Display for McpRegistrationRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "OpenCode hat die MCP-Registrierung abgelehnt (HTTP {})",
            self.0
        )
    }
}

pub fn retryable_mcp_registration(error: &anyhow::Error) -> bool {
    if let Some(rejected) = error.downcast_ref::<McpRegistrationRejected>() {
        return rejected.0.is_server_error()
            || matches!(
                rejected.0,
                StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
            );
    }
    error
        .downcast_ref::<reqwest::Error>()
        .is_some_and(|e| e.is_connect() || e.is_timeout() || e.is_request() || e.is_body())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/mcp_registration_preserves_disconnect_and_timeout_causes.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/mcp_registration_retries_transient_http_errors_but_not_permissions.rs"
));

fn claude_agent_model_ids(value: &serde_json::Value) -> Result<Vec<String>> {
    let models = value["data"]
        .as_array()
        .context("Invalid OpenCode model catalog")?;
    let mut ids: Vec<_> = models
        .iter()
        .filter(|model| model["providerID"] == "claude-agent" && model["enabled"] == true)
        .filter_map(|model| model["id"].as_str().map(str::to_owned))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

/// An unexpected response shape is an error, so a caller never adds a credential blindly.
fn claude_agent_has_connection(value: &serde_json::Value) -> Result<bool> {
    let integrations = value["data"]
        .as_array()
        .context("OpenCode-Integrationsliste ohne data")?;
    Ok(integrations.iter().any(|integration| {
        integration["id"] == "claude-agent"
            && integration["connections"]
                .as_array()
                .is_some_and(|connections| !connections.is_empty())
    }))
}

/// OpenCode stores the Claude Code login reference even when that login is missing and marks it
/// `needs_auth`; its message names the `claude auth login` command for the configured directory.
fn claude_agent_login_problem(value: &serde_json::Value) -> Result<Option<String>> {
    let integrations = value["data"]
        .as_array()
        .context("OpenCode-Integrationsliste ohne data")?;
    Ok(integrations
        .iter()
        .filter(|integration| integration["id"] == "claude-agent")
        .flat_map(|integration| integration["connections"].as_array().into_iter().flatten())
        .find(|connection| connection["status"]["status"] == "needs_auth")
        .map(|connection| {
            connection["status"]["message"]
                .as_str()
                .unwrap_or("needs_auth")
                .to_owned()
        }))
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/claude_agent_login_problem_reports_only_unauthenticated_references.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/claude_agent_connection_is_detected_only_for_claude_agent.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/claude_catalog_uses_enabled_native_ids_not_provider_ids_or_variants.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/session_escape_interrupt_stops_without_resuming_pending_input.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/session_escape_interrupt_retries_failed_delivery_but_never_a_later_turn.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/session_escape_interrupt_requires_a_native_receipt.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/claude_catalog_uses_the_registered_opencode_server.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/live_archive_shows_new_prompt_without_traversing_older_pages.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/archive_and_excerpt_timeouts_are_retryable_observations_not_runner_failures.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/switches_model_and_checks_the_native_session_receipt.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/unchanged_session_permissions_are_read_only.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/session_creation_selects_build_and_keeps_rejection_details.rs"
));

impl OpenCodeClient {
    pub async fn require_supported_service(&self) -> Result<()> {
        match self.status().await {
            OpenCodeStatus::Ready { .. } => Ok(()),
            OpenCodeStatus::Unsupported { version } => anyhow::bail!(upgrade_required(&version)),
            _ => anyhow::bail!(
                "OpenCode-Service nicht erreichbar; benötigt wird OpenCode V2 ab {}",
                distribution::VERSION
            ),
        }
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
        let response = request.send().await.map_err(|_| {
            if observing {
                anyhow::Error::new(ObservationReadFailed(
                    "OpenCode read transport unavailable".into(),
                ))
            } else {
                anyhow::anyhow!("OpenCode transport unavailable")
            }
        })?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let response = match RequestFailure::check_response(response, method, path).await {
            Ok(response) => response,
            Err(failure) => {
                let diagnostic = failure.to_string();
                let error = anyhow::Error::new(failure);
                return Err(if observing {
                    error.context(ObservationReadFailed(diagnostic))
                } else {
                    error
                });
            }
        };
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(Some(serde_json::Value::Null));
        }
        Ok(Some(response.json().await.map_err(|_| {
            if observing {
                anyhow::Error::new(ObservationReadFailed(
                    "Invalid OpenCode read response".into(),
                ))
            } else {
                anyhow::anyhow!("Invalid OpenCode response")
            }
        })?))
    }

    pub fn from_registration(path: &Path) -> Result<Self> {
        let registration: ServiceRegistration = serde_json::from_slice(&fs::read(path)?)?;
        Self::with_credentials(
            registration.url,
            registration.password,
            Duration::from_secs(3),
        )
    }

    pub fn matches_registration(&self, path: &Path) -> bool {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<ServiceRegistration>(&bytes).ok())
            .is_some_and(|registration| registration == self.registration)
    }

    /// Reuse a host-owned native service without writing another registration.
    pub fn from_credentials(url: String, password: String) -> Result<Self> {
        Self::with_credentials(url, password, Duration::from_secs(30))
    }

    fn with_credentials(url: String, password: String, timeout: Duration) -> Result<Self> {
        let registration = ServiceRegistration { url, password };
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
        if response.status() == StatusCode::NOT_FOUND {
            return OpenCodeStatus::Unsupported {
                version: "ohne native V2-API (/api/info fehlt)".into(),
            };
        }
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

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/discussion_only_allows_native_reads_search_and_questions.rs"
));

pub fn session_permissions(
    read_only: bool,
    repo_skills: Option<&[String]>,
    factory_skills: &[String],
    local_mcps: &[String],
    managed: bool,
) -> Option<serde_json::Value> {
    if read_only {
        return Some(serde_json::json!([{"action":"*","resource":"*","effect":"deny"}]));
    }
    let mut rules = Vec::new();
    if let Some(skills) = repo_skills {
        rules.push(serde_json::json!({"action":"skill","resource":"*","effect":"deny"}));
        rules.extend(
            skills
                .iter()
                .map(|id| serde_json::json!({"action":"skill","resource":id,"effect":"allow"})),
        );
    }
    if managed {
        rules.push(serde_json::json!({"action":"skill","resource":format!("{}*",factory_core::FACTORY_SKILL_PREFIX),"effect":"deny"}));
        rules.extend(
            factory_skills
                .iter()
                .map(|id| serde_json::json!({"action":"skill","resource":id,"effect":"allow"})),
        );
    }
    for name in local_mcps {
        rules.push(
            serde_json::json!({"action":format!("{name}_*"),"resource":"*","effect":"allow"}),
        );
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
impl std::error::Error for ObservationReadFailed {}
impl std::fmt::Display for ObservationReadFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn matches_factory_session(session: &serde_json::Value, id: &str, owner: &str) -> bool {
    session["id"] == id && session["metadata"]["factory_command"] == owner
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/cleanup_rejects_an_unowned_or_mismatched_session.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/cleanup_does_not_send_delete_for_an_active_session.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/cleanup_deletes_only_after_safety_checks_and_retries_an_already_deleted_session.rs"));

#[path = "archive_questions.rs"]
mod archive_questions;
#[path = "model_readiness.rs"]
mod model_readiness;
#[path = "prompts.rs"]
mod prompts;
#[path = "sessions.rs"]
mod sessions;
