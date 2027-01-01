use super::*;

impl App {
    pub(super) fn apply_follow_up_receipt(&mut self, id: u64, result: &Result<Value, Failure>) {
        let Some(key) = self.settings.pending_direct_actions.remove(&id) else {
            return;
        };
        if let Ok(value) = result {
            crate::directs::confirmed_follow_up(self, &key, value);
            self.settings.executed_direct_actions.insert(key);
        }
    }

    pub(super) fn apply_submitted_drafts(
        &mut self,
        request: &PendingWrite,
        value: &Value,
    ) -> Option<String> {
        let mut task_notice = None;

        if request.method == "DELETE" {
            let deleted = request.path.strip_prefix("/v1/tasks/").and_then(|path| {
                let (id, suffix) = path.split_once('/').unwrap_or((path, ""));
                if !matches!(suffix, "" | "intent" | "inactive") {
                    return None;
                }
                id.parse::<TicketId>().ok()
            });
            if let Some(ticket) = deleted {
                self.settings
                    .task_drafts
                    .retain(|d| d.server != request.server || d.ticket != Some(ticket));
            }
        }
        self.settings.form_drafts.retain(|draft| {
            draft.server != request.server
                || draft.path != request.path
                || draft.method != request.method
                || !crate::dialogs::same_form_body(
                    &request.method,
                    &request.path,
                    &draft.body,
                    &request.body,
                )
        });
        if let Some((submitted, implementer, local_mcps)) =
            crate::model_settings::submitted(&request.path, &request.body)
        {
            let matches_draft = |d: &crate::persistence::TaskDraft| {
                d.server == request.server
                    && d.project == submitted.task.project_id
                    && d.ticket == submitted.task.id
                    && d.revision == submitted.task.expected_revision
                    && d.requested_session == submitted.task.requested_session
                    && d.requested_runner
                        == submitted
                            .runner_selection
                            .and_then(|selection| selection.runner_id)
                    && d.prompt == submitted.task.prompt
                    && d.images == submitted.task.images
                    && d.files == submitted.files
                    && d.implementer == implementer
                    && d.local_mcps == local_mcps
            };
            // A confirmed server draft still needs its local lossless material.
            // Keep it in the existing draft store, now under the confirmed ticket.
            let direct = request
                .path
                .strip_prefix("/v1/directs/")
                .and_then(|path| path.split('/').next())
                .and_then(|id| id.parse::<CommandId>().ok());
            let proposal = request.body["message_id"].as_str();
            let clipboard_draft = if submitted.draft {
                let source = if let Some(direct) = direct {
                    self.settings
                        .direct_intent_drafts
                        .iter()
                        .find(|saved| {
                            saved.direct == direct
                                && saved.proposal.as_deref() == proposal
                                && matches_draft(&saved.draft)
                        })
                        .map(|saved| &saved.draft)
                } else {
                    self.settings
                        .task_drafts
                        .iter()
                        .find(|draft| matches_draft(draft))
                };
                source
                    .filter(|draft| !draft.clipboard_images.is_empty())
                    .cloned()
                    .and_then(|mut draft| {
                        let ticket = serde_json::from_value::<Ticket>(value.clone()).ok()?;
                        draft.ticket = Some(ticket.id);
                        draft.revision = ticket.revision;
                        draft.edit_token = None;
                        draft.base = Some(crate::persistence::TaskDraftBase {
                            content: draft.content_digest(),
                            model_known: draft.model_loaded,
                            implementer: draft.implementer.clone(),
                            reasoning: draft.reasoning.clone(),
                        });
                        Some(draft)
                    })
            } else {
                None
            };
            if request.path.starts_with("/v1/directs/") {
                self.settings.direct_intent_drafts.retain(|d| {
                    Some(d.direct) != direct
                        || d.proposal.as_deref() != proposal
                        || !matches_draft(&d.draft)
                });
            } else {
                self.settings.task_drafts.retain(|d| !matches_draft(d));
            }
            if let Some(draft) = clipboard_draft {
                self.settings.task_drafts.push(draft);
            }
            task_notice = Some(
                if request.path.starts_with("/v1/directs/") && value["status"] == "done" {
                    crate::tr!("Intent archiviert.").into()
                } else if submitted.draft {
                    crate::tr!("Entwurf gespeichert.").into()
                } else if let Some(key) = value["key"].as_str().filter(|key| !key.trim().is_empty())
                {
                    crate::tr!("Intent {key} eingereiht.", key = key)
                } else {
                    crate::tr!("Aufgabe eingereiht.").into()
                },
            );
            if !submitted.draft && submitted.task.id.is_some() && request.server == self.server {
                self.apply_queued_draft(&submitted.task, value);
            }
        }
        if request.path.starts_with("/v1/questions/") && request.path.ends_with("/answer") {
            if let Ok(question) = serde_json::from_value::<Question>(value.clone()) {
                if request.path == format!("/v1/questions/{}/answer", question.id)
                    && question
                        .answer_request
                        .is_some_and(|id| serde_json::json!(id) == request.body["request_id"])
                {
                    if question.state == QuestionState::Answered {
                        self.settings
                            .question_drafts
                            .retain(|d| d.server != request.server || d.question != question.id);
                    }
                    if let Some(snapshot) = self
                        .snapshot
                        .as_mut()
                        .filter(|_| request.server == self.server)
                    {
                        if let Some(current) = std::sync::Arc::make_mut(snapshot)
                            .questions
                            .iter_mut()
                            .find(|q| q.id == question.id && q.update_seq.0 < question.update_seq.0)
                        {
                            *current = question;
                        }
                    }
                }
            }
        }

        task_notice
    }
}

