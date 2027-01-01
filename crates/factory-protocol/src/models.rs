use crate::{RequestId, Revision, SubmitTask};
pub use factory_core::Reasoning;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type ReasoningPreferences = BTreeMap<String, Reasoning>;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelDetails {
    pub name: String,
    #[serde(default)]
    pub variants: Vec<String>,
}

impl ModelDetails {
    pub fn normalize(&self, reasoning: Reasoning) -> Reasoning {
        match reasoning {
            Reasoning::Variant { ref id } if !self.variants.contains(id) => Reasoning::ModelDefault,
            other => other,
        }
    }
}

pub fn native_model_details(
    value: &serde_json::Value,
    provider: &str,
) -> Option<BTreeMap<String, ModelDetails>> {
    let rows = value["data"].as_array()?;
    let mut result = BTreeMap::new();
    for model in rows {
        if model["providerID"] != provider
            || model["enabled"] == false
            || model["type"].as_str().is_some_and(|kind| kind != "chat")
        {
            continue;
        }
        let valid = |id: &str| {
            !id.trim().is_empty() && id.len() <= 200 && !id.chars().any(char::is_control)
        };
        let Some(id) = model["id"].as_str().filter(|id| valid(id)) else {
            continue;
        };
        let mut variants = Vec::new();
        for id in model["variants"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|variant| variant["id"].as_str())
        {
            if valid(id) && !variants.iter().any(|existing| existing == id) {
                variants.push(id.to_owned());
            }
        }
        result.insert(
            id.into(),
            ModelDetails {
                name: model["name"].as_str().unwrap_or(id).into(),
                variants,
            },
        );
    }
    Some(result)
}

pub const CATALOG_REFRESH_SECONDS: u64 = 60 * 60;

/// An access ID is a stable Factory provider alias, never a credential.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelSelection {
    pub access_id: String,
    pub model_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelAccess {
    pub id: String,
    pub name: String,
    pub models: Vec<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub transports: std::collections::BTreeMap<String, ModelTransport>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<String, ModelDetails>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelTransport {
    Chat,
    Responses,
    Messages,
}

impl ModelTransport {
    pub fn runtime_package(self) -> &'static str {
        match self {
            Self::Chat => "@opencode/ai/providers/openai-compatible",
            Self::Responses => "@opencode/ai/providers/openai-compatible/responses",
            Self::Messages => "@opencode/ai/providers/anthropic",
        }
    }
}

pub const COPILOT_INTEGRATION: &str = "github-copilot";
pub const COPILOT_ACCESS_PREFIX: &str = "factory-github-copilot-";
/// The signed-out tier must use OpenCode's native provider on the runner.
pub const OPENCODE_FREE_ACCESS: &str = "opencode";
/// Native OpenCode provider; requests never go through the Factory gateway.
pub const CLAUDE_AGENT_ACCESS: &str = "claude-agent";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaudeCatalog {
    Models(Vec<String>),
    Detailed(BTreeMap<String, ModelDetails>),
    Unavailable,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogState {
    pub revision: factory_core::RequestId,
    pub claude_enabled: bool,
    #[serde(default)]
    pub model_details: bool,
}

pub fn valid_claude_model_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 200 && !id.chars().any(char::is_control)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClaudeRunner {
    pub id: factory_core::RunnerId,
    pub name: String,
    pub online: bool,
    pub catalog_ready: bool,
    pub models: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClaudeRunnerOptions {
    pub selected: Option<factory_core::RunnerId>,
    pub runners: Vec<ClaudeRunner>,
    /// Factory process has been started with consent to use its host's Claude Code login.
    pub factory_granted: bool,
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/models/support/claude_runner_options_require_current_factory_consent.rs"
));

pub fn is_copilot_access(id: &str) -> bool {
    id.strip_prefix(COPILOT_ACCESS_PREFIX)
        .is_some_and(|suffix| {
            suffix
                .parse::<RequestId>()
                .is_ok_and(|id| id.to_string() == suffix)
        })
}

/// API-key providers use reserved alias prefixes so older access records and
/// ChatGPT selections retain their existing wire format and model IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyModelProvider {
    Gemini,
    OpenRouter,
    Anthropic,
    LiteLlm,
    Ollama,
    OpenCodeConsole,
}

