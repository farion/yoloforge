use super::*;

#[derive(Clone, Copy)]
pub(super) struct Action {
    id: u64,
    previous: RequestId,
    operation: RequestId,
    mode: PromptDelivery,
    confirmed: bool,
}

#[derive(Debug, PartialEq)]
enum Phase {
    Sending,
    Accepted,
    Failed,
}

impl App {
    pub(super) fn validate_delivery_receipt(
        &self,
        id: u64,
        result: Result<Value, Failure>,
    ) -> Result<Value, Failure> {
        if result.as_ref().is_ok_and(|v| v.as_bool() != Some(true))
            && self
                .settings
                .pending
                .iter()
                .any(|r| r.id == id && r.path.ends_with("/prompt-delivery"))
        {
            return Err(Failure {
                message: crate::tr!("Übertragung fehlgeschlagen").into(),
                uncertain: true,
            });
        }
        result
    }

    fn delivery_phase(&self, action: Action) -> Phase {
        if action.confirmed || matches!(self.responses.get(&action.id), Some(Ok(Value::Bool(true))))
        {
            Phase::Accepted
        } else if self.in_flight.contains(&action.id) {
            Phase::Sending
        } else {
            Phase::Failed
        }
    }

    pub(crate) fn change_delivery(
        &mut self,
        state: &PromptDeliveryState,
        mode: PromptDelivery,
        label: &str,
    ) {
        if !state.can_change() || self.delivery_actions.contains_key(&state.prompt_request_id) {
            return;
        }
        let Some(root) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.commands.iter().find(|c| c.id == state.command_id))
            .map(|c| c.session_root())
        else {
            return;
        };
        let operation = RequestId::new();
        let id = self.write(
            label,
            "POST",
            format!("/v1/commands/{root}/prompt-delivery"),
            serde_json::json!(ChangePromptDelivery {
                request_id: operation,
                command_id: state.command_id,
                prompt_request_id: state.prompt_request_id,
                delivery: mode,
            }),
        );
        self.delivery_actions.insert(
            state.prompt_request_id,
            Action {
                id,
                previous: state.operation_id,
                operation,
                mode,
                confirmed: false,
            },
        );
    }

    // A snapshot can arrive before the HTTP receipt. Keep the row until the
    // runner reports the new mode, not merely the Factory's pending operation.
    pub(super) fn observe_delivery(&mut self, state: &PromptDeliveryState) -> bool {
        let Some(action) = self.delivery_actions.get_mut(&state.prompt_request_id) else {
            return false;
        };
        let ours = state.operation_id == action.operation;
        if state.is_terminal()
            || (state.operation_id != action.previous && (!ours || !state.pending))
        {
            self.delivery_actions.remove(&state.prompt_request_id);
        } else if ours {
            action.confirmed = true;
        }
        ours
    }

    fn retry_delivery(&mut self, state: &PromptDeliveryState, action: Action) {
        if self.delivery_phase(action) != Phase::Failed {
            return;
        }
        if self.settings.pending.iter().any(|r| r.id == action.id) {
            self.retry(action.id);
        } else {
            self.delivery_actions.remove(&state.prompt_request_id);
            self.change_delivery(state, action.mode, crate::tr!("Erneut versuchen"));
        }
    }

    pub(crate) fn show_delivery_feedback(
        &mut self,
        ui: &mut egui::Ui,
        state: &PromptDeliveryState,
    ) -> bool {
        let Some(&action) = self.delivery_actions.get(&state.prompt_request_id) else {
            return false;
        };
        let phase = self.delivery_phase(action);
        if phase == Phase::Failed {
            if ui.small_button(crate::tr!("Erneut versuchen")).clicked() {
                self.retry_delivery(state, action);
                ui.ctx()
                    .request_discard("show prompt delivery retry in the click frame");
            }
            ui.add(
                egui::Label::new(
                    RichText::new(crate::tr!("Übertragung fehlgeschlagen"))
                        .small()
                        .color(RED),
                )
                .truncate(),
            );
            ui.colored_label(RED, egui_phosphor::regular::WARNING);
            return true;
        }
        let accepted = phase == Phase::Accepted;
        let label = match (action.mode, accepted) {
            (PromptDelivery::Interrupt, false) => crate::tr!("Wird sofort gesendet …"),
            (PromptDelivery::Interrupt, true) => crate::tr!("Sofortige Zustellung angenommen"),
            (PromptDelivery::Queue, false) => crate::tr!("Wird für nächsten Turn vorgemerkt …"),
            (PromptDelivery::Queue, true) => crate::tr!("Für nächsten Turn vorgemerkt"),
            (PromptDelivery::Steer, false) => crate::tr!("Wird für nächsten Schritt vorgemerkt …"),
            (PromptDelivery::Steer, true) => crate::tr!("Für nächsten Schritt vorgemerkt"),
            (PromptDelivery::Cancel, false) => crate::tr!("Wird zurückgezogen …"),
            (PromptDelivery::Cancel, true) => crate::tr!("Rücknahme angenommen"),
        };
        ui.add(
            egui::Label::new(RichText::new(label).small().color(if accepted {
                GREEN
            } else {
                BLUE
            }))
            .truncate(),
        );
        if accepted {
            ui.colored_label(GREEN, egui_phosphor::regular::CHECK);
        } else {
            ui.add(egui::Spinner::new().size(14.0).color(BLUE));
        }
        true
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app/delivery_feedback.rs"]
mod tests;
