use factory_core::{CommandId, RequestId, RunnerId, TicketId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InputPurgeCommand {
    pub id: CommandId,
    pub root: CommandId,
    pub ownership_epoch: u64,
    pub may_have_session: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InputPurgeJob {
    pub request_id: RequestId,
    pub ticket_id: TicketId,
    pub runner_id: RunnerId,
    pub commands: Vec<InputPurgeCommand>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputPurgeReport {
    pub complete: bool,
    pub blocker: Option<String>,
    /// False for missing provenance/identity: time alone cannot repair these.
    /// Omit the default to remain compatible with older Factory servers.
    #[serde(default = "retryable_default", skip_serializing_if = "is_retryable")]
    pub retryable: bool,
}

fn retryable_default() -> bool {
    true
}
fn is_retryable(value: &bool) -> bool {
    *value
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputPurgeStatus {
    pub ticket_id: TicketId,
    pub complete: bool,
    pub blocker: Option<String>,
    pub solution: Option<String>,
}

/// Explicit attribution of a historical copy whose original routing link was lost.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmInputPurgeScope {
    pub request_id: RequestId,
    pub commands: Vec<CommandId>,
}
