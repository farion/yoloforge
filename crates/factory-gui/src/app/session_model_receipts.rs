use super::*;
use factory_protocol::directs::{SessionOptionChange, SetSessionOptions};

impl App {
    pub(crate) fn apply_session_model_receipt(&mut self, id: u64, result: &Result<Value, Failure>) {
        if !result.as_ref().is_ok_and(|value| value["saved"] == true) {
            return;
        }
        let Some(request) = self.settings.pending.iter().find(|r| {
            r.id == id
                && r.server == self.server
                && r.path.starts_with("/v1/commands/")
                && r.path.ends_with("/session-options")
        }) else {
            return;
        };
        if let (Some(root), Ok(SetSessionOptions { change, .. }), Some(snapshot)) = (
            request
                .path
                .split('/')
                .nth(3)
                .and_then(|id| id.parse().ok()),
            serde_json::from_value(request.body.clone()),
            self.snapshot.as_mut(),
        ) {
            let snapshot = std::sync::Arc::make_mut(snapshot);
            match change {
                SessionOptionChange::Model(model) => {
                    snapshot.session_models.insert(root, model);
                }
                SessionOptionChange::Selection { model, reasoning } => {
                    snapshot.session_models.insert(root, model);
                    snapshot.session_reasoning.insert(root, reasoning);
                }
                SessionOptionChange::OptionalMcps(_) => {}
            }
        }
    }
}
