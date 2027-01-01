use super::*;

pub(super) fn movable(s: &Snapshot, ticket: &Ticket) -> bool {
    factory_core::intent_order::movable(ticket)
        && !s
            .streams
            .iter()
            .any(|stream| stream.ticket_ids.contains(&ticket.id))
}

pub(super) fn poll(app: &mut App) {
    let Some(receiver) = app.factory_flow.order_request.as_mut() else {
        return;
    };
    let result = match receiver.try_recv() {
        Ok(result) => result,
        Err(tokio::sync::oneshot::error::TryRecvError::Empty) => return,
        Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
            app.factory_flow.order_request = None;
            app.project_notice(
                crate::app::ToastKind::Error,
                app.settings.project,
                crate::tr!(
                    "Verbindung beim Speichern unterbrochen. Liste neu laden und Eintrag prüfen."
                ),
            );
            return;
        }
    };
    app.factory_flow.order_request = None;
    match result {
        Ok(value) => {
            if let Ok(policy) = serde_json::from_value::<SchedulerPolicy>(value) {
                if let Some(snapshot) = app.snapshot.as_mut() {
                    let snapshot = std::sync::Arc::make_mut(snapshot);
                    if let Some(current) = snapshot
                        .scheduler_policies
                        .iter_mut()
                        .find(|current| current.project_id == policy.project_id)
                    {
                        if current.revision.0 <= policy.revision.0 {
                            *current = policy;
                        }
                    }
                }
            } else {
                app.project_notice(
                    crate::app::ToastKind::Error,
                    app.settings.project,
                    crate::tr!("Unerwartete Antwort der Factory."),
                );
            }
        }
        Err(error) => app.project_notice(
            crate::app::ToastKind::Error,
            app.settings.project,
            error.message,
        ),
    }
}

pub(super) fn send(app: &mut App, s: &Snapshot, intent: TicketId, before: Option<TicketId>) {
    if !app.online || app.factory_flow.order_request.is_some() || before == Some(intent) {
        return;
    }
    let Some(ticket) = s.tickets.iter().find(|ticket| ticket.id == intent) else {
        return;
    };
    let Some(policy) = s
        .scheduler_policies
        .iter()
        .find(|policy| policy.project_id == ticket.project_id)
    else {
        return;
    };
    app.factory_flow.order_request = app.backend.values_request(
        "POST",
        format!("/v1/projects/{}/intent-order", ticket.project_id),
        serde_json::json!(factory_protocol::MoveQueuedIntent {
            request_id: RequestId::new(),
            expected_revision: policy.revision,
            intent,
            before,
        }),
    );
}

pub(super) fn controls(
    ui: &mut egui::Ui,
    response: &egui::Response,
    s: &Snapshot,
    ticket: &Ticket,
    waiting: &[TicketId],
    enabled: bool,
) -> Option<(TicketId, Option<TicketId>)> {
    if !enabled || !movable(s, ticket) {
        return None;
    }
    let index = waiting.iter().position(|id| *id == ticket.id)?;
    if response.drag_started() {
        response.dnd_set_drag_payload(ticket.id);
    }
    let mut result = None;
    if let Some(source) = response.dnd_hover_payload::<TicketId>() {
        if *source != ticket.id {
            let after = ui
                .input(|input| input.pointer.hover_pos())
                .is_some_and(|point| point.y > response.rect.center().y);
            let y = if after {
                response.rect.bottom()
            } else {
                response.rect.top()
            };
            ui.painter().line_segment(
                [
                    egui::pos2(response.rect.left(), y),
                    egui::pos2(response.rect.right(), y),
                ],
                Stroke::new(3.0_f32, ui.visuals().selection.stroke.color),
            );
            if let Some(source) = response.dnd_release_payload::<TicketId>() {
                result = Some((
                    *source,
                    if after {
                        waiting.get(index + 1).copied()
                    } else {
                        Some(ticket.id)
                    },
                ));
            }
        }
    }
    let mut up = false;
    let mut down = false;
    response.context_menu(|ui| {
        up = ui
            .add_enabled(index > 0, egui::Button::new(crate::tr!("Weiter nach oben")))
            .clicked();
        down = ui
            .add_enabled(
                index + 1 < waiting.len(),
                egui::Button::new(crate::tr!("Weiter nach unten")),
            )
            .clicked();
        if up || down {
            ui.close();
        }
    });
    if response.has_focus() {
        ui.input_mut(|input| {
            up |= input.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp) && index > 0;
            down |= input.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown)
                && index + 1 < waiting.len();
        });
    }
    if up {
        result = Some((ticket.id, Some(waiting[index - 1])));
    }
    if down {
        result = Some((ticket.id, waiting.get(index + 2).copied()));
    }
    result
}
