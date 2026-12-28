use super::*;

impl App {
    pub(super) fn receive_request(&mut self, id: u64, result: Result<Value, Failure>) {
                    if crate::project_agents::response(self, id, &result) { return; }
                    if crate::releases::response(self, id, &result) { return; }
                    if result.is_ok() && self.settings.pending.iter().any(|r| r.id == id && r.server == self.server
                        && r.path.starts_with("/v1/projects/") && (r.path.ends_with("/agents/engineer/cleanup") || r.path.ends_with("/agents/engineer/reset"))) {
                        crate::releases::refresh_engineer_timeline(self);
                        crate::project_agents::refresh_sessions_after_cleanup(self);
                    }
                    if result.is_ok() && self.settings.pending.iter().any(|r| r.id == id && r.server == self.server
                        && r.path.starts_with("/v1/projects/") && r.path.ends_with("/agents/merger/cleanup")) {
                        crate::project_merger_view::refresh_after_cleanup(self);
                        crate::project_agents::refresh_sessions_after_cleanup(self);
                    }
                    if result.is_ok() && self.settings.pending.iter().any(|r| r.id==id && r.server==self.server
                        && matches!(r.path.as_str(),"/v1/notifications/read"|"/v1/notifications/read-all")) {
                        self.backend.invalidate_notification_reads();
                        self.unread_notifications_loading=false;
                    }
                    self.apply_read_all_receipt(id, &result);
let toast_project = self.settings.pending.iter().find(|r| r.id == id && r.server == self.server)
                        .and_then(|r| self.request_project(r));
                    let toast_logo = self.toast_logo(toast_project);
                    // Cleanup and Escape interrupts have no form consuming their
                    // responses. Surface rejections before removing the durable write.
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id && r.server == self.server
                        && r.method == "POST" && (
                            r.path.starts_with("/v1/commands/") && r.path.ends_with("/interrupt")
                            || r.path.starts_with("/v1/projects/") && r.path.contains("/agents/")
                                && (r.path.ends_with("/cleanup") || r.path.ends_with("/engineer/reset")))) {
                        if let Err(error) = &result {
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            self.write_failure_notice(error, toast_project, error.message.clone());
                        }
                    }
                    self.next_events_poll = Instant::now();
                    self.in_flight.remove(&id);
                    let mut result = result;
                    if let Some(request)=self.settings.pending.iter().find(|r|r.id==id && r.server==self.server
                        && r.path.starts_with("/v1/tasks/") && r.path.ends_with("/inputs")) {
                        if let Ok(value)=&result {
                            let receipt=serde_json::from_value::<factory_protocol::intent_history::InputReceipt>(value.clone()).ok()
                                .filter(|r|request.path==format!("/v1/tasks/{}/inputs",r.ticket_id)
                                    && request.body["request_id"]==serde_json::json!(r.request_id));
                            if let Some(receipt)=receipt {
                                for tab in self.tabs.iter_mut().filter(|t|t.intent==Some(receipt.ticket_id)) {
                                    tab.intent_history.inputs.entry(receipt.sequence).or_insert(factory_protocol::intent_history::Input {
                                        sequence:receipt.sequence,request_id:receipt.request_id,command_id:None,
                                        accepted_unix_ms:receipt.accepted_unix_ms,delivered_unix_ms:None,processed_unix_ms:None,
                                        prompt:request.body["prompt"].as_str().unwrap_or_default().into(),
                                        images:serde_json::from_value(request.body["images"].clone()).unwrap_or_default(),
                                        attachments:request.body["files"].as_array().into_iter().flatten()
                                            .filter_map(|v|v["name"].as_str().map(str::to_owned)).collect(),
                                    });
                                }
                            } else {
                                result=Err(Failure {message:crate::tr!("Die Factory-Antwort passt nicht zum gesendeten Prompt.").into(),uncertain:true});
                            }
                        }
                    }
                    let mut retry_draft_admission = None;
                    if let Some(local) = self.settings.pending.iter().find(|r| r.id == id && r.server == self.server
                        && matches!(r.method.as_str(), "LOCAL_SSH_SAVE" | "RUNNER_HELPER")) {
                        if let Err(error) = &result {
                            let next = if local.method == "LOCAL_SSH_SAVE" {
                                crate::tr!("Öffne das SSH-Profil des Runners erneut und vergleiche die gespeicherte Konfiguration mit deinem Entwurf.")
                            } else if local.body["operation"] == "readiness" {
                                crate::tr!("Prüfe die Verbindung zum gewählten Runner und öffne die Bereitschaftsprüfung erneut.")
                            } else { crate::operations::helper_next_step(&local.body) };
                            self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            self.notice_error(next);
                        }
                    }
                    if self.settings.pending.iter().any(|r| r.id == id && r.server == self.server
                        && crate::backend::oauth_completion_path(&r.method, &r.path)) {
                        crate::model_settings::observe_completion(self, id, &result);
                    }
                    crate::releases::write_response(self, id, &mut result);
                    crate::project_sync_view::write_response(self, id, toast_project, &result);
                    self.apply_created_project(id, &result);
                    self.apply_notification_receipt(id, &result);
if let Some(request) = self
                        .settings
                        .pending
                        .iter()
                        .find(|r| {
                            r.id == id
                                && r.path.starts_with("/v1/tasks/")
                                && r.path.ends_with("/edit")
                        })
                        .cloned()
                    {
                        if let Ok(value) = &result {
                            let token = request
                                .body
                                .get("edit_token")
                                .filter(|v| !v.is_null())
                                .or_else(|| request.body.get("request_id"))
                                .and_then(|v| serde_json::from_value::<RequestId>(v.clone()).ok());
                            match serde_json::from_value::<TaskEdit>(value.clone()) {
                                Ok(edit) if (edit.ticket.status == TicketState::Draft) != request.body["keep_queued"].as_bool().unwrap_or(false) && request.path==format!("/v1/tasks/{}/edit",edit.ticket.id) && token==Some(edit.edit_token)=>self.accept_task_edit(id,edit),
                                _=>result=Err(Failure {message:crate::tr!("Reservierung nicht eindeutig bestätigt. Bitte dieselbe gespeicherte Anfrage abgleichen; keinen neuen Bearbeitungsversuch erzeugen.").into(),uncertain:true}),
                            }
                        }
                        if let Err(error) = &result {
                            let enqueue = match self.dialog {
                                Some(Dialog::TaskEditing { id: ticket, request: pending, enqueue: true, .. })
                                    if pending == id => Some(ticket),
                                _ => None,
                            };
                            if let (Some(ticket), Some(expected)) = (enqueue, request.body["expected_revision"].as_u64()) {
                                if !error.uncertain && self.online && request.server == self.server
                                    && self.snapshot.as_ref().is_some_and(|s| s.tickets.iter().any(|t|
                                        t.id == ticket && t.status == TicketState::Draft && t.revision.0 > expected))
                                {
                                    retry_draft_admission = Some(ticket);
                                }
                            }
                            if retry_draft_admission.is_none() {
                                self.write_failure_notice(error, toast_project, if enqueue.is_some() {
                                    crate::tr!("Intent konnte nicht eingereiht werden. Warte auf die Aktualisierung der Entwurfsliste und klicke erneut auf „Einreihen“.")
                                } else {
                                    crate::tr!("Intent konnte nicht zum Bearbeiten geöffnet werden. Details stehen im Log.")
                                });
                            }
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.server == self.server && r.path.starts_with("/v1/projects/")
                        && r.path.ends_with("/pause"))
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Project>(value.clone()) {
                                Ok(project) if request.path == format!("/v1/projects/{}/pause", project.id)
                                    && request.body["paused"].as_bool() == Some(project.paused) =>
                                {
                                    let paused = project.paused;
                                    if let Some(snapshot) = &mut self.snapshot {
                                        if let Some(current) = std::sync::Arc::make_mut(snapshot).projects.iter_mut()
                                            .find(|p| p.id == project.id && p.revision.0 < project.revision.0)
                                        {
                                            *current = project;
                                        }
                                    }
                                     self.project_notice(ToastKind::Success, toast_project, if paused { crate::tr!("Projekt pausiert.") } else { crate::tr!("Projekt fortgesetzt.") });
                                }
                                _ => result = Err(Failure { message: crate::tr!("Projektpause nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                        if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project, error.message.clone());
                        }
                    }
                    let mut task_notice = None;
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id && r.method == "POST"
                        && r.path.starts_with("/v1/tasks/") && r.path.ends_with("/return-to-draft")).cloned()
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
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.method == "POST" && r.path.starts_with("/v1/tasks/") && r.path.ends_with("/action")).cloned()
                    {
                        if let Ok(value) = &result {
                            let receipt = serde_json::from_value::<RunIntentAction>(request.body.clone()).ok()
                                .zip(serde_json::from_value::<Ticket>(value.clone()).ok())
                                .filter(|(action, ticket)| request.path == format!("/v1/tasks/{}/action", ticket.id)
                                    && ticket.revision.0 > action.expected_revision.0
                                    && (action.action != IntentAction::Accept || ticket.status == TicketState::Accepted));
                            if let Some((action, ticket)) = receipt {
                                if let Some(snapshot) = self.snapshot.as_mut().filter(|_| request.server == self.server) {
                                    if let Some(current) = std::sync::Arc::make_mut(snapshot).tickets.iter_mut()
                                        .find(|t| t.id == ticket.id && t.revision.0 < ticket.revision.0)
                                    { *current = ticket; }
                                }
                                task_notice = Some(match action.action {
                                    IntentAction::Requeue => crate::tr!("Intent erneut eingereiht."),
                                    IntentAction::Implement => crate::tr!("Implementierung eingereiht."),
                                    IntentAction::Validate => crate::tr!("Validierung eingereiht."),
                                    IntentAction::Merge => crate::tr!("Merge-Auftrag eingereiht."),
                                    IntentAction::Accept => crate::tr!("Intent abgenommen."),
                                }.into());
                            } else {
                                result = Err(Failure { message: "Unexpected intent action receipt".into(), uncertain: true });
                            }
                        }
                        if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Aktion konnte nicht eingereiht werden. Öffne das Menü erneut. Details stehen im Log."));
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.method == "POST" && r.path.starts_with("/v1/tasks/")
                        && (r.path.ends_with("/retry") || r.path.ends_with("/accept-solution"))).cloned()
                    {
                        let accept = request.path.ends_with("/accept-solution");
                        let action = if accept { "accept-solution" } else { "retry" };
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Ticket>(value.clone()) {
                                Ok(ticket) if request.path == format!("/v1/tasks/{}/{action}", ticket.id)
                                    && ((ticket.execution_command.is_some()
                                        && serde_json::to_value(ticket.execution_command).ok().as_ref() != Some(&request.body["previous_command"]))
                                        || (ticket.status != TicketState::Draft && ticket.execution_command.is_none()
                                            && ticket.requested_session.is_none()
                                            && matches!(ticket.status.lifecycle(), TicketState::Backlog | TicketState::Ready))
                                         || (accept && ticket.status == TicketState::IntegrationCheckoutResume
                                            && serde_json::to_value(ticket.execution_command).ok().as_ref() == Some(&request.body["previous_command"]))) =>
                                {
                                    if request.server == self.server {
                                        let intent = ticket.id;
                                        if let Some(snapshot) = &mut self.snapshot {
                                            if let Some(current) = std::sync::Arc::make_mut(snapshot).tickets.iter_mut()
                                                .find(|t| t.id == intent && t.revision.0 <= ticket.revision.0)
                                            { *current = ticket; }
                                        }
                                        if !accept && self.active_tab.checked_sub(1).and_then(|index| self.tabs.get(index))
                                            .is_some_and(|tab| tab.intent == Some(intent))
                                        {
                                            self.select_intent_tab(intent, None);
                                        }
                                    }
                                    task_notice = Some(if accept { crate::tr!("Lösung angenommen.") } else { crate::tr!("Intent erneut eingereiht.") }.into());
                                }
                                _ => result = Err(Failure { message: crate::tr!("Erneutes Einreihen nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                        if let Err(error) = &result {
                             self.write_failure_notice(error, toast_project, if accept {
                                 crate::tr!("Lösung konnte nicht angenommen werden. Details stehen im Log.")
                             } else { crate::tr!("Intent konnte nicht erneut eingereiht werden. Details stehen im Log.") });
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|request| request.id == id
                        && request.method == "DELETE"
                        && request.path.strip_prefix("/v1/projects/").is_some_and(|id| id.parse::<ProjectId>().is_ok())).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Project>(value.clone()) {
                                Ok(project) if project.deleted && request.path == format!("/v1/projects/{}", project.id) => {
                                    if request.server == self.server {
                                        if let Some(snapshot) = &mut self.snapshot {
                                            std::sync::Arc::make_mut(snapshot).projects.retain(|current| current.id != project.id);
                                        }
                                        if self.settings.project == Some(project.id) {
                                            self.set_project(None);
                                        }
                                    }
                                    task_notice = Some(crate::tr!("Projekt gelöscht.").into());
                                }
                                _ => result = Err(Failure {
                                    message: crate::tr!("Löschen des Projekts nicht eindeutig bestätigt.").into(),
                                    uncertain: true,
                                }),
                            }
                        }
                        if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Projekt konnte nicht gelöscht werden. Bitte den aktuellen Projektstand prüfen."));
                            self.action_errors.push((crate::overview::now_ms(), format!("{}: {}", request.label, error.message)));
                        }
                    }
                    self.apply_session_model_receipt(id, &result);
                    let offline_task = self.settings.offline_tasks.iter().find(|t| t.sync_request == Some(id)).cloned();
                    if let (Some(task), Ok(value)) = (&offline_task, &result) {
                        let confirmed = serde_json::from_value::<Ticket>(value.clone()).ok().is_some_and(|ticket|
                            ticket.status == TicketState::Draft && ticket.project_id == task.draft.project
                                && ticket.prompt.as_deref() == Some(task.draft.prompt.as_str())
                                && ticket.images == task.draft.images && ticket.files == task.draft.files);
                        if !confirmed {
                            result = Err(Failure { message: crate::tr!("Offline-Übertragung nicht eindeutig als Server-Entwurf bestätigt.").into(), uncertain: true });
                        }
                    }
                    if let Some((request, intent, implementation)) = self.settings.pending.iter().find(|r| r.id == id)
                        .and_then(|r| completed_prompt_target(r).map(|(intent, implementation)| (r.clone(), intent, implementation)))
                    {
                        if let Ok(value) = &result {
                            if let Some(mut ticket) = serde_json::from_value::<Ticket>(value.clone()).ok()
                                 .filter(|t| t.id == intent && if implementation { t.status == TicketState::ImplementationQueued }
                                     else { t.status.is_discussion() && !t.status.completed() })
                            {
                                let saved_root = self.settings.session_prompts.iter().find(|saved|
                                    saved.draft.server == request.server && serde_json::json!(saved.id) == request.body["request_id"])
                                    .and_then(|saved| saved.draft.requested_session);
                                self.settings.session_prompts.retain(|saved| saved.draft.server != request.server
                                    || serde_json::json!(saved.id) != request.body["request_id"]);
                                if request.server == self.server {
                                    if let Some(tab) = self.tabs.iter_mut().find(|tab| Some(tab.root) == saved_root) {
                                        tab.intent = Some(intent);
                                        if implementation { tab.implementation_after = Some(ticket.revision); }
                                        else { tab.discussion_after = Some(ticket.revision); }
                                        if let Some(prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                            self.queued_session_prompts.insert((tab.root, id), (Some(intent), ticket.execution_command, prompt));
                                        }
                                    }
                                    if let Some(snapshot) = &mut self.snapshot {
                                        if let Some(current) = std::sync::Arc::make_mut(snapshot).tickets.iter_mut()
                                            .find(|t| t.id == intent && t.revision.0 < ticket.revision.0)
                                        {
                                            for image in &mut ticket.images { image.data.clear(); }
                                            for file in &mut ticket.files { file.data.clear(); }
                                            *current = ticket;
                                        }
                                    }
                                    task_notice = Some(if implementation { crate::tr!("Folgeprompt zur Umsetzung eingereiht.") }
                                        else { crate::tr!("Diskussionsprompt eingereiht.") }.into());
                                }
                            } else {
                                 result = Err(Failure { message: "Die Factory-Antwort passt nicht zum gesendeten Prompt.".into(), uncertain: true });
                            }
                        }
                        if let Err(error) = &result {
                            if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                                self.write_failure_notice(error, toast_project,
                                    if implementation { crate::tr!("Folgeprompt konnte nicht eingereiht werden. Der Entwurf bleibt erhalten.") }
                                    else { crate::tr!("Diskussionsprompt konnte nicht gesendet werden. Der Entwurf bleibt erhalten.") });
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                                if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            }
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.server == self.server && r.path.starts_with("/v1/tasks/")
                        && r.path.ends_with("/discussion")).cloned()
                    {
                        if let Ok(value) = &result {
                            let ticket_id = request.path.split('/').nth(3).and_then(|id| id.parse::<TicketId>().ok());
                            if let Some(ticket) = serde_json::from_value::<Ticket>(value.clone()).ok()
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
                                    if let Some(current) = s.tickets.iter_mut().find(|t| t.id == ticket.id && t.revision.0 < ticket.revision.0) {
                                        if let Some(root) = current.execution_command.and_then(|id| s.commands.iter().find(|c| c.id == id))
                                            .map(RunnerCommand::session_root)
                                        {
                                             if ticket.status.is_discussion() && !ticket.status.completed() {
                                                if !s.manual_sessions.contains(&root) { s.manual_sessions.push(root); }
                                            } else {
                                                s.manual_sessions.retain(|id| *id != root);
                                            }
                                        }
                                        *current = ticket.clone();
                                    }
                                }
                                if let Some(source) = self.discussion_implementation_requests.get(&id).copied() {
                                    self.follow_discussion_implementation(source, &ticket);
                                }
                            }
                        } else if let Err(error) = &result {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Diskussionsaktion abgelehnt. Prüfe, ob die laufende Antwort abgeschlossen ist."));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.server == self.server && r.path.starts_with("/v1/commands/") && r.path.ends_with("/steer-prompt")).cloned()
                    {
                        if let Ok(value) = &result {
                            if *value == request.body {
                                let target = serde_json::from_value::<SteerSessionPrompt>(request.body).ok()
                                    .map(|r| (r.command_id, r.prompt_request_id));
                                for (_, _, prompt) in self.queued_session_prompts.values_mut() {
                                    if prompt.steering == target { prompt.steering = None; }
                                }
                            } else {
                                result = Err(Failure { message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(), uncertain: true });
                            }
                        }
                        if let Err(error) = &result {
                            if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Jetzt senden war nicht möglich. Die normale Zustellung bleibt unverändert."));
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                                if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            }
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.path.starts_with("/v1/commands/") && r.path.ends_with("/queued-prompt")).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<QueuedPromptReceipt>(value.clone()) {
                                Ok(receipt) if request.path == format!("/v1/commands/{}/queued-prompt", receipt.root)
                                    && request.body["request_id"] == serde_json::json!(receipt.request_id) => {
                                    if request.server == self.server {
                                        if let Some(mut prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                             if !receipt.continuation {
                                                 prompt.native_message_id = Some(queued_prompt_message_id(receipt.request_id));
                                                 prompt.steering = Some((receipt.command_id, receipt.request_id));
                                             }
                                             self.queued_session_prompts.insert((receipt.root, id), (None, Some(receipt.command_id), prompt));
                                             crate::tab_activity::prompt_accepted(self,receipt.root);
                                        }
                                    }
                                    self.settings.session_prompts.retain(|saved| saved.draft.server != request.server || saved.id != receipt.request_id);
                                }
                                _ => result = Err(Failure { message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id
                        && r.path.starts_with("/v1/commands/")
                        && (r.path.ends_with("/manual") || r.path.ends_with("/manual-prompt"))).cloned()
                    {
                        let is_prompt = request.path.ends_with("/manual-prompt");
                        let root = request.path.split('/').nth(3).and_then(|part| part.parse::<CommandId>().ok());
                        if let (Ok(value), Some(root)) = (&result, root) {
                            if is_prompt {
                                if let Some(ManualPromptReceipt { command: mut cmd, waiting_for_previous }) =
                                    serde_json::from_value::<ManualPromptReceipt>(value.clone()).ok()
                                    .filter(|receipt| receipt.command.session_root() == root
                                        && receipt.command.agent_spec.as_ref().is_some_and(|s| s.manual_turn))
                                {
                                    if request.server == self.server {
                                        if let Some(prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                             self.queued_session_prompts.insert((root, id), (None, Some(cmd.id), prompt));
                                             crate::tab_activity::prompt_accepted(self,root);
                                        }
                                    }
                                    self.settings.session_prompts.retain(|saved| saved.draft.server != request.server
                                        || serde_json::json!(saved.id) != request.body["request_id"]);
                                    if let Some(s) = self.snapshot.as_mut().filter(|_| request.server == self.server) {
                                        let s = std::sync::Arc::make_mut(s);
                                        if let Some(spec) = cmd.agent_spec.as_mut() {
                                            for image in &mut spec.images { image.data.clear(); }
                                            for file in &mut spec.files { file.data.clear(); }
                                        }
                                        if let Some(previous) = cmd.agent_spec.as_ref().and_then(|spec| spec.continuation.as_ref()) {
                                            // Don't override a snapshot that already includes a later handoff.
                                            if s.tickets.iter().any(|t| t.execution_command == Some(previous.previous_command_id)
                                                && !matches!(t.status.lifecycle(), TicketState::Done | TicketState::Cancelled))
                                                && !s.manual_sessions.contains(&root) && !s.commands.iter().any(|c| c.id == cmd.id)
                                            {
                                                if cmd.agent_spec.as_ref().is_some_and(|spec|spec.discussion) {
                                                    s.manual_sessions.push(root);
                                                }
                                                s.session_closures.retain(|closure| closure.root_command_id != root);
                                            }
                                        }
                                        if !s.commands.iter().chain(&s.deferred_manual_turns).any(|current| current.id == cmd.id) {
                                            if waiting_for_previous { s.deferred_manual_turns.push(cmd); }
                                            else { s.commands.push(cmd); }
                                        }
                                    }
                                } else {
                                    result = Err(Failure { message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(), uncertain: true });
                                }
                            } else if let (Some(manual), Some(s)) = (value.as_bool(),
                                self.snapshot.as_mut().filter(|_| request.server == self.server))
                            {
                                let sessions = &mut std::sync::Arc::make_mut(s).manual_sessions;
                                sessions.retain(|session| *session != root);
                                if manual { sessions.push(root); }
                            }
                        }
                        if let Err(error) = &result {
                            if !is_prompt {
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Die Session-Steuerung konnte nicht gewechselt werden."));
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            }
                        }
                    }
                    if let Some((project, desktop)) = self.settings.pending.iter()
                        .find(|r| r.id == id && r.server == self.server)
                        .and_then(|r| crate::project_sync_view::local_target_removal(&r.method, &r.path))
                        .filter(|_| result.is_ok())
                    {
                        crate::project_sync_view::target_removed(self, project, desktop);
                        task_notice = Some(crate::tr!("Registrierung entfernt. Dateien bleiben erhalten.").into());
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id &&
                        r.path.starts_with("/v1/devices/") && r.path.ends_with("/revoke")).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Device>(value.clone()) {
                                Ok(device) if device.revoked && request.path == format!("/v1/devices/{}/revoke", device.id) => {
                                    for cached in self.responses.values_mut() {
                                        if let Ok(serde_json::Value::Array(entries)) = cached {
                                            for entry in entries {
                                                if entry["id"] == serde_json::json!(device.id) && entry.get("revoked").is_some() {
                                                    *entry = serde_json::json!(device);
                                                }
                                            }
                                        }
                                    }
                                    task_notice = Some(crate::tr!("Gerätezugang widerrufen.").into());
                                }
                                _ => result = Err(Failure { message: crate::tr!("Gerätewiderruf nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                        if let Err(error) = &result {
                            if !error.uncertain { self.notice_error(crate::tr!("Widerruf abgelehnt. Prüfe deinen Admin-Zugang.")); }
                            self.action_errors.push((crate::overview::now_ms(), crate::tr!("Gerätezugang: {}", error.message)));
                        }
                    }
                     // A follow-up submission returns an Intent receipt, not a Chat.
                     if let Some(request) = self.settings.pending.iter().find(|r| r.id == id &&
                         (r.path == "/v1/directs" || r.path.starts_with("/v1/directs/") && !r.path.contains("/finish/intent/"))).cloned()
                    {
                        match &result {
                            Ok(value) if request.method == "DELETE"
                                && !(request.body["only_if_empty"] == true
                                    && serde_json::from_value::<directs::Direct>(value.clone())
                                        .is_ok_and(|direct| !direct.is_unused())) => {
                                if request.server == self.server {
                                    if let Ok(direct) = serde_json::from_value::<CommandId>(value["id"].clone()) {
                                        // Deletion also ends navigation ownership of an unused chat.
                                        // Otherwise the next frame tries to discard the removed row again.
                                        if self.last_chat.as_ref().is_some_and(|(server, previous, _)|
                                            *server == request.server && previous.id == direct) {
                                            self.last_chat = None;
                                        }
                                        if let Some(s) = &mut self.snapshot {
                                            std::sync::Arc::make_mut(s).directs.retain(|d| d.id != direct);
                                        }
                                        if let Some(index) = self.tabs.iter().position(|tab| tab.direct_id == Some(direct)) {
                                            self.tabs.remove(index);
                                            if self.active_tab == index + 1 { self.active_tab = 0; }
                                            else if self.active_tab > index + 1 { self.active_tab -= 1; }
                                        }
                                        self.session_prompts.remove(&direct);
                                    }
                                }
                            }
                            Ok(_) if request.server != self.server && request.path.ends_with("/archive") => {}
                            Ok(value) => {
                                if let Ok(direct) = serde_json::from_value::<directs::Direct>(value.clone()) {
                                    if request.path == "/v1/directs" {
                                        crate::directs::seed_created_chat(self, id, &request.server, &direct);
                                    }
                                    if let Some(s) = &mut self.snapshot {
                                        let directs = &mut std::sync::Arc::make_mut(s).directs;
                                        directs.retain(|previous| previous.id != direct.id);
                                        directs.insert(0, direct.clone());
                                    }
                                      if request.path == "/v1/directs" && request.server == self.server {
                                          let open = self.chat_creation.take().is_some_and(|(request_id, tab, page)|
                                              request_id == id && tab == self.active_tab && page == self.page()
                                                  && self.settings.project == Some(direct.project_id));
                                          if open {
                                              if self.page() == Page::Sessions { self.sessions_closed = false; }
                                              self.open_direct(&direct);
                                          } else if request.server == self.server {
                                              crate::directs::discard_unused_chat(self, &direct);
                                          }
                                     } else if request.path == format!("/v1/directs/{}/archive", direct.id)
                                         && direct.state == directs::DirectState::Archived {
                                         task_notice = Some(crate::tr!("Chat archiviert.").into());
                                     } else if request.path.ends_with("/prompt") {
                                        if request.server == self.server {
                                             if let Some(prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                                 // A durable receipt may still point at an earlier turn.
                                                 let execution = self.snapshot.as_ref().filter(|s|
                                                     crate::directs::durable_prompt_queue(s, &direct))
                                                     .and_then(|_| serde_json::from_value(request.body["request_id"].clone()).ok())
                                                     .map(directs::prompt_command_id)
                                                     .or_else(|| direct.root_command_id.and(direct.current_command_id));
                                                 if execution.is_none() {
                                                     self.queued_session_prompts.retain(|(session, _), (_, command, _)|
                                                         *session != direct.id || command.is_some());
                                                 }
                                                  self.queued_session_prompts.insert((direct.id, id), (None, execution, prompt));
                                                  crate::tab_activity::prompt_accepted(self,direct.id);
                                             }
                                        }
                                        self.settings.session_prompts.retain(|saved|
                                            saved.draft.server != request.server || serde_json::json!(saved.id) != request.body["request_id"]);
                                    }
                                }
                            }
                            Err(error) if session_prompt_target(&request).is_none() => {
                                self.write_failure_notice(error, toast_project, error.message.clone());
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            }
                            Err(_) => {}
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id &&
                        r.path.starts_with("/v1/commands/") && r.path.ends_with("/prompt")).cloned()
                    {
                        if let Ok(value) = &result {
                            match serde_json::from_value::<Ticket>(value.clone()) {
                                 Ok(mut ticket) if ticket.requested_session.is_some_and(|root|
                                     request.path == format!("/v1/commands/{root}/prompt")) => {
                                     if request.server == self.server && !self.snapshot.as_ref().is_some_and(|s|
                                         s.tickets.iter().any(|current| current.id == ticket.id && current.session_prompt_request.is_some())) {
                                         if let Ok(request_id) = serde_json::from_value(request.body["request_id"].clone()) {
                                             for image in &mut ticket.images { image.data.clear(); }
                                             for file in &mut ticket.files { file.data.clear(); }
                                             self.confirmed_session_prompts.insert(request_id, ticket.clone());
                                         }
                                     }
                                    self.settings.session_prompts.retain(|saved|
                                        saved.draft.server != request.server || serde_json::json!(saved.id) != request.body["request_id"]);
                                    if request.server == self.server {
                                        let root = ticket.requested_session.unwrap();
                                        if let Some(prompt) = crate::conversation::SubmittedPrompt::from_request(&request.body) {
                                            self.queued_session_prompts.insert((root, id), (Some(ticket.id), ticket.execution_command, prompt));
                                        }
                                        if let Some(tab) = self.tabs.iter_mut().find(|tab| Some(tab.root) == ticket.requested_session) {
                                            tab.archive_refresh.extend(tab.initialized.iter().copied());
                                        }
                                    }
                                }
                                _ => result = Err(Failure { message: crate::tr!("Session-Prompt nicht eindeutig bestätigt.").into(), uncertain: true }),
                            }
                        }
                    }
                    if let Err(error) = &result {
                        if let Some(request) = self.settings.pending.iter().find(|r| r.id == id && session_prompt_target(r).is_some()) {
                            self.action_errors.push((crate::overview::now_ms(), format!("Session-Prompt ({} · {}): {}", request.server, request.path, error.message)));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            if !error.uncertain || !self.delivery_retry_after.contains_key(&id) {
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Session-Prompt nicht gesendet: {}", error.message));
                            }
                        }
                    }
                    if let Some(ticket_id) = self.settings.pending.iter().find(|r| r.id == id && r.method == "DELETE" && r.server == self.server)
                        .and_then(|r| r.path.strip_prefix("/v1/tasks/"))
                        .and_then(|raw| raw.strip_suffix("/intent").or_else(|| raw.strip_suffix("/inactive")).unwrap_or(raw).parse::<TicketId>().ok())
                    {
                        if result.as_ref().is_ok_and(|value|
                            value["id"] == serde_json::json!(ticket_id) && value["status"] == "cancelled")
                        {
                            self.confirmed_intent_deletions.insert(ticket_id);
                            self.intent_archive.remove(ticket_id);
                            self.task_payloads.remove(&ticket_id);
                            if let Some(snapshot) = &mut self.snapshot {
                                std::sync::Arc::make_mut(snapshot).tickets.retain(|t| t.id != ticket_id);
                            }
                            self.notice(crate::tr!("Intent gelöscht."));
                        } else {
                            if result.is_ok() {
                                result = Err(Failure { message: "Unexpected delete receipt".into(), uncertain: true });
                            }
                            if let Err(error) = &result {
                                self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                                if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Der Intent konnte nicht gelöscht werden."));
                            }
                        }
                    }
                    let project_update = self.settings.pending.iter().any(|r| r.id == id
                        && crate::dialogs::is_project_update(&r.method, &r.path));
                    if let Err(error) = &result {
                        if self.settings.pending.iter().any(|r| r.id == id
                            && r.method == "POST" && r.path.starts_with("/v1/questions/") && r.path.ends_with("/answer"))
                        {
                            self.write_failure_notice(error, toast_project,
                                crate::tr!("Antwort konnte nicht abgegeben werden. Der Entwurf bleibt erhalten."));
                            self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                        }
                    }
                    let batch_update = self.settings.project_saves.iter().any(|save| save.server == self.server && save.request() == id);
                    if project_update {
                        match &result {
                            Ok(value) => {
                                if let (Ok(project), Some(snapshot)) = (
                                    serde_json::from_value::<Project>(value.clone()), &mut self.snapshot,
                                ) {
                                    if let Some(current) = std::sync::Arc::make_mut(snapshot).projects.iter_mut()
                                        .find(|p| p.id == project.id && p.revision.0 < project.revision.0)
                                    {
                                        *current = project;
                                    }
                                }
                                 if !batch_update { self.project_notice(ToastKind::Success, toast_project, crate::tr!("Projekteinstellungen gespeichert.")); }
                            }
                            Err(error) if !batch_update => self.write_failure_notice(error, toast_project,
                                crate::tr!("Projekteinstellungen konnten nicht gespeichert werden.")),
                            Err(_) => {}
                        }
                    }
                    if let Ok(value) = &result {
task_notice = self.apply_submitted_drafts(id, value).or(task_notice);
}
if let Some(local) = offline_task {
                        match &result {
                            Ok(value) => {
                                self.settings.offline_tasks.retain(|task| task.id != local.id);
                                if let (Ok(ticket), Some(snapshot)) = (serde_json::from_value::<Ticket>(value.clone()), &mut self.snapshot) {
                                    let snapshot = std::sync::Arc::make_mut(snapshot);
                                    if !snapshot.tickets.iter().any(|t| t.id == ticket.id) { snapshot.tickets.push(ticket); }
                                }
                                task_notice = Some(crate::tr!("Offline-Aufgabe als Server-Entwurf übertragen.").into());
                            }
                            Err(error) => {
                                if let Some(task) = self.settings.offline_tasks.iter_mut().find(|t| t.id == local.id) {
                                    task.sync_error = Some(error.message.clone());
                                    if !error.uncertain { task.sync_request = None; }
                                }
                                self.action_errors.push((crate::overview::now_ms(), crate::tr!("Offline-Aufgabe ({}): {}", local.project_name, error.message)));
                                 self.write_failure_notice(error, toast_project, crate::tr!("Offline-Aufgabe konnte noch nicht übertragen werden. Sie bleibt lokal erhalten."));
                            }
                        }
                        self.settings_dirty = true;
                    }
                    if let Some(message) = task_notice {
                           self.push_toast(ToastKind::Success, toast_logo, message);
                    }
                    if let Err(error) = &result {
                        let task_submission = self.settings.pending.iter().any(|r| r.id == id
                            && crate::model_settings::submitted(&r.path, &r.body).is_some());
                        let first_failure = !self.delivery_retry_after.contains_key(&id);
                        if task_submission {
                            self.action_errors.push((crate::overview::now_ms(), error.message.clone()));
                            if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                            if !error.uncertain || first_failure {
                                self.write_failure_notice(error, toast_project,
                                    crate::tr!("Intent konnte nicht gespeichert werden. Dein Entwurf bleibt erhalten. Details stehen im Log."));
                            }
                        }
                        if error.uncertain {
                            self.delivery_retry_after.insert(id, Instant::now() + Duration::from_secs(15));
                        }
                    }
                    if result.is_ok() {
                        if let Some((server, direct)) = self.settings.pending.iter().find(|r| r.id == id)
                            .and_then(|r| r.path.strip_prefix("/v1/directs/")
                                .and_then(|rest| rest.split_once("/finish/intent/"))
                                .and_then(|(raw, _)| raw.parse::<CommandId>().ok())
                                .map(|direct| (r.server.clone(), direct)))
                        {
                            self.pending_chat_archive_questions.push((server, direct));
                        }
                    }
                    if let Some(request) = self.settings.pending.iter().find(|r| r.id == id).cloned() {
                        if result.as_ref().is_err_and(|error| !error.uncertain) {
                            let roots: Vec<_> = self.tabs.iter()
                                .filter(|tab| tab.direct_id.is_some() && prompt_targets_root(&request, tab, tab.root))
                                .filter_map(|tab| tab.direct_id).collect();
                            for root in roots {
                                if let Some(mut composer) = self.session_prompts.remove(&root) {
                                    composer.restore_rejected_session_prompt(&request);
                                    composer.persist(self);
                                    self.session_prompts.insert(root, composer);
                                }
                            }
                        }
                        let composers: Vec<_> = self.session_prompts.iter()
                            .filter(|(_, composer)| composer.draft.server == request.server
                                && serde_json::json!(composer.id) == request.body["request_id"])
                            .map(|(&root, _)| root).collect();
                        for root in composers {
                            let mut composer = self.session_prompts.remove(&root).unwrap();
                            if composer.complete_session_prompt(&request, &result) { composer.persist(self); }
                            self.session_prompts.insert(root, composer);
                        }
                    }
                    if result.is_ok() || result.as_ref().is_err_and(|e| !e.uncertain) {
                        if let Some(key) = self.settings.pending_direct_actions.remove(&id) {
                            if result.is_ok() {
                                self.settings.executed_direct_actions.insert(key);
                            }
                        }
                        self.settings.pending.retain(|r| r.id != id);
                        self.settings.pending_chat_prompts.remove(&id);
                        self.delivery_retry_after.remove(&id);
                        self.discussion_implementation_requests.remove(&id);
                        self.settings_dirty = true;
                    }
                    self.factory_flow.accept_result(id, result.as_ref().err().map(|error| error.message.as_str()),
                        result.as_ref().is_err_and(|error| error.uncertain));
                    self.responses.insert(id, result);
                    if let Some(ticket) = retry_draft_admission {
                        self.enqueue_draft(ticket);
                    }
                }
}
