use factory_core::{CommandId, KnowledgeId};
use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "factory-project-knowledge-tool-v1";
pub const TOOL: &str = "factory_project_knowledge";

/// A read-only grant for one running command. Never placed in session metadata.
#[derive(Deserialize, Serialize)]
pub struct Grant {
    pub token: String,
    pub session_root: CommandId,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lookup {
    pub query: Option<String>,
    pub id: Option<KnowledgeId>,
}

#[derive(Deserialize, Serialize)]
pub struct Reference {
    pub id: KnowledgeId,
    pub title: String,
    pub content: String,
    pub source: String,
    pub source_command: Option<CommandId>,
    pub truncated: bool,
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/project_knowledge/support/submit_task_wire_distinguishes_omission_from_explicit_opt_out.rs"));
