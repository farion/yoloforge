use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "subagent-archives-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Subagent {
    pub session_id: String,
    pub parent_session_id: String,
    pub title: String,
    pub complete: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportSubagent {
    pub ownership_epoch: u64,
    pub child: Subagent,
    pub messages: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubagentPage {
    pub count: u64,
    pub entries: Vec<Subagent>,
    pub next_after: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubagentFileRef {
    pub message_id: String,
    pub uri: String,
    pub name: String,
    pub mime: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubagentScanPage {
    pub ownership_epoch: u64,
    pub child: Subagent,
    pub messages: Vec<serde_json::Value>,
    /// Present only on the final page. Counts native messages, not media.
    pub message_count: Option<u64>,
    /// Cleanup rechecks the entire already-sealed native transcript without changing it.
    #[serde(default)]
    pub verify_only: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubagentAssetChunk {
    pub ownership_epoch: u64,
    pub session_id: String,
    pub chunk: factory_core::ArchiveBlobChunk,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubagentArchivedFile {
    pub root_command_id: factory_core::CommandId,
    pub file: factory_core::ArchiveBlob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubagentWindow {
    #[serde(flatten)]
    pub history: crate::ArchiveWindow,
    #[serde(default)]
    pub files: Vec<SubagentArchivedFile>,
}
