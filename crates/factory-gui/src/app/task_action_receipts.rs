use super::*;

impl App {
    pub(super) fn task_action_receipts(
        &mut self,
        id: u64,
        toast_project: Option<ProjectId>,
        mut result: Result<Value, Failure>,
    ) -> (Result<Value, Failure>, Option<String>) {
        let mut task_notice = None;
        if let Some(request) = self
            .settings
            .pending
            .iter()
            .find(|r| {
                r.id == id
                    && r.method == "POST"
                    && r.path.starts_with("/v1/tasks/")
                    && r.path.ends_with("/return-to-draft")
            })
            .cloned()
        {
            if let Ok(value) = &result {
                match serde_json::from_value::<DraftReset>(value.clone()) {
                                Ok(reset) if request.path == format!("/v1/tasks/{}/return-to-draft", reset.ticket_id)
                                    && request.body["previous_command"] == serde_json::json!(reset.command_id)
                                    && request.body["request_id"] == serde_json::json!(reset.request_id) =>
                                {
                                    if request.server == self.server {
                                        if let Some(s) = &mut self.snapshot {
                                            let s = std::sync::Arc::make_mut(s);
                                            if s.tickets.iter().any(|t| t.id == reset.ticket_id && t.execution_command == Some(reset.command_id))
                                                && !s.draft_resets.iter().any(|d| d.request_id == reset.request_id)
                                            {
                                                s.draft_resets.push(reset);
                                            }
                                        }
                                    }
                                }
                                _ => result = Err(Failure { message: crate::tr!("Zurück zum Entwurf konnte nicht angefordert werden. Details stehen im Log.").into(), uncertain: true }),
                            }
            }
            if let Err(error) = &result {
                self.write_failure_notice(error, toast_project,
                                crate::tr!("Zurück zum Entwurf konnte nicht angefordert werden. Details stehen im Log."));
                self.action_errors.push((
                    crate::overview::now_ms(),
                    format!("{}: {}", request.label, error.message),
                ));
            }
        }
        if let Some(request) = self
            .settings
            .pending
            .iter()
            .find(|r| {
                r.id == id
                    && r.method == "POST"
                    && r.path.starts_with("/v1/tasks/")
                    && r.path.ends_with("/action")
            })
            .cloned()
        {
            if let Ok(value) = &result {
                let receipt = serde_json::from_value::<RunIntentAction>(request.body.clone())
                    .ok()
                    .zip(serde_json::from_value::<Ticket>(value.clone()).ok())
                    .filter(|(action, ticket)| {
                        request.path == format!("/v1/tasks/{}/action", ticket.id)
                            && ticket.revision.0 > action.expected_revision.0
                            && (action.action != IntentAction::Accept
                                || ticket.status == TicketState::Accepted)
                    });
                if let Some((action, ticket)) = receipt {
                    if let Some(snapshot) = self
                        .snapshot
                        .as_mut()
                        .filter(|_| request.server == self.server)
                    {
                        if matches!(
                            action.action,
                            IntentAction::Unarchive | IntentAction::Archive
                        ) && !snapshot
                            .tickets
                            .iter()
                            .any(|t| t.id == ticket.id && t.revision.0 > ticket.revision.0)
                        {
                            if action.action == IntentAction::Unarchive {
                                self.kept_active_intents.insert(ticket.id, ticket.revision);
                            } else {
                                self.kept_active_intents.remove(&ticket.id);
                            }
                        }
                        if let Some(current) = std::sync::Arc::make_mut(snapshot)
                            .tickets
                            .iter_mut()
                            .find(|t| t.id == ticket.id && t.revision.0 < ticket.revision.0)
                        {
                            *current = ticket;
                        }
                    }
                    task_notice = Some(
                        match action.action {
                            IntentAction::Requeue => crate::tr!("Intent erneut eingereiht."),
                            IntentAction::Implement => crate::tr!("Implementierung eingereiht."),
                            IntentAction::Validate => crate::tr!("Validierung eingereiht."),
                            IntentAction::Merge => crate::tr!("Merge-Auftrag eingereiht."),
                            IntentAction::Accept => crate::tr!("Intent abgenommen."),
                            IntentAction::Unarchive => crate::tr!("Intent aus dem Archiv geholt."),
                            IntentAction::Archive => crate::tr!("Intent archiviert."),
                        }
                        .into(),
                    );
                } else {
                    result = Err(Failure {
                        message: "Unexpected intent action receipt".into(),
                        uncertain: true,
                    });
                }
            }
            if let Err(error) = &result {
                self.write_failure_notice(error, toast_project,
                                crate::tr!("Aktion konnte nicht eingereiht werden. Öffne das Menü erneut. Details stehen im Log."));
                self.action_errors.push((
                    crate::overview::now_ms(),
                    format!("{}: {}", request.label, error.message),
                ));
            }
        }
        if let Some(request) = self
            .settings
            .pending
            .iter()
            .find(|r| {
                r.id == id
                    && r.method == "POST"
                    && r.path.starts_with("/v1/tasks/")
                    && (r.path.ends_with("/retry") || r.path.ends_with("/accept-solution"))
            })
            .cloned()
        {
            let accept = request.path.ends_with("/accept-solution");
            let action = if accept { "accept-solution" } else { "retry" };
            if let Ok(value) = &result {
                match serde_json::from_value::<Ticket>(value.clone()) {
                    Ok(ticket)
                        if request.path == format!("/v1/tasks/{}/{action}", ticket.id)
                            && ((ticket.execution_command.is_some()
                                && serde_json::to_value(ticket.execution_command)
                                    .ok()
                                    .as_ref()
                                    != Some(&request.body["previous_command"]))
                                || (ticket.status != TicketState::Draft
                                    && ticket.execution_command.is_none()
                                    && ticket.requested_session.is_none()
                                    && matches!(
                                        ticket.status.lifecycle(),
                                        TicketState::Backlog | TicketState::Ready
                                    ))
                                || (accept
                                    && ticket.status
                                        == TicketState::IntegrationCheckoutResume
                                    && serde_json::to_value(ticket.execution_command)
                                        .ok()
                                        .as_ref()
                                        == Some(&request.body["previous_command"]))) =>
                    {
                        if request.server == self.server {
                            let intent = ticket.id;
                            if let Some(snapshot) = &mut self.snapshot {
                                if let Some(current) = std::sync::Arc::make_mut(snapshot)
                                    .tickets
                                    .iter_mut()
                                    .find(|t| t.id == intent && t.revision.0 <= ticket.revision.0)
                                {
                                    *current = ticket;
                                }
                            }
                            if !accept
                                && self
                                    .active_tab
                                    .checked_sub(1)
                                    .and_then(|index| self.tabs.get(index))
                                    .is_some_and(|tab| tab.intent == Some(intent))
                            {
                                self.select_intent_tab(intent, None);
                            }
                        }
                        task_notice = Some(
                            if accept {
                                crate::tr!("Lösung angenommen.")
                            } else {
                                crate::tr!("Intent erneut eingereiht.")
                            }
                            .into(),
                        );
                    }
                    _ => {
                        result = Err(Failure {
                            message: crate::tr!("Erneutes Einreihen nicht eindeutig bestätigt.")
                                .into(),
                            uncertain: true,
                        })
                    }
                }
            }
            if let Err(error) = &result {
                self.write_failure_notice(
                    error,
                    toast_project,
                    if accept {
                        crate::tr!("Lösung konnte nicht angenommen werden. Details stehen im Log.")
                    } else {
                        crate::tr!(
                            "Intent konnte nicht erneut eingereiht werden. Details stehen im Log."
                        )
                    },
                );
                self.action_errors.push((
                    crate::overview::now_ms(),
                    format!("{}: {}", request.label, error.message),
                ));
            }
        }
        (result, task_notice)
    }
}
