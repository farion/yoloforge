use super::*;

impl App {
    pub fn write(&mut self, label: &str, method: &str, path: String, body: Value) -> u64 {
        self.write_with_local_copy(label, method, path, body, None, false)
    }

    pub(crate) fn create_project(
        &mut self,
        label: &str,
        body: Value,
        local_copy_path: Option<String>,
        import_existing: bool,
    ) -> u64 {
        self.write_with_local_copy(
            label,
            "POST",
            "/v1/projects".into(),
            body,
            local_copy_path,
            import_existing,
        )
    }

    pub(super) fn write_with_local_copy(
        &mut self,
        label: &str,
        method: &str,
        path: String,
        body: Value,
        local_copy_path: Option<String>,
        import_existing: bool,
    ) -> u64 {
        if method == "POST" && path.starts_with("/v1/directs/") && path.ends_with("/prompt") {
            if let Some(id) = body["request_id"]
                .as_str()
                .and_then(|id| id.parse::<RequestId>().ok())
            {
                eprintln!(
                    "direct_start event=sent client=desktop command={} at_ms={}",
                    directs::prompt_command_id(id),
                    crate::overview::now_ms()
                );
            }
        }
        let saved_body = if crate::backend::oauth_completion_path(method, &path) {
            serde_json::json!({"attempt_id":body["attempt_id"]})
        } else {
            body.clone()
        };
        let id = self.next_request;
        self.next_request += 1;
        self.settings.pending.push(PendingWrite {
            import_existing,
            local_copy_path,
            id,
            server: self.server.clone(),
            method: method.into(),
            path: path.clone(),
            body: saved_body,
            label: label.into(),
        });
        self.settings_dirty = true;
        self.in_flight.insert(id);
        // Persist intent before HTTP, even if the process is closed during admission.
        // Backend serializes this write before starting the request.
        self.backend
            .durable_request(id, self.settings.clone(), method.into(), path, body);
        id
    }

    pub(crate) fn set_discussion_exit(
        &mut self,
        root: CommandId,
        ticket: TicketId,
        label: &str,
        action: DiscussionAction,
    ) {
        if self.discussion_blocker(root, ticket).is_some()
            || self.snapshot.as_ref().is_none_or(|s| {
                !s.tickets
                    .iter()
                    .any(|t| t.id == ticket && action.clone().permitted_by(t.status))
            })
        {
            return;
        }
        let implement = matches!(action, DiscussionAction::Implement);
        let request = self.write(
            label,
            "POST",
            format!("/v1/tasks/{ticket}/discussion"),
            serde_json::json!(SetDiscussion {
                request_id: RequestId::new(),
                action
            }),
        );
        if implement {
            self.discussion_implementation_requests
                .insert(request, root);
        }
    }

    pub fn requeue_task(&mut self, ticket: &Ticket) {
        if self
            .snapshot
            .as_ref()
            .is_none_or(|s| !retryable_task(s, ticket))
        {
            return;
        }
        let Some(previous_command) = ticket.execution_command else {
            return;
        };
        let path = format!("/v1/tasks/{}/retry", ticket.id);
        if !self.online
            || self
                .settings
                .pending
                .iter()
                .any(|r| r.server == self.server && r.path == path)
        {
            return;
        }
        self.write(
            crate::tr!("Intent erneut einreihen"),
            "POST",
            path,
            serde_json::json!(factory_protocol::RetryTask {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                previous_command,
            }),
        );
    }

    pub(crate) fn project_pause_pending(&self, project: ProjectId) -> bool {
        let path = format!("/v1/projects/{project}/pause");
        self.settings
            .pending
            .iter()
            .any(|r| r.server == self.server && r.path == path)
    }

    pub(crate) fn toggle_project_pause(&mut self, project: &Project) {
        if !self.online || self.project_pause_pending(project.id) {
            return;
        }
        self.write(
            if project.paused {
                crate::tr!("Intent-Verarbeitung fortsetzen")
            } else {
                crate::tr!("Intent-Verarbeitung pausieren")
            },
            "POST",
            format!("/v1/projects/{}/pause", project.id),
            serde_json::json!(PauseProject {
                request_id: RequestId::new(),
                expected_revision: project.revision,
                paused: !project.paused
            }),
        );
    }

    pub fn retry(&mut self, id: u64) {
        if !self.online || self.in_flight.contains(&id) {
            return;
        }
        if let Some(r) = self
            .settings
            .pending
            .iter()
            .find(|r| r.id == id && r.server == self.server)
        {
            self.in_flight.insert(id);
            self.delivery_retry_after
                .insert(id, Instant::now() + Duration::from_secs(15));
            self.responses.remove(&id);
            self.backend
                .reconcile(id, r.method.clone(), r.path.clone(), r.body.clone());
        }
    }

    pub(crate) fn delivery_waiting(&self, id: u64) -> bool {
        self.delivery_retry_after.contains_key(&id)
            || (!self.in_flight.contains(&id)
                && self
                    .settings
                    .pending
                    .iter()
                    .any(|r| r.id == id && r.server == self.server))
    }

    pub(super) fn reconcile_deliveries(&mut self, now: Instant, reconnected: bool) {
        if !self.online {
            return;
        }
        let due: Vec<_> = self
            .settings
            .pending
            .iter()
            .filter(|r| r.server == self.server && !self.in_flight.contains(&r.id))
            .filter(|r| crate::backend::journal_reconcilable(&r.method, &r.path, &r.body))
            .filter(|r| {
                reconnected
                    || self
                        .delivery_retry_after
                        .get(&r.id)
                        .is_none_or(|t| now >= *t)
            })
            .map(|r| r.id)
            .collect();
        for id in due {
            self.retry(id);
        }
    }
}
