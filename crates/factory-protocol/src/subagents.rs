use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "subagent-archives-v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavigationInventory {
    pub commands: std::collections::BTreeMap<factory_core::CommandId, u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavigationPresence {
    pub navigation: bool,
    pub questions: bool,
    /// Shell ID -> (start time, terminal status, end time, acknowledged cursor).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub completed_shells: std::collections::BTreeMap<String, (u64, String, Option<u64>, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subagent {
    pub session_id: String,
    pub parent_session_id: String,
    pub title: String,
    pub complete: bool,
    /// Native execution state, independent of the archive seal.
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub started_unix_ms: Option<u64>,
    #[serde(default)]
    pub ended_unix_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReportSubagent {
    pub ownership_epoch: u64,
    pub child: Subagent,
    pub messages: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubagentPage {
    #[serde(default)]
    pub main_session_id: String,
    pub count: u64,
    #[serde(default)]
    pub working: u64,
    pub entries: Vec<Subagent>,
    pub next_after: Option<String>,
    #[serde(default)]
    pub shells: Vec<NativeShell>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeShell {
    pub id: String,
    pub session_id: String,
    pub command: String,
    #[serde(default)]
    pub directory: String,
    pub status: String,
    pub output: String,
    #[serde(default)]
    pub output_cursor: u64,
    #[serde(default)]
    pub output_start: u64,
    #[serde(default)]
    pub output_size: u64,
    #[serde(default)]
    pub observed_unix_ms: u64,
    #[serde(default)]
    pub revision: u64,
    pub started_unix_ms: u64,
    pub ended_unix_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavigationReport {
    pub ownership_epoch: u64,
    pub observed_unix_ms: u64,
    /// A complete native family observation; omission never deletes an archive.
    pub sessions: Vec<Subagent>,
    /// Native process observations, not shell toolcalls. Includes exits since the last observation.
    pub shells: Vec<NativeShell>,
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
