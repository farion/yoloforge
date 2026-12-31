use factory_core::{CommandId, RequestId, TicketId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProjectAgents {
    pub implementer: Vec<Assignment>,
    pub reviewer: Vec<Assignment>,
    pub sessions: Vec<AgentSession>,
    pub cleanup: std::collections::BTreeMap<String, CleanupStatus>,
    /// `None` when an older Factory does not report Direct activity.
    #[serde(default)]
    pub working_directs: Option<Vec<DirectAssignment>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectAssignment {
    pub id: CommandId,
    pub root: Option<CommandId>,
    pub reference: Option<String>,
    pub title: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CleanupStatus {
    pub pending: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeleteSessions {
    pub request_id: RequestId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionDeletion {
    pub root: CommandId,
    pub execution: CommandId,
    pub ownership_epoch: u64,
    pub may_have_native_session: bool,
    /// Original immutable session identity, also available after a lost local journal.
    /// Derived from commands, never a second persisted copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_command: Option<factory_core::RunnerCommand>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeletionReport {
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Assignment {
    pub id: TicketId,
    pub title: String,
    #[serde(default)]
    pub key: String,
    #[serde(default = "default_assignment_working")]
    pub working: bool,
}

// Older servers report accepted assignments without their work phase.
fn default_assignment_working() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentSession {
    pub role: String,
    pub root: CommandId,
    pub latest: CommandId,
    pub state: String,
    pub created_unix_ms: u64,
}
