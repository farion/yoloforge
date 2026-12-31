use super::*;
use factory_protocol::{models::SetTaskModel, IntentSettings};

impl OptionsDialog {
    pub(crate) fn open_intent(app: &mut App, ticket: &Ticket) -> Self {
        let mut dialog = Self {
            kind: OptionKind::Model,
            project: ticket.project_id,
            initial: None,
            intent: Some((ticket.id, ticket.revision)),
            root: CommandId::new(),
            read: None,
            write: None,
            mcp_check: None,
            loaded: false,
            mcp_editable: false,
            model: None,
            reasoning: Reasoning::Inherit,
            mcps: None,
            error: None,
        };
        app.read(
            dialog.kind.title(),
            format!("/v1/tasks/{}/settings", ticket.id),
        );
        if let Some(Dialog::Read { request, .. }) = app.dialog.take() {
            dialog.read = Some(request);
        }
        dialog
    }

    pub(super) fn receive_options(&mut self, value: Value) -> Option<SessionOptions> {
        let Some((_, revision)) = self.intent.as_mut() else {
            return serde_json::from_value(value).ok();
        };
        let settings: IntentSettings = serde_json::from_value(value).ok()?;
        let models = settings.models?;
        *revision = settings.revision;
        Some(SessionOptions {
            model: models.implementer?,
            reasoning: models
                .reasoning
                .get("override")
                .cloned()
                .unwrap_or(Reasoning::Inherit),
            optional_mcps: Vec::new(),
            mcp_editable: false,
        })
    }

    pub(super) fn intent_body(&self) -> Option<Value> {
        let (_, expected_revision) = self.intent?;
        Some(json!(SetTaskModel {
            request_id: RequestId::new(),
            expected_revision,
            implementer: self.model.clone()?,
            reasoning: self.reasoning.clone(),
        }))
    }
}
