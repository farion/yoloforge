use super::*;

impl App {
    pub(super) fn session_prompt_receipts(
        &mut self,
        id: u64,
        toast_project: Option<ProjectId>,
        mut result: Result<Value, Failure>,
        mut task_notice: Option<String>,
    ) -> (Result<Value, Failure>, Option<String>) {
        if let Some((request, intent, implementation)) = self
            .settings
            .pending
            .iter()
            .find(|r| r.id == id)
            .and_then(|r| {
                completed_prompt_target(r)
                    .map(|(intent, implementation)| (r.clone(), intent, implementation))
            })
        {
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
                    let saved_root = self
                        .settings
                        .session_prompts
                        .iter()
                        .find(|saved| {
                            saved.draft.server == request.server
                                && serde_json::json!(saved.id) == request.body["request_id"]
                        })
                        .and_then(|saved| saved.draft.requested_session);
                    self.settings.session_prompts.retain(|saved| {
                        saved.draft.server != request.server
                            || serde_json::json!(saved.id) != request.body["request_id"]
                    });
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
                                for image in &mut ticket.images {
                                    image.data.clear();
                                }
                                for file in &mut ticket.files {
                                    file.data.clear();
                                }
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
                    self.action_errors
                        .push((crate::overview::now_ms(), error.message.clone()));
                    if self.action_errors.len() > 50 {
                        self.action_errors.remove(0);
                    }
                }
            }
        }
        if let Some(request) = self
            .settings
            .pending
            .iter()
            .find(|r| {
                r.id == id
                    && r.server == self.server
                    && r.path.starts_with("/v1/tasks/")
                    && r.path.ends_with("/discussion")
            })
            .cloned()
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
        if let Some(request) = self
            .settings
            .pending
            .iter()
            .find(|r| {
                r.id == id
                    && r.server == self.server
                    && r.path.starts_with("/v1/commands/")
                    && r.path.ends_with("/steer-prompt")
            })
            .cloned()
        {
            if let Ok(value) = &result {
                if *value == request.body {
                    let target = serde_json::from_value::<SteerSessionPrompt>(request.body)
                        .ok()
                        .map(|r| (r.command_id, r.prompt_request_id));
                    for (_, _, prompt) in self.queued_session_prompts.values_mut() {
                        if prompt.steering == target {
                            prompt.steering = None;
                        }
                    }
                } else {
                    result = Err(Failure {
                        message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(),
                        uncertain: true,
                    });
                }
            }
            if let Err(error) = &result {
                if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                    self.write_failure_notice(error, toast_project,
                                    crate::tr!("Jetzt senden war nicht möglich. Die normale Zustellung bleibt unverändert."));
                    self.action_errors
                        .push((crate::overview::now_ms(), error.message.clone()));
                    if self.action_errors.len() > 50 {
                        self.action_errors.remove(0);
                    }
                }
            }
        }
        if let Some(request) = self
            .settings
            .pending
            .iter()
            .find(|r| {
                r.id == id
                    && r.path.starts_with("/v1/commands/")
                    && r.path.ends_with("/queued-prompt")
            })
            .cloned()
        {
            if let Ok(value) = &result {
                match serde_json::from_value::<QueuedPromptReceipt>(value.clone()) {
                    Ok(receipt)
                        if request.path
                            == format!("/v1/commands/{}/queued-prompt", receipt.root)
                            && request.body["request_id"]
                                == serde_json::json!(receipt.request_id) =>
                    {
                        if request.server == self.server {
                            if let Some(mut prompt) =
                                crate::conversation::SubmittedPrompt::from_request(&request.body)
                            {
                                if !receipt.continuation {
                                    prompt.native_message_id =
                                        Some(queued_prompt_message_id(receipt.request_id));
                                    prompt.steering =
                                        Some((receipt.command_id, receipt.request_id));
                                }
                                self.queued_session_prompts.insert(
                                    (receipt.root, id),
                                    (None, Some(receipt.command_id), prompt),
                                );
                                crate::tab_activity::prompt_accepted(self, receipt.root);
                            }
                        }
                        self.settings.session_prompts.retain(|saved| {
                            saved.draft.server != request.server || saved.id != receipt.request_id
                        });
                    }
                    _ => {
                        result = Err(Failure {
                            message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(),
                            uncertain: true,
                        })
                    }
                }
            }
        }
        if let Some(request) = self
            .settings
            .pending
            .iter()
            .find(|r| {
                r.id == id
                    && r.path.starts_with("/v1/commands/")
                    && (r.path.ends_with("/manual") || r.path.ends_with("/manual-prompt"))
            })
            .cloned()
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
                        if request.server == self.server {
                            if let Some(prompt) =
                                crate::conversation::SubmittedPrompt::from_request(&request.body)
                            {
                                self.queued_session_prompts
                                    .insert((root, id), (None, Some(cmd.id), prompt));
                                crate::tab_activity::prompt_accepted(self, root);
                            }
                        }
                        self.settings.session_prompts.retain(|saved| {
                            saved.draft.server != request.server
                                || serde_json::json!(saved.id) != request.body["request_id"]
                        });
                        if let Some(s) = self
                            .snapshot
                            .as_mut()
                            .filter(|_| request.server == self.server)
                        {
                            let s = std::sync::Arc::make_mut(s);
                            if let Some(spec) = cmd.agent_spec.as_mut() {
                                for image in &mut spec.images {
                                    image.data.clear();
                                }
                                for file in &mut spec.files {
                                    file.data.clear();
                                }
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
                        result = Err(Failure {
                            message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(),
                            uncertain: true,
                        });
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
        id: u64,
        toast_project: Option<ProjectId>,
        mut result: Result<Value, Failure>,
    ) -> Result<Value, Failure> {
        if let Some(request) = self
            .settings
            .pending
            .iter()
            .find(|r| {
                r.id == id && r.path.starts_with("/v1/commands/") && r.path.ends_with("/prompt")
            })
            .cloned()
        {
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
                                for image in &mut ticket.images {
                                    image.data.clear();
                                }
                                for file in &mut ticket.files {
                                    file.data.clear();
                                }
                                self.confirmed_session_prompts
                                    .insert(request_id, ticket.clone());
                            }
                        }
                        self.settings.session_prompts.retain(|saved| {
                            saved.draft.server != request.server
                                || serde_json::json!(saved.id) != request.body["request_id"]
                        });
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
                    _ => {
                        result = Err(Failure {
                            message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(),
                            uncertain: true,
                        })
                    }
                }
            }
        }
        if let Err(error) = &result {
            if let Some(request) = self
                .settings
                .pending
                .iter()
                .find(|r| r.id == id && session_prompt_target(r).is_some())
            {
                self.action_errors.push((
                    crate::overview::now_ms(),
                    format!(
                        "Session-Prompt ({} · {}): {}",
                        request.server, request.path, error.message
                    ),
                ));
                if self.action_errors.len() > 50 {
                    self.action_errors.remove(0);
                }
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
