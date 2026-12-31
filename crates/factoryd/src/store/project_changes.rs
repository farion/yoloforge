use super::*;

impl Store {
    pub fn create_project(&self, body: CreateProject) -> Result<Project> {
        self.mutate(body.request_id, "project.create", &body, |tx| {
            project_fields(&body.name, &body.repository, &body.base_branch)?;
            if let Some(logo) = &body.logo {
                logo.png_bytes().map_err(StoreError::Invalid)?;
            }
            let project = Project {
                logo: body.logo.clone(),
                runner_mapping: Some(ProjectRunnerMapping::Automatic),
                key: numbering::project_key(tx, &body.name, body.key.as_deref(), None)?,
                deleted: false,
                max_sessions: default_session_limit(),
                cross_project_logs: false,
                paused: false,
                runner_bindings: Default::default(),
                mirrors: Default::default(),
                setup: None,
                id: ProjectId::new(),
                revision: Revision(1),
                name: body.name.clone(),
                repository: body.repository.clone(),
                base_branch: body.base_branch.clone(),
                created_unix_ms: super::super::unix_ms(),
                profile: ExecutionProfile::default(),
            };
            relational::save_project(tx, &project)?;
            event(tx, "project.created", project.id.to_string(), &project)?;
            numbering::reserve_key(tx, project.id, &project.key)?;
            Ok(project)
        })
    }

