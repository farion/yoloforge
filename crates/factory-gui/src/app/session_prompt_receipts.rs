use super::*;
use serde::Deserialize;

fn invalid_prompt_receipt() -> Failure {
    Failure {
        message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(),
        uncertain: true,
    }
}

fn clear_attachment_data(images: &mut [PromptImage], files: &mut [PromptFile]) {
    for image in images {
        image.data.clear();
    }
    for file in files {
        file.data.clear();
    }
}

impl App {
    pub(super) fn remove_submitted_prompt(&mut self, request: &PendingWrite) -> Option<CommandId> {
        let mut first_session = None;
        self.settings.session_prompts.retain(|saved| {
            if saved.draft.server != request.server
                || serde_json::json!(saved.id) != request.body["request_id"]
            {
                return true;
            }
            first_session.get_or_insert(saved.draft.requested_session);
            false
        });
        first_session.flatten()
    }

    fn accept_command_prompt(
        &mut self,
        request: &PendingWrite,
        root: CommandId,
        command: CommandId,
        steerable: Option<RequestId>,
    ) {
        if request.server != self.server {
            return;
        }
        if let Some(mut prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body)
        {
            if let Some(id) = steerable {
                prompt.native_message_id = Some(queued_prompt_message_id(id));
                prompt.steering = Some((command, id));
            }
            self.queued_session_prompts
                .insert((root, request.id), (None, Some(command), prompt));
            crate::tab_activity::prompt_accepted(self, root);
        }
    }