impl KeyModelProvider {
    pub const ALL: [Self; 6] = [
        Self::Gemini,
        Self::OpenRouter,
        Self::Anthropic,
        Self::LiteLlm,
        Self::Ollama,
        Self::OpenCodeConsole,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Gemini => "Google Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::Anthropic => "Anthropic (Claude)",
            Self::LiteLlm => "LiteLLM",
            Self::Ollama => "Ollama",
            Self::OpenCodeConsole => "OpenCode Console",
        }
    }

    pub fn integration(self) -> &'static str {
        match self {
            Self::Gemini => "google",
            Self::OpenRouter => "openrouter",
            Self::Anthropic => "anthropic",
            Self::LiteLlm => "litellm",
            Self::Ollama => "ollama",
            // The credential store activates the first key of an integration
            // even with activate:false. Keep it out of native OpenCode.
            Self::OpenCodeConsole => "factory-opencode-console",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Gemini => "factory-google-",
            Self::OpenRouter => "factory-openrouter-",
            Self::Anthropic => "factory-anthropic-",
            Self::LiteLlm => "factory-litellm-",
            Self::Ollama => "factory-ollama-",
            Self::OpenCodeConsole => "factory-opencode-console-",
        }
    }

    pub fn new_access_id(self) -> String {
        format!("{}{}", self.prefix(), RequestId::new())
    }

    pub fn from_access_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| {
            id.strip_prefix(provider.prefix()).is_some_and(|suffix| {
                suffix
                    .parse::<RequestId>()
                    .is_ok_and(|id| id.to_string() == suffix)
            })
        })
    }

    pub fn runtime_package(self) -> &'static str {
        match self {
            Self::Gemini => "@opencode/ai/providers/google",
            Self::OpenRouter => "@opencode/ai/providers/openrouter",
            Self::Anthropic => "@opencode/ai/providers/anthropic",
            Self::LiteLlm | Self::Ollama | Self::OpenCodeConsole => {
                "@opencode/ai/providers/openai-compatible"
            }
        }
    }

    pub fn endpoint_env(self) -> Option<&'static str> {
        match self {
            Self::LiteLlm => Some("FACTORY_LITELLM_URL"),
            Self::Ollama => Some("FACTORY_OLLAMA_URL"),
            _ => None,
        }
    }

    pub fn key_optional(self) -> bool {
        self == Self::Ollama
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct RoleModels {
    pub orchestrator: Option<ModelSelection>,
    pub implementer: Option<ModelSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<ModelSelection>,
    pub supervisor: Option<ModelSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memorizer: Option<ModelSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merger: Option<ModelSelection>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FactoryModelSettings {
    pub revision: Revision,
    pub default_model: Option<ModelSelection>,
    #[serde(default)]
    pub roles: RoleModels,
    #[serde(default)]
    pub accesses: Vec<ModelAccess>,
    /// Keys are role names or "default"; omitted roles inherit independently.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reasoning: BTreeMap<String, Reasoning>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetFactoryModels {
    pub request_id: RequestId,
    pub settings: FactoryModelSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectModelSettings {
    pub revision: Revision,
    pub roles: RoleModels,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reasoning: BTreeMap<String, Reasoning>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetProjectModels {
    pub request_id: RequestId,
    pub settings: ProjectModelSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubmitTaskWithModel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<Vec<factory_core::TicketId>>,
    /// Opaque proposal key (directs::follow_up_key), scoped to the Chat conversion endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    pub submission: SubmitTask,
    /// Null means Default (inherit); save the effective pair only on release.
    pub implementer: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_mcps: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<Reasoning>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskModels {
    pub implementer_override: Option<ModelSelection>,
    pub orchestrator: Option<ModelSelection>,
    pub implementer: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<ModelSelection>,
    #[serde(default)]
    pub supervisor: Option<ModelSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memorizer: Option<ModelSelection>,
    /// "override" is the editable preference; role keys are pinned at enqueue.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reasoning: BTreeMap<String, Reasoning>,
}

pub const INTENT_MODEL_SELECTION_CAPABILITY: &str = "intent-model-selection-v1";

/// Changes only an unstarted Intent's Implementer selection, not its input or routing.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetTaskModel {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub implementer: ModelSelection,
    pub reasoning: Reasoning,
}

pub fn task_model_editable(ticket: &factory_core::Ticket) -> bool {
    !ticket.draft
        && ticket.status != factory_core::TicketState::Draft
        && ticket.execution_command.is_none()
        && ticket.requested_session.is_none()
        && matches!(
            ticket.status.lifecycle(),
            factory_core::TicketState::Backlog | factory_core::TicketState::Ready
        )
}
