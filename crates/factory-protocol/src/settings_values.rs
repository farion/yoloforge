use factory_core::ProjectId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const CAPABILITY: &str = "settings-values-v1";
pub const RELEASE: &str = "release";
pub const AGENTS: &[&str] = &[
    "implementer",
    "reviewer",
    "merger",
    "integrator",
    "direct",
    "supervisor",
    "orchestrator",
    "orchestrator-question",
    "orchestrator-memory",
    "memorizer",
];
pub const WORKFLOWS: &[&str] = &[RELEASE];
pub const TOOLS: &[&str] = &[
    "factory_list_values",
    "factory_read_value",
    "factory_publish_github_release",
];
/// Read-only Chat tools; never grant a broad `factory_*` mutation wildcard.
pub const ANALYSIS_TOOLS: &[&str] = &[
    "factory_project",
    "factory_list_intents",
    "factory_list_sessions",
    "factory_read_intent",
    "factory_intent_history",
    "factory_read_session",
    "factory_session_log",
    "factory_project_log",
    "factory_server_logs",
    "factory_validation_runs",
    "factory_release_detail",
    "factory_releases",
];

pub fn valid_key(key: &str) -> bool {
    key.len() <= 64
        && key.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Value,
    Secret,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub key: String,
    pub kind: Kind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Metadata {
    #[serde(flatten)]
    pub input: Input,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grants {
    #[serde(default)]
    pub projects: BTreeSet<ProjectId>,
    #[serde(default)]
    pub agents: BTreeSet<String>,
    #[serde(default)]
    pub workflows: BTreeSet<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    #[serde(flatten)]
    pub metadata: Metadata,
    pub grants: Grants,
    pub shadows_factory: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Catalog {
    pub entries: Vec<Entry>,
    pub projects: Vec<ProjectChoice>,
    pub agents: Vec<String>,
    pub workflows: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct ProjectChoice {
    pub id: ProjectId,
    pub name: String,
}

// Request only: never put in a durable client outbox or a response.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    pub key: String,
    pub kind: Kind,
    pub description: String,
    pub grants: Grants,
    pub value: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Tool {
    List,
    Read { key: String },
    PublishGithubRelease { key: String, tag: String },
}

#[derive(Serialize, Deserialize)]
pub struct RunGrant {
    pub token: String,
    pub session_root: factory_core::CommandId,
    pub publish: bool,
    #[serde(default)]
    pub analysis: bool,
}
