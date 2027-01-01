use super::*;

#[derive(Clone, Copy)]
pub(in super::super) struct Conversion<'a> {
    direct: CommandId,
    source: Option<CommandId>,
    with_changes: bool,
    message: Option<&'a str>,
}

impl Store {
    pub fn delete_project(&self, id: ProjectId, body: DeleteProject) -> Result<Project> {
        self.mutate(body.request_id,&format!("project.delete/{id}"),&body,|tx| {
            let mut project=super::super::relational::load_project(tx,id)?;
            require_no_publication_recovery(tx, id)?;
            if project.revision!=body.expected_revision {return Err(StoreError::RevisionConflict(project.revision));}
            if body.confirm_name!=project.name {return Err(StoreError::Invalid("Zum Löschen den vollständigen Projektnamen bestätigen"));}
            let busy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id WHERE s.project_id=$1 AND c.state IN ('pending','accepted'))",[id.to_string()],|row|row.get(0))?;
            let resetting:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM draft_resets d JOIN streams s ON s.id=d.stream_id WHERE s.project_id=$1 AND d.completed=0)",[id.to_string()],|row|row.get(0))?;
            if busy || resetting || super::super::releases::locked(tx, id)? {return Err(StoreError::Invalid("Projekt hat noch laufende oder eingereihte Aufträge und kann nicht gelöscht werden"));}
            project.deleted=true;
            project.paused=true;
            project.revision.0=project.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
            super::super::relational::save_project(tx,&project)?;
            tx.execute("UPDATE scheduler_policies SET enabled=false,revision=revision+1 WHERE project_id=$1",
                [id.to_string()])?;
            tx.execute("UPDATE supervisor_policies SET enabled=false,revision=revision+1 WHERE project_id=$1",
                [id.to_string()])?;
            event(tx,"project.deleted",id.to_string(),&project)?;
            Ok(project)
        })
    }

    pub fn set_session_limit(&self, id: ProjectId, b: SetSessionLimit) -> Result<Project> {
        self.mutate(
            b.request_id,
            &format!("project.session_limit/{id}"),
            &b,
            |tx| Self::set_session_limit_in(tx, id, &b),
        )
    }

    pub(in super::super) fn set_session_limit_in(
        tx: &Transaction<'_>,
        id: ProjectId,
        b: &SetSessionLimit,
    ) -> Result<Project> {
        if !(1..=16).contains(&b.max_sessions) {
            return Err(StoreError::Invalid(
                "Sessionlimit muss zwischen 1 und 16 liegen",
            ));
        }
        let mut p = super::super::relational::load_project(tx, id)?;
        if p.revision != b.expected_revision {
            return Err(StoreError::RevisionConflict(p.revision));
        }
        p.max_sessions = b.max_sessions;
        p.revision.0 += 1;
        super::super::relational::save_project(tx, &p)?;
        super::super::scheduler::set_limit(tx, id, b.max_sessions)?;
        event(tx, "project.session_limit", id.to_string(), &p)?;
        Ok(p)
    }

    pub fn pause_project(&self, id: ProjectId, b: PauseProject) -> Result<Project> {
        self.mutate(b.request_id, &format!("project.pause/{id}"), &b, |tx| {
            Self::pause_project_in(tx, id, &b)
        })
    }

    pub(in super::super) fn pause_project_in(
        tx: &Transaction<'_>,
        id: ProjectId,
        b: &PauseProject,
    ) -> Result<Project> {
        require_no_publication_recovery(tx, id)?;
        let mut p = super::super::relational::load_project(tx, id)?;
        if p.revision != b.expected_revision {
            return Err(StoreError::RevisionConflict(p.revision));
        }
        p.paused = b.paused;
        p.revision.0 += 1;
        super::super::relational::save_project(tx, &p)?;
        event(tx, "project.paused", id.to_string(), &p)?;
        Ok(p)
    }

    pub fn submit_task(&self, submission: SubmitTask) -> Result<Ticket> {
        self.submit_task_in(submission, None, None, None, None, None)
    }

    pub fn submit_task_with_model(&self, body: SubmitTaskWithModel) -> Result<Ticket> {
        self.submit_task_in(
            body.submission,
            Some(&body.implementer),
            body.local_mcps.as_deref(),
            None,
            body.reasoning.as_ref(),
            body.depends_on.as_deref(),
        )
    }

    pub fn submit_direct_conversion(
        &self,
        direct: CommandId,
        source: Option<CommandId>,
        with_changes: bool,
        body: SubmitTaskWithModel,
    ) -> Result<Ticket> {
        if body.submission.task.id.is_some() || body.submission.task.requested_session.is_some() {
            return Err(StoreError::Invalid(
                "Ein Chat muss einen neuen Intent erzeugen",
            ));
        }
        self.submit_task_in(
            body.submission,
            Some(&body.implementer),
            body.local_mcps.as_deref(),
            Some(Conversion {
                direct,
                source,
                with_changes,
                message: body.message_id.as_deref(),
            }),
            body.reasoning.as_ref(),
            body.depends_on.as_deref(),
        )
    }

    pub fn prompt_session(&self, root: CommandId, body: PromptSession) -> Result<Ticket> {
        // Preserve the request identity and Ticket-shaped receipt of the legacy
        // endpoint, but deliver the turn to the session's current Intent.
        let submission = self.legacy_session_submission(root, &body)?;
        let result = self.mutate(body.request_id, "session.prompt", &submission, |tx| {
            Self::prompt_manual_session_in(tx, root, &body, true).map(|(_, ticket)| ticket)
        });
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub(super) fn legacy_session_submission(
        &self,
        root: CommandId,
        body: &PromptSession,
    ) -> Result<SubmitTask> {
        let project = {
            let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = db_lease
                .read_transaction()
                .map_err(|_| StoreError::Internal)?;
            db.query_row("SELECT s.project_id FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=$1",
                [root.to_string()], |r| r.get::<_, String>(0)).optional()?.ok_or(StoreError::NotFound)?
                .parse().map_err(|_| StoreError::Internal)?
        };
        Ok(SubmitTask {
            runner_selection: None,
            include_project_knowledge: None,
            grill_me: None,
            task: SaveTask {
                request_id: body.request_id,
                id: None,
                expected_revision: Revision(0),
                project_id: project,
                requested_session: Some(root),
                prompt: body.prompt.clone(),
                images: body.images.clone(),
            },
            files: body.files.clone(),
            draft: false,
            edit_token: None,
        })
    }

    pub(super) fn submit_task_in(
        &self,
        submission: SubmitTask,
        implementer: Option<&Option<ModelSelection>>,
        requested_mcps: Option<&[String]>,
        direct: Option<Conversion<'_>>,
        reasoning: Option<&Reasoning>,
        depends_on: Option<&[TicketId]>,
    ) -> Result<Ticket> {
        let b = &submission.task;
        #[derive(serde::Serialize)]
        #[serde(untagged)]
        enum Fingerprint<'a> {
            Extended(&'a SubmitTask),
            WithModel {
                submission: &'a SubmitTask,
                implementer: &'a Option<ModelSelection>,
                #[serde(skip_serializing_if = "Option::is_none")]
                reasoning: Option<&'a Reasoning>,
                #[serde(skip_serializing_if = "Option::is_none")]
                local_mcps: Option<&'a [String]>,
                #[serde(skip_serializing_if = "Option::is_none")]
                depends_on: Option<&'a [TicketId]>,
            },
        }
        let fingerprint = if let Some(implementer) = implementer {
            Fingerprint::WithModel {
                submission: &submission,
                implementer,
                local_mcps: requested_mcps,
                depends_on,
                reasoning,
            }
        } else {
            Fingerprint::Extended(&submission)
        };
        let legacy_submission = (submission.include_project_knowledge == Some(false)).then(|| {
            let mut previous = submission.clone();
            previous.include_project_knowledge = None;
            previous
        });
        let legacy_fingerprint = legacy_submission
            .as_ref()
            .map(|submission| match implementer {
                Some(implementer) => Fingerprint::WithModel {
                    submission,
                    implementer,
                    local_mcps: requested_mcps,
                    depends_on,
                    reasoning,
                },
                None => Fingerprint::Extended(submission),
            });
        let operation = direct.map(|c| {
            let source = c.source.map_or_else(|| "none".into(), |id| id.to_string());
            let mut key = format!("direct.convert/{}/{source}/{}", c.direct, c.with_changes);
            if let Some(message) = c.message {
                key.push('/');
                key.push_str(message);
            }
            key
        });
        let result = self.mutate_with_legacy(
            b.request_id,
            operation.as_deref().unwrap_or(if implementer.is_some() {
                "task.submit_with_model"
            } else {
                "task.submit"
            }),
            &fingerprint,
            legacy_fingerprint.as_ref(),
            |tx| {
                let ticket = submit_with_reasoning(
                    tx,
                    &submission,
                    implementer,
                    requested_mcps,
                    direct,
                    reasoning,
                    depends_on,
                    None,
                )?;
                if !ticket.draft {
                    super::super::statistics::user_prompt(
                        tx,
                        b.request_id,
                        "intent",
                        &ticket.id.to_string(),
                    )?;
                }
                Ok(ticket)
            },
        );
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }
}