    pub fn create_ticket(&self, body: CreateTicket) -> Result<Ticket> {
        self.mutate(body.request_id, "ticket.create", &body, |tx| {
            ticket_fields(
                &body.title,
                &body.description,
                &body.acceptance_criteria,
                body.priority,
            )?;
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
                [body.project_id.to_string()],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(StoreError::NotFound);
            }
            let now = super::super::unix_ms();
            let mut ticket = Ticket {
                state_changed_unix_ms: now,
                key: numbering::next_reference(tx, body.project_id)?,
                draft: false,
                files: vec![],
                execution_command: None,
                requested_session: None,
                requested_runner: None,
                session_prompt_request: None,
                routing_note: String::new(),
                intent_title: None,
                intent_title_requested_unix_ms: None,
                prompt: None,
                images: vec![],
                depends_on: vec![],
                id: TicketId::new(),
                project_id: body.project_id,
                revision: Revision(1),
                title: body.title.clone(),
                description: body.description.clone(),
                acceptance_criteria: body.acceptance_criteria.clone(),
                priority: body.priority,
                status: TicketState::Backlog,
                created_unix_ms: now,
                updated_unix_ms: now,
            };
            relational::save_ticket(tx, &mut ticket)?;
            event(tx, "ticket.created", ticket.id.to_string(), &ticket)?;
            Ok(ticket)
        })
    }

    pub fn update_project(&self, id: ProjectId, body: UpdateProject) -> Result<Project> {
        self.mutate(
            body.request_id,
            &format!("project.update/{id}"),
            &body,
            |tx| {
                tasks::require_no_publication_recovery(tx, id)?;
                let mut project = relational::load_project(tx, id)?;
                if project.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(project.revision));
                }
                if body.name.is_none()
                    && body.repository.is_none()
                    && body.base_branch.is_none()
                    && body.key.is_none()
                    && body.logo.is_none()
                    && body.cross_project_logs.is_none()
                {
                    return Err(StoreError::Invalid("Project update is empty"));
                }
                if let Some(enabled) = body.cross_project_logs {
                    project.cross_project_logs = enabled;
                }
                if body
                    .repository
                    .as_ref()
                    .is_some_and(|v| v != &project.repository)
                    || body
                        .base_branch
                        .as_ref()
                        .is_some_and(|v| v != &project.base_branch)
                {
                    if releases::locked(tx, id)? {
                        return Err(StoreError::WorkConflict);
                    }
                    let has_streams: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM streams WHERE project_id=$1)",
                        [id.to_string()],
                        |r| r.get(0),
                    )?;
                    if has_streams {
                        return Err(StoreError::WorkConflict);
                    }
                }
                if let Some(v) = &body.name {
                    project.name = v.clone();
                }
                if let Some(change) = &body.logo {
                    if let Some(logo) = &change.image {
                        logo.png_bytes().map_err(StoreError::Invalid)?;
                    }
                    project.logo = change.image.clone();
                }
                if let Some(key) = &body.key {
                    if key.trim().is_empty() {
                        return Err(StoreError::Invalid("Projektkürzel darf nicht leer sein"));
                    }
                    let key = numbering::project_key(tx, &project.name, Some(key), Some(id))?;
                    if key != project.key {
                        numbering::rename(tx, id, &key)?;
                        project.key = key;
                    }
                }
                if let Some(v) = &body.repository {
                    project.repository = v.clone();
                    if let Some(setup) = &mut project.setup {
                        setup.repository_source = v.clone();
                    }
                }
                if let Some(v) = &body.base_branch {
                    project.base_branch = v.clone();
                }
                if project.repository != "factory:managed" && !project.mirrors.is_empty() {
                    return Err(StoreError::WorkConflict);
                }
                project_fields(&project.name, &project.repository, &project.base_branch)?;
                project.revision.0 = project
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                relational::save_project(tx, &project)?;
                event(tx, "project.updated", id.to_string(), &project)?;
                Ok(project)
            },
        )
    }
    pub fn set_project_mirror(&self, id: ProjectId, body: SetProjectMirror) -> Result<Project> {
        self.set_project_mirror_inner(id, body, None)
    }
    pub(crate) fn set_verified_project_mirror(
        &self,
        id: ProjectId,
        body: SetProjectMirror,
        base: &str,
    ) -> Result<Project> {
        self.set_project_mirror_inner(id, body, Some(base))
    }
    pub(crate) fn mirror_checkout_base(&self, id: ProjectId) -> Result<String> {
        project_sync::confirmed_checkout_base(
            &*self
                .0
                .read()
                .map_err(|_| StoreError::Internal)?
                .read_transaction()
                .map_err(|_| StoreError::Internal)?,
            id,
        )
    }
    fn set_project_mirror_inner(
        &self,
        id: ProjectId,
        body: SetProjectMirror,
        verified_base: Option<&str>,
    ) -> Result<Project> {
        self.mutate(
            body.request_id,
            &format!("project.mirror/{id}"),
            &body,
            |tx| {
                tasks::require_no_publication_recovery(tx, id)?;
                let mut project = relational::load_project(tx, id)?;
                if project.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(project.revision));
                }
                if let Some(base) = verified_base {
                    if project_sync::confirmed_checkout_base(tx, id)? != base {
                        return Err(StoreError::Invalid(
                            "Der Factory-Stand hat sich geändert. Arbeitskopie erneut prüfen.",
                        ));
                    }
                }
                update_mirror(&mut project, &body)?;
                project.revision.0 += 1;
                relational::save_project(tx, &project)?;
                event(tx, "project.mirror", id.to_string(), &project)?;
                Ok(project)
            },
        )
    }

    pub fn update_ticket(&self, id: TicketId, body: UpdateTicket) -> Result<Ticket> {
        self.mutate(
            body.request_id,
            &format!("ticket.update/{id}"),
            &body,
            |tx| {
                let mut ticket = relational::load_visible_ticket(tx, id)?;
                if let Some(state) = body.status {
                    if state != ticket.status && state != TicketState::Cancelled {
                        return Err(StoreError::Invalid(
                            "Intent-Zustand nur über eine fachliche Aktion ändern",
                        ));
                    }
                    if state == TicketState::Cancelled && !ticket.status.permits("cancel") {
                        return Err(StoreError::WorkConflict);
                    }
                }
                if ticket.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(ticket.revision));
                }
                let cancelling = body.status == Some(TicketState::Cancelled)
                    && ticket.status != TicketState::Cancelled;
                if cancelling {
                    tasks::require_no_publication_recovery(tx, ticket.project_id)?;
                    draft_resets::require_not_resetting(tx, id)?;
                    if ticket.status.completed() {
                        return Err(StoreError::WorkConflict);
                    }
                    ticket.draft = false;
                    ticket.routing_note = "Vom Benutzer abgebrochen".into();
                }
                if body.status.is_some_and(|s| {
                    matches!(
                        s.lifecycle(),
                        TicketState::Validating | TicketState::ReworkQueued
                    )
                }) || (matches!(
                    ticket.status.lifecycle(),
                    TicketState::Validating | TicketState::ReworkQueued
                ) && body.status != Some(TicketState::Cancelled))
                {
                    return Err(StoreError::Invalid(
                        "Ticket validation is managed by the Reviewer",
                    ));
                }
                ticket.revision.0 = ticket
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                if body.title.is_none()
                    && body.description.is_none()
                    && body.acceptance_criteria.is_none()
                    && body.priority.is_none()
                    && body.status.is_none()
                {
                    return Err(StoreError::Invalid("Ticket update is empty"));
                }
                if let Some(value) = &body.title {
                    ticket.title = value.clone();
                }
                if let Some(value) = &body.description {
                    ticket.description = value.clone();
                }
                if let Some(value) = &body.acceptance_criteria {
                    ticket.acceptance_criteria = value.clone();
                }
                if let Some(value) = body.priority {
                    ticket.priority = value;
                }
                if let Some(value) = body.status {
                    ticket.status = value;
                }
                ticket_fields(
                    &ticket.title,
                    &ticket.description,
                    &ticket.acceptance_criteria,
                    ticket.priority,
                )?;
                ticket.updated_unix_ms = super::super::unix_ms();
                let changed =
                    relational::update_ticket_header(tx, &mut ticket, body.expected_revision)?;
                if changed != 1 {
                    return Err(StoreError::Internal);
                }
                // Persist the terminal state before closing native questions:
                // their synchronous observers must not revive this Intent or
                // advance its optimistic revision during cancellation.
                if cancelling {
                    tasks::stop_deleted_intent(tx, &ticket)?;
                }
                event(tx, "ticket.updated", id.to_string(), &ticket)?;
                Ok(ticket)
            },
        )
    }
}