    pub(super) fn session_prompt_receipts(
        &mut self,
        pending: Option<&PendingWrite>,
        toast_project: Option<ProjectId>,
        mut result: Result<Value, Failure>,
        mut task_notice: Option<String>,
    ) -> (Result<Value, Failure>, Option<String>) {
        let Some(request) = pending else {
            return (result, task_notice);
        };
        let id = request.id;
        let path = request.path.as_str();
        if let Some((intent, implementation)) = completed_prompt_target(request) {
            if let Ok(value) = &result {
                if let Some(mut ticket) = serde_json::from_value::<Ticket>(value.clone())
                    .ok()
                    .filter(|t| {
                        t.id == intent
                            && if implementation {
                                t.status == TicketState::ImplementationQueued
                            } else {
                                t.status.is_discussion() && !t.status.completed()
                            }
                    })
                {
                    let saved_root = self.remove_submitted_prompt(request);
                    if request.server == self.server {
                        if let Some(tab) = self
                            .tabs
                            .iter_mut()
                            .find(|tab| Some(tab.root) == saved_root)
                        {
                            tab.intent = Some(intent);
                            if implementation {
                                tab.implementation_after = Some(ticket.revision);
                            } else {
                                tab.discussion_after = Some(ticket.revision);
                            }
                            if let Some(prompt) =
                                crate::conversation::SubmittedPrompt::from_request(&request.body)
                            {
                                self.queued_session_prompts.insert(
                                    (tab.root, id),
                                    (Some(intent), ticket.execution_command, prompt),
                                );
                            }
                        }
                        if let Some(snapshot) = &mut self.snapshot {
                            if let Some(current) = std::sync::Arc::make_mut(snapshot)
                                .tickets
                                .iter_mut()
                                .find(|t| t.id == intent && t.revision.0 < ticket.revision.0)
                            {
                                clear_attachment_data(&mut ticket.images, &mut ticket.files);
                                *current = ticket;
                            }
                        }
                        task_notice = Some(
                            if implementation {
                                crate::tr!("Folgeprompt zur Umsetzung eingereiht.")
                            } else {
                                crate::tr!("Diskussionsprompt eingereiht.")
                            }
                            .into(),
                        );
                    }
                } else {
                    result = Err(Failure {
                        message: "Die Factory-Antwort passt nicht zum gesendeten Prompt.".into(),
                        uncertain: true,
                    });
                }
            }
            if let Err(error) = &result {
                if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                    self.write_failure_notice(error, toast_project,
                                    if implementation { crate::tr!("Folgeprompt konnte nicht eingereiht werden. Der Entwurf bleibt erhalten.") }
                                    else { crate::tr!("Diskussionsprompt konnte nicht gesendet werden. Der Entwurf bleibt erhalten.") });
                    self.record_action_error(error.message.clone());
                }
            }
        }
        if request.server == self.server
            && path.starts_with("/v1/tasks/")
            && path.ends_with("/discussion")
        {
            if let Ok(value) = &result {
                let ticket_id = request
                    .path
                    .split('/')
                    .nth(3)
                    .and_then(|id| id.parse::<TicketId>().ok());
                if let Some(ticket) = serde_json::from_value::<Ticket>(value.clone())
                    .ok()
                    .filter(|ticket| Some(ticket.id) == ticket_id)
                {
                    task_notice = match request.body["action"].as_str() {
                        Some("close") => Some(crate::tr!("Diskussion abgeschlossen.").into()),
                        Some("resume") => Some(crate::tr!("Diskussion fortgesetzt.").into()),
                        Some("implement") => Some(crate::tr!("Umsetzung eingereiht.").into()),
                        _ => None,
                    };
                    if let Some(s) = self.snapshot.as_mut() {
                        let s = std::sync::Arc::make_mut(s);
                        if let Some(current) = s
                            .tickets
                            .iter_mut()
                            .find(|t| t.id == ticket.id && t.revision.0 < ticket.revision.0)
                        {
                            if let Some(root) = current
                                .execution_command
                                .and_then(|id| s.commands.iter().find(|c| c.id == id))
                                .map(RunnerCommand::session_root)
                            {
                                if ticket.status.is_discussion() && !ticket.status.completed() {
                                    if !s.manual_sessions.contains(&root) {
                                        s.manual_sessions.push(root);
                                    }
                                } else {
                                    s.manual_sessions.retain(|id| *id != root);
                                }
                            }
                            *current = ticket.clone();
                        }
                    }
                    if let Some(source) = self.discussion_implementation_requests.get(&id).copied()
                    {
                        self.follow_discussion_implementation(source, &ticket);
                    }
                }
            } else if let Err(error) = &result {
                self.write_failure_notice(error, toast_project,
                                crate::tr!("Diskussionsaktion abgelehnt. Prüfe, ob die laufende Antwort abgeschlossen ist."));
            }
        }
        if request.server == self.server
            && path.starts_with("/v1/commands/")
            && path.ends_with("/steer-prompt")
        {
            if let Ok(value) = &result {
                if *value == request.body {
                    let target = SteerSessionPrompt::deserialize(&request.body)
                        .ok()
                        .map(|r| (r.command_id, r.prompt_request_id));
                    for (_, _, prompt) in self.queued_session_prompts.values_mut() {
                        if prompt.steering == target {
                            prompt.steering = None;
                        }
                    }
                } else {
                    result = Err(invalid_prompt_receipt());
                }
            }
            if let Err(error) = &result {
                if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                    self.write_failure_notice(error, toast_project,
                                    crate::tr!("Jetzt senden war nicht möglich. Die normale Zustellung bleibt unverändert."));
                    self.record_action_error(error.message.clone());
                }
            }
        }
        if path.starts_with("/v1/commands/") && path.ends_with("/queued-prompt") {
            if let Ok(value) = &result {
                match serde_json::from_value::<QueuedPromptReceipt>(value.clone()) {
                    Ok(receipt)
                        if request.path
                            == format!("/v1/commands/{}/queued-prompt", receipt.root)
                            && request.body["request_id"]
                                == serde_json::json!(receipt.request_id) =>
                    {
                        self.accept_command_prompt(
                            request,
                            receipt.root,
                            receipt.command_id,
                            (!receipt.continuation).then_some(receipt.request_id),
                        );
                        self.settings.session_prompts.retain(|saved| {
                            saved.draft.server != request.server || saved.id != receipt.request_id
                        });
                    }
                    _ => result = Err(invalid_prompt_receipt()),
                }
            }
        }
        if path.starts_with("/v1/commands/")
            && (path.ends_with("/manual") || path.ends_with("/manual-prompt"))
        {
            let is_prompt = request.path.ends_with("/manual-prompt");
            let root = request
                .path
                .split('/')
                .nth(3)
                .and_then(|part| part.parse::<CommandId>().ok());
            if let (Ok(value), Some(root)) = (&result, root) {
                if is_prompt {
                    if let Some(ManualPromptReceipt {
                        command: mut cmd,
                        waiting_for_previous,
                    }) = serde_json::from_value::<ManualPromptReceipt>(value.clone())
                        .ok()
                        .filter(|receipt| {
                            receipt.command.session_root() == root
                                && receipt
                                    .command
                                    .agent_spec
                                    .as_ref()
                                    .is_some_and(|s| s.manual_turn)
                        })
                    {
                        self.accept_command_prompt(request, root, cmd.id, None);
                        self.remove_submitted_prompt(request);
                        if let Some(s) = self
                            .snapshot
                            .as_mut()
                            .filter(|_| request.server == self.server)
                        {
                            let s = std::sync::Arc::make_mut(s);
                            if let Some(spec) = cmd.agent_spec.as_mut() {
                                clear_attachment_data(&mut spec.images, &mut spec.files);
                            }
                            if let Some(previous) = cmd
                                .agent_spec
                                .as_ref()
                                .and_then(|spec| spec.continuation.as_ref())
                            {
                                // Don't override a snapshot that already includes a later handoff.
                                if s.tickets.iter().any(|t| {
                                    t.execution_command == Some(previous.previous_command_id)
                                        && !matches!(
                                            t.status.lifecycle(),
                                            TicketState::Done | TicketState::Cancelled
                                        )
                                }) && !s.manual_sessions.contains(&root)
                                    && !s.commands.iter().any(|c| c.id == cmd.id)
                                {
                                    if cmd.agent_spec.as_ref().is_some_and(|spec| spec.discussion) {
                                        s.manual_sessions.push(root);
                                    }
                                    s.session_closures
                                        .retain(|closure| closure.root_command_id != root);
                                }
                            }
                            if !s
                                .commands
                                .iter()
                                .chain(&s.deferred_manual_turns)
                                .any(|current| current.id == cmd.id)
                            {
                                if waiting_for_previous {
                                    s.deferred_manual_turns.push(cmd);
                                } else {
                                    s.commands.push(cmd);
                                }
                            }
                        }
                    } else {
                        result = Err(invalid_prompt_receipt());
                    }
                } else if let (Some(manual), Some(s)) = (
                    value.as_bool(),
                    self.snapshot
                        .as_mut()
                        .filter(|_| request.server == self.server),
                ) {
                    let sessions = &mut std::sync::Arc::make_mut(s).manual_sessions;
                    sessions.retain(|session| *session != root);
                    if manual {
                        sessions.push(root);
                    }
                }
            }
            if let Err(error) = &result {
                if !is_prompt {
                    self.write_failure_notice(
                        error,
                        toast_project,
                        crate::tr!("Die Session-Steuerung konnte nicht gewechselt werden."),
                    );
                    self.action_errors
                        .push((crate::overview::now_ms(), error.message.clone()));
                }
            }
        }
        (result, task_notice)
    }
    pub(super) fn apply_session_prompt_receipt(
        &mut self,
        pending: Option<&PendingWrite>,
        toast_project: Option<ProjectId>,
        mut result: Result<Value, Failure>,
    ) -> Result<Value, Failure> {
        let Some(request) = pending else {
            return result;
        };
        let id = request.id;
        if request.path.starts_with("/v1/commands/") && request.path.ends_with("/prompt") {
            if let Ok(value) = &result {
                match serde_json::from_value::<Ticket>(value.clone()) {
                    Ok(mut ticket)
                        if ticket.requested_session.is_some_and(|root| {
                            request.path == format!("/v1/commands/{root}/prompt")
                        }) =>
                    {
                        if request.server == self.server
                            && !self.snapshot.as_ref().is_some_and(|s| {
                                s.tickets.iter().any(|current| {
                                    current.id == ticket.id
                                        && current.session_prompt_request.is_some()
                                })
                            })
                        {
                            if let Ok(request_id) =
                                serde_json::from_value(request.body["request_id"].clone())
                            {
                                clear_attachment_data(&mut ticket.images, &mut ticket.files);
                                self.confirmed_session_prompts
                                    .insert(request_id, ticket.clone());
                            }
                        }
                        self.remove_submitted_prompt(request);
                        if request.server == self.server {
                            let root = ticket.requested_session.unwrap();
                            if let Some(prompt) =
                                crate::conversation::SubmittedPrompt::from_request(&request.body)
                            {
                                self.queued_session_prompts.insert(
                                    (root, id),
                                    (Some(ticket.id), ticket.execution_command, prompt),
                                );
                            }
                            if let Some(tab) = self
                                .tabs
                                .iter_mut()
                                .find(|tab| Some(tab.root) == ticket.requested_session)
                            {
                                tab.archive_refresh.extend(tab.initialized.iter().copied());
                            }
                        }
                    }
                    _ => result = Err(invalid_prompt_receipt()),
                }
            }
        }
        if let Err(error) = &result {
            if session_prompt_target(request).is_some() {
                self.record_action_error(format!(
                    "Session-Prompt ({} · {}): {}",
                    request.server, request.path, error.message
                ));
                if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                    self.write_failure_notice(
                        error,
                        toast_project,
                        crate::tr!("Session-Prompt nicht gesendet: {}", error.message),
                    );
                }
            }
        }
        result
    }
}
