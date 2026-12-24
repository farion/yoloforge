//! Explicit, live-revocable Chat administration. Never includes releases.
use crate::*;
pub const TOOLS: &[&str] = &["factory_admin_context", "factory_admin_manage"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability { Intents, Transitions, Sessions, ProjectSettings, FactoryModels, Grants }

impl Capability {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Intents => "intents", Self::Transitions => "transitions",
            Self::Sessions => "sessions", Self::ProjectSettings => "project_settings",
            Self::FactoryModels => "factory_models", Self::Grants => "grants",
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
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    IntentAction { resource: TicketId, body: RunIntentAction },
    EditIntent { resource: TicketId, body: SubmitTask },
    RetryIntent { resource: TicketId, body: RetryTask },
    CancelIntent { resource: TicketId, body: RevisionRequest },
    ReleaseOrphan { resource: TicketId, body: ReleaseOrphan },
    RetryTransition { resource: StreamId, body: RetryControl },
    ControlStream { resource: StreamId, body: SetControl },
    InterruptSession { resource: CommandId, body: InterruptSession },
    TerminateCommand { resource: CommandId, body: RequestTermination },
    PromptSession { resource: CommandId, body: PromptSession },
    PauseProject { body: PauseProject },
    SessionLimit { body: SetSessionLimit },
    ConfigureScheduler { body: SetScheduler },
    FactoryModels { body: models::SetFactoryModels },
    SetGrant { resource: CommandId, body: SetGrant },
}

impl Operation {
    pub fn request_id(&self) -> RequestId {
        match self {
            Self::IntentAction {body,..} => body.request_id,
            Self::EditIntent {body,..} => body.task.request_id,
            Self::RetryIntent {body,..} => body.request_id,
            Self::CancelIntent {body,..} => body.request_id,
            Self::ReleaseOrphan {body,..} => body.request_id,
            Self::RetryTransition {body,..} => body.request_id,
            Self::ControlStream {body,..} => body.request_id,
            Self::InterruptSession {body,..} => body.request_id,
            Self::TerminateCommand {body,..} => body.request_id,
            Self::PromptSession {body,..} => body.request_id,
            Self::PauseProject {body} => body.request_id,
            Self::SessionLimit {body} => body.request_id,
            Self::ConfigureScheduler {body} => body.request_id,
            Self::FactoryModels {body} => body.request_id,
            Self::SetGrant {body,..} => body.request_id,
        }
    }
    pub fn permission(&self) -> Permission {
        let (capability,resource) = match self {
            Self::IntentAction {resource,..} | Self::EditIntent {resource,..} |
            Self::RetryIntent {resource,..} | Self::CancelIntent {resource,..} |
            Self::ReleaseOrphan {resource,..} => (Capability::Intents,resource.to_string()),
            Self::RetryTransition {resource,..} | Self::ControlStream {resource,..} =>
                (Capability::Transitions,resource.to_string()),
            Self::InterruptSession {resource,..} | Self::TerminateCommand {resource,..} |
            Self::PromptSession {resource,..} => (Capability::Sessions,resource.to_string()),
            Self::PauseProject {..} | Self::SessionLimit {..} | Self::ConfigureScheduler {..} =>
                (Capability::ProjectSettings,"*".into()),
            Self::FactoryModels {..} => (Capability::FactoryModels,"*".into()),
            Self::SetGrant {resource,..} => (Capability::Grants,resource.to_string()),
        };
        Permission {capability,resource}
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manage {
    pub reason: String,
    pub operation: Operation,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn stateless_chat_admin_wire_is_typed_scoped_and_excludes_deployment() {
        let resource=TicketId::new(); let request=RequestId::new();
        let manage:Manage=serde_json::from_value(json!({"reason":"Resume normal routing","operation":{
            "action":"intent_action","resource":resource,
            "body":{"request_id":request,"expected_revision":3,"action":"requeue"}
        }})).unwrap();
        assert_eq!(manage.operation.request_id(),request);
        assert_eq!(manage.operation.permission(),Permission {capability:Capability::Intents,resource:resource.to_string()});
        for operation in [
            json!({"action":"start_release","resource":resource,"body":{}}),
            json!({"action":"deploy","body":{}}),
            json!({"action":"cancel_intent","project":ProjectId::new(),"resource":resource,
                "body":{"request_id":request,"expected_revision":3}}),
            json!({"action":"cancel_intent","resource":resource,"body":{"request_id":request}}),
        ] {
            assert!(serde_json::from_value::<Operation>(operation).is_err());
        }
    }
}