pub(in super::super) fn submit_in_transaction(
    tx: &Transaction<'_>,
    submission: &SubmitTask,
    implementer: Option<&Option<ModelSelection>>,
    requested_mcps: Option<&[String]>,
    direct: Option<Conversion<'_>>,
) -> Result<Ticket> {
    submit_with_reasoning(
        tx,
        submission,
        implementer,
        requested_mcps,
        direct,
        None,
        None,
        None,
    )
}

pub(in super::super) fn submit_configured(
    tx: &Transaction<'_>,
    body: &SubmitTaskWithModel,
    fields: (&str, &str, &str),
) -> Result<Ticket> {
    submit_with_reasoning(
        tx,
        &body.submission,
        Some(&body.implementer),
        body.local_mcps.as_deref(),
        None,
        body.reasoning.as_ref(),
        body.depends_on.as_deref(),
        Some(fields),
    )
}

fn submit_with_reasoning(
    tx: &Transaction<'_>,
    submission: &SubmitTask,
    implementer: Option<&Option<ModelSelection>>,
    requested_mcps: Option<&[String]>,
    direct: Option<Conversion<'_>>,
    reasoning: Option<&Reasoning>,
    depends_on: Option<&[TicketId]>,
    fields: Option<(&str, &str, &str)>,
) -> Result<Ticket> {
    let b = &submission.task;
    let chat = direct
        .map(|c| {
            super::super::directs::validate_conversion(
                tx,
                c.direct,
                b.project_id,
                c.message,
                c.with_changes,
            )
        })
        .transpose()?;
    let (status, routing_note) = submission_state(submission.draft);
    let draft = status == TicketState::Draft;
    if b.prompt.trim().is_empty() && b.images.is_empty() && submission.files.is_empty() {
        return Err(StoreError::Invalid("Intent braucht Text oder Anhänge"));
    }
    if b.prompt
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(StoreError::Invalid(
            "Prompt enthält ungültige Steuerzeichen",
        ));
    }
    validate_images(&b.images).map_err(StoreError::ValueInput)?;
    validate_files(&submission.files).map_err(StoreError::Invalid)?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
        [b.project_id.to_string()],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(StoreError::NotFound);
    }
    let now = super::super::super::unix_ms();
    let mut t = if let Some(id) = b.id {
        let mut t = super::super::relational::load_visible_ticket(tx, id)?;
        if t.project_id != b.project_id {
            return Err(StoreError::WorkConflict);
        }
        if t.revision != b.expected_revision {
            return Err(StoreError::RevisionConflict(t.revision));
        }
        if !editable(tx, &t)? {
            return Err(StoreError::WorkState(
                "Der Intent ist nicht mehr zur Bearbeitung verfügbar. Änderungen an einer laufenden Umsetzung als Folgeanweisung senden.",
            ));
        }
        let held: Option<String> = tx
            .query_row(
                "SELECT token FROM task_edits WHERE ticket_id=$1 AND expires_ms>$2",
                params![id.to_string(), now],
                |r| r.get(0),
            )
            .optional()?;
        if held.is_some() && held != submission.edit_token.map(|id| id.to_string()) {
            return Err(StoreError::Invalid(
                "Bearbeitung gehört zu einem anderen Entwurf",
            ));
        }
        invalidate_assignment_for_edit(tx, &mut t)?;
        t
    } else {
        if b.expected_revision != Revision(0) {
            return Err(StoreError::RevisionConflict(Revision(0)));
        }
        Ticket {
            state_changed_unix_ms: now,
            key: super::super::numbering::next_reference(tx, b.project_id)?,
            draft: false,
            files: vec![],
            execution_command: None,
            requested_session: None,
            requested_runner: None,
            session_prompt_request: None,
            routing_note: String::new(),
            intent_title: None,
            intent_title_requested_unix_ms: None,
            id: TicketId::new(),
            project_id: b.project_id,
            revision: Revision(0),
            title: String::new(),
            description: String::new(),
            acceptance_criteria: String::new(),
            priority: 1,
            status: TicketState::Backlog,
            created_unix_ms: now,
            updated_unix_ms: now,
            depends_on: vec![],
            prompt: None,
            images: vec![],
        }
    };
    if let Some(ids) = depends_on {
        super::super::scheduler::validate(tx, &t, ids)?;
        t.depends_on = ids.to_vec();
    }
    if let Some(selection) = submission.runner_selection {
        if let Some(runner) = selection.runner_id {
            if t.requested_runner != Some(runner) || t.execution_command.is_none() {
                super::super::runner_identities::require_intents(tx, runner)?;
            }
            let registered: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM runner_identities WHERE id=$1 AND NOT removed)",
                [runner.to_string()],
                |r| r.get(0),
            )?;
            if !registered && t.requested_runner != Some(runner) {
                return Err(StoreError::Invalid("Gewählter Runner ist nicht mehr registriert. Einen anderen Runner oder Auto Runner wählen."));
            }
        }
        t.requested_runner = selection.runner_id;
    }
    let title_input = if b.id.is_some() {
        super::super::routing::title_input_event(tx, t.id)?
    } else {
        None
    };
    let saved_input = if !draft {
        title_input
            .map(|seq| super::super::routing::saved_title_input(tx, seq))
            .transpose()?
    } else {
        None
    };
    let source = saved_input.as_ref().unwrap_or(&t);
    let replace_title = !draft
        && !same_title_input(
            (source.prompt.as_deref(), &source.images, &source.files),
            (Some(&b.prompt), &b.images, &submission.files),
        );
    if replace_title {
        // A still-streaming title for the previous input must not release the edited intent.
        if b.id.is_some() {
            tx.execute(
                "DELETE FROM task_title_runs WHERE ticket_id=$1",
                [t.id.to_string()],
            )?;
            super::super::mcp::clear_inferred(tx, t.id)?;
        }
        t.intent_title = None;
        t.intent_title_requested_unix_ms = None;
    }
    if let Some((title, _, _)) = fields {
        t.intent_title = Some(title.to_owned());
    }
    let request_title = status != TicketState::Done
        && t.intent_title.is_none()
        && (replace_title
            || (title_input.is_none() && (draft || t.intent_title_requested_unix_ms.is_none())))
        && (!draft || !b.prompt.trim().is_empty());
    if request_title {
        t.intent_title_requested_unix_ms = Some(now);
    }
    t.draft = draft;
    t.status = status;
    t.session_prompt_request = None;
    t.files = submission.files.clone();
    t.title = b
        .prompt
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(80)
        .collect();
    if t.title.trim().is_empty() {
        t.title = if !submission.files.is_empty() {
            "Dateiaufgabe"
        } else {
            "Bildaufgabe"
        }
        .into();
    }
    if t.prompt.as_deref() != Some(&b.prompt) {
        t.description = b.prompt.clone();
    }
    if let Some((title, description, criteria)) = fields {
        t.title = title.into();
        t.description = description.into();
        t.acceptance_criteria = criteria.into();
    }
    t.prompt = Some(b.prompt.clone());
    t.images = b.images.clone();
    t.revision.0 += 1;
    t.updated_unix_ms = now;
    t.requested_session = None;
    t.routing_note = routing_note.into();
    super::super::scheduler::apply_wait(tx, &mut t)?;
    // Dependency-only mobile edits carry no model selection. An explicit
    // reset to the project default includes the reasoning preference.
    let implementer = implementer.filter(|selection| {
        b.id.is_none() || depends_on.is_none() || selection.is_some() || reasoning.is_some()
    });
    let models =
        super::super::models::for_task(tx, t.id, t.project_id, implementer, reasoning, t.draft)?;
    let repo_skills = super::super::skills::selected(tx, t.project_id)?;
    let optional_mcps = super::super::mcp::submission_optional(
        tx,
        t.project_id,
        t.id,
        requested_mcps,
        b.id.is_none(),
    )?;
    let local_mcps = super::super::mcp::resolve(tx, t.project_id, &optional_mcps)?;
    super::super::relational::save_ticket(tx, &mut t)?;
    match submission.grill_me {
        Some(true) => {
            tx.execute(
                "INSERT INTO intent_interviews(ticket_id) VALUES($1) ON CONFLICT DO NOTHING",
                [t.id.to_string()],
            )?;
        }
        Some(false) => {
            tx.execute(
                "DELETE FROM intent_interviews WHERE ticket_id=$1",
                [t.id.to_string()],
            )?;
        }
        None => {}
    }
    if let Some(enabled) = super::super::intent_knowledge::submission_setting(
        b.id.is_none(),
        submission.include_project_knowledge,
    ) {
        super::super::intent_knowledge::configure(tx, t.id, enabled)?;
    }
    if !t.draft {
        super::super::skills::pin(tx, t.id, &repo_skills)?;
    }
    super::super::mcp::pin(tx, t.id, local_mcps, optional_mcps)?;
    if let Some(models) = models {
        super::super::models::save_ticket(tx, t.id, &models)?;
    }
    tx.execute(
        "DELETE FROM task_edits WHERE ticket_id=$1",
        [t.id.to_string()],
    )?;
    let saved_event = append_event(tx, "task.saved", &t.id.to_string(), &t)?;
    if request_title {
        tx.execute(
            "UPDATE tickets SET title_input_event=$2 WHERE id=$1",
            params![t.id.to_string(), saved_event],
        )?;
    }
    if let Some((chat, message)) = chat {
        super::super::directs::finish_conversion(tx, chat, &t, message)?;
    }
    Ok(t)
}
