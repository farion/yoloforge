use super::*;
use factory_protocol::{models::SetTaskModel, IntentSettings};

impl OptionsDialog {
    pub(crate) fn open_intent(app: &mut App, ticket: &Ticket) -> Self {
        Self::open_intent_options(app, ticket, OptionKind::Model)
    }

    pub(crate) fn open_intent_options(app: &mut App, ticket: &Ticket, kind: OptionKind) -> Self {
        let mut dialog = Self {
            kind,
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
            if matches!(kind, OptionKind::Mcps) {
                dialog.path()
            } else {
                format!("/v1/tasks/{}/settings", ticket.id)
            },
        );
        if let Some(Dialog::Read { request, .. }) = app.dialog.take() {
            dialog.read = Some(request);
        }
        dialog
    }

    pub(super) fn receive_options(&mut self, value: Value) -> Option<()> {
        if matches!(self.kind, OptionKind::Mcps) {
            if let Some((_, revision)) = self.intent.as_mut() {
                let settings: factory_protocol::mcp::IntentMcps =
                    serde_json::from_value(value).ok()?;
                *revision = settings.revision;
                self.mcps = Some(settings.optional_mcps);
                self.mcp_editable = true;
                return Some(());
            }
        }
        let options = self.parse_options(value)?;
        self.mcp_editable = options.mcp_editable;
        self.model = Some(options.model);
        self.reasoning = options.reasoning;
        self.mcps = Some(options.optional_mcps);
        Some(())
    }

    fn parse_options(&mut self, value: Value) -> Option<SessionOptions> {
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
        if matches!(self.kind, OptionKind::Mcps) {
            return Some(json!(factory_protocol::mcp::SetIntentMcps {
                request_id: RequestId::new(),
                expected_revision,
                optional_mcps: self.mcps.clone()?,
            }));
        }
        Some(json!(SetTaskModel {
            request_id: RequestId::new(),
            expected_revision,
            implementer: self.model.clone()?,
            reasoning: self.reasoning.clone(),
        }))
    }
}