impl App {
    pub(super) fn apply_read_all_receipt(&mut self, value: &Value) {
        if let Ok(receipt) = serde_json::from_value::<NotificationReadReceipt>(value.clone()) {
            self.unread = receipt.unread;
            self.notifications.clear();
            self.unread_notifications.clear();
            self.notification_before = None;
            self.unread_notifications_before = None;
            self.backend.notification_head();
            if self.show_unread_notifications {
                self.unread_notifications_loading = true;
                self.backend.unread_notifications(None);
            }
        }
    }
    pub(super) fn apply_notification_receipt(
        &mut self,
        pending: Option<&PendingWrite>,
        result: &Result<Value, Failure>,
    ) {
        if let Some(read) = pending
            .filter(|r| r.path == "/v1/notifications/read")
            .and_then(|r| serde_json::from_value::<MarkNotifications>(r.body.clone()).ok())
        {
            match &result {
                Ok(_) => {
                    let mut changed = BTreeSet::new();
                    for notification in self
                        .notifications
                        .iter_mut()
                        .chain(self.unread_notifications.iter_mut())
                    {
                        if read.ids.contains(&notification.id) && notification.read != read.read {
                            notification.read = read.read;
                            changed.insert(notification.id);
                        }
                    }
                    self.unread = if read.read {
                        self.unread.saturating_sub(changed.len() as u64)
                    } else {
                        self.unread + changed.len() as u64
                    };
                }
                Err(error) => self
                    .action_errors
                    .push((crate::overview::now_ms(), error.message.clone())),
            }
        }
    }
}

impl App {
    pub(super) fn apply_created_project(
        &mut self,
        pending: Option<&PendingWrite>,
        result: &Result<Value, Failure>,
    ) {
        if let Ok(value) = &result {
            if let Some(request) = pending.filter(|request| {
                request.server == self.server
                    && request.method == "POST"
                    && request.path == "/v1/projects"
            }) {
                if let Ok(project) = serde_json::from_value::<Project>(value.clone()) {
                    if !project.deleted {
                        if let Some(path) = request.local_copy_path.clone() {
                            self.settings.local_copies.retain(|copy| {
                                copy.server != request.server || copy.project != project.id
                            });
                            self.settings
                                .local_copies
                                .push(crate::persistence::LocalCopy {
                                    import_existing: request.import_existing,
                                    server: request.server.clone(),
                                    project: project.id,
                                    path,
                                });
                            self.settings_dirty = true;
                        }
                        // The selector reads the snapshot, but the write receipt can
                        // arrive before the event-driven snapshot refresh.
                        let mut projects = self.available_projects().to_vec();
                        if !projects.iter().any(|current| current.id == project.id) {
                            projects.push(project);
                            if let Some(snapshot) = &mut self.snapshot {
                                std::sync::Arc::make_mut(snapshot)
                                    .projects
                                    .clone_from(&projects);
                            }
                            self.cache_projects(&projects);
                        }
                    }
                }
            }
        }
    }
}
