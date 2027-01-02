//! Explicit, live-revocable Chat administration. Never includes releases.
use crate::*;
pub const TOOLS: &[&str] = &["factory_admin_context", "factory_admin_manage"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Intents,
    Transitions,
    Sessions,
    ProjectSettings,
    FactoryModels,
    Grants,
}

impl Capability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Intents => "intents",
            Self::Transitions => "transitions",
            Self::Sessions => "sessions",
            Self::ProjectSettings => "project_settings",
            Self::FactoryModels => "factory_models",
            Self::Grants => "grants",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permission {
    pub capability: Capability,
    /// UUID of a resource in the Chat's project, or "*" for the whole project.
    /// factory_models "*" explicitly authorizes Factory-wide model settings.
    pub resource: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatAdminGrant {
    pub revision: Revision,
    pub permissions: Vec<Permission>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetGrant {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub permissions: Vec<Permission>,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevisionRequest {
    pub request_id: RequestId,
    pub expected_revision: Revision,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseOrphan {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub stream: StreamId,
    pub expected_stream_revision: Revision,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentMessage {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub prompt: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntentControl {
    pub request_id: RequestId,
    pub command_id: CommandId,
    pub expected_revision: Revision,
    pub action: ControlAction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    MessageIntent {
        resource: TicketId,
        body: IntentMessage,
    },
    ControlIntent {
        resource: TicketId,
        body: IntentControl,
    },
    IntentAction {
        resource: TicketId,
        body: RunIntentAction,
    },
    EditIntent {
        resource: TicketId,
        body: SubmitTask,
    },
    RetryIntent {
        resource: TicketId,
        body: RetryTask,
    },
    CancelIntent {
        resource: TicketId,
        body: RevisionRequest,
    },
    DeleteIntent {
        resource: TicketId,
        body: DeleteTask,
    },
    ReleaseOrphan {
        resource: TicketId,
        body: ReleaseOrphan,
    },
    RetryTransition {
        resource: StreamId,
        body: RetryControl,
    },
    ControlStream {
        resource: StreamId,
        body: SetControl,
    },
    InterruptSession {
        resource: CommandId,
        body: InterruptSession,
    },
    TerminateCommand {
        resource: CommandId,
        body: RequestTermination,
    },
    PromptSession {
        resource: CommandId,
        body: PromptSession,
    },
    PauseProject {
        body: PauseProject,
    },
    SessionLimit {
        body: SetSessionLimit,
    },
    ConfigureScheduler {
        body: SetScheduler,
    },
    FactoryModels {
        body: models::SetFactoryModels,
    },
    SetGrant {
        resource: CommandId,
        body: SetGrant,
    },
}

impl Operation {
    pub fn request_id(&self) -> RequestId {
        match self {
            Self::MessageIntent { body, .. } => body.request_id,
            Self::ControlIntent { body, .. } => body.request_id,
            Self::IntentAction { body, .. } => body.request_id,
            Self::EditIntent { body, .. } => body.task.request_id,
            Self::RetryIntent { body, .. } => body.request_id,
            Self::CancelIntent { body, .. } => body.request_id,
            Self::DeleteIntent { body, .. } => body.request_id,
            Self::ReleaseOrphan { body, .. } => body.request_id,
            Self::RetryTransition { body, .. } => body.request_id,
            Self::ControlStream { body, .. } => body.request_id,
            Self::InterruptSession { body, .. } => body.request_id,
            Self::TerminateCommand { body, .. } => body.request_id,
            Self::PromptSession { body, .. } => body.request_id,
            Self::PauseProject { body } => body.request_id,
            Self::SessionLimit { body } => body.request_id,
            Self::ConfigureScheduler { body } => body.request_id,
            Self::FactoryModels { body } => body.request_id,
            Self::SetGrant { body, .. } => body.request_id,
        }
    }
    pub fn permission(&self) -> Permission {
        let (capability, resource) = match self {
            Self::MessageIntent { resource, .. }
            | Self::ControlIntent { resource, .. }
            | Self::IntentAction { resource, .. }
            | Self::EditIntent { resource, .. }
            | Self::RetryIntent { resource, .. }
            | Self::CancelIntent { resource, .. }
            | Self::DeleteIntent { resource, .. }
            | Self::ReleaseOrphan { resource, .. } => (Capability::Intents, resource.to_string()),
            Self::RetryTransition { resource, .. } | Self::ControlStream { resource, .. } => {
                (Capability::Transitions, resource.to_string())
            }
            Self::InterruptSession { resource, .. }
            | Self::TerminateCommand { resource, .. }
            | Self::PromptSession { resource, .. } => (Capability::Sessions, resource.to_string()),
            Self::PauseProject { .. }
            | Self::SessionLimit { .. }
            | Self::ConfigureScheduler { .. } => (Capability::ProjectSettings, "*".into()),
            Self::FactoryModels { .. } => (Capability::FactoryModels, "*".into()),
            Self::SetGrant { resource, .. } => (Capability::Grants, resource.to_string()),
        };
        Permission {
            capability,
            resource,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manage {
    pub reason: String,
    pub operation: Operation,
}

#[cfg(test)]
#[path = "../tests/unit/chat_admin/tests.rs"]
mod tests;
