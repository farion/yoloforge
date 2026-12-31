use super::*;

impl Store {
    pub fn list_directs(&self, project: ProjectId) -> Result<Vec<Direct>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        list(&db, Some(project))
    }

    pub fn create_direct(&self, body: CreateDirect) -> Result<Direct> {
        self.mutate(body.request_id, "direct.create", &body, |tx| {
            project(tx, body.project_id)?;
            insert(tx, body.project_id, false)
        })
    }

    pub fn prompt_direct(&self, id: CommandId, body: PromptDirect) -> Result<Direct> {
        self.prompt_direct_with_runner_support(id, body, true)
    }

    pub fn delete_direct(&self, id: CommandId, body: DeleteDirect) -> Result<Direct> {
        self.mutate(
            body.request_id,
            &format!("direct.delete/{id}"),
            &body,
            |tx| {
                let direct = load(tx, id)?;
                if body.only_if_empty && !direct.is_unused() {
                    return Ok(direct);
                }
                if direct.release_agent {
                    return Err(StoreError::Invalid(
                        "Der Projekt-Engineer kann hier nicht gelöscht werden.",
                    ));
                }
                tx.execute(
                    "UPDATE directs SET deleted=true WHERE id=$1",
                    [id.to_string()],
                )?;
                super::super::workflow_storage::remove_direct_prompts(tx, id, None)?;
                super::super::workflow_storage::clear_direct_pending_turn(tx, id)?;
                stop_closed_chat(tx, &direct)?;
                event(tx, "direct.deleted", id.to_string(), &direct)?;
                Ok(direct)
            },
        )
    }

    pub(crate) fn prompt_direct_with_runner_support(
        &self,
        id: CommandId,
        body: PromptDirect,
        runner_supports_directs: bool,
    ) -> Result<Direct> {
        self.prompt_direct_when_idle(id, body, runner_supports_directs, false)
    }

    pub(crate) fn prompt_direct_when_idle(
        &self,
        id: CommandId,
        body: PromptDirect,
        runner_supports_directs: bool,
        require_idle: bool,
    ) -> Result<Direct> {
        let result = self.mutate(
            body.request_id,
            &format!(
                "direct.{}{id}",
                if require_idle {
                    "idle_prompt/"
                } else {
                    "prompt/"
                }
            ),
            &body,
            |tx| {
                let mut direct = load(tx, id)?;
                if direct.release_agent {
                    return Err(StoreError::Invalid(
                        "Der Projekt-Engineer wurde entfernt. Bitte einen neuen Chat öffnen.",
                    ));
                }
                // Same writer transaction as the stop: whichever arrives first,
                // this exact prompt can never be admitted after cancellation.
                if tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM direct_prompt_cancellations
                WHERE direct_id=$1 AND prompt_request_id=$2)",
                    params![id.to_string(), body.request_id.to_string()],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Ok(direct);
                }
                let current = reconcile_current(tx, &direct)?;
                if require_idle && busy(tx, &direct)? {
                    return Err(StoreError::WorkConflict);
                }
                if direct.state == DirectState::Archived && !direct.release_agent {
                    return Err(StoreError::WorkConflict);
                }
                direct.state = DirectState::Open;
                validate_turn(&body)?;
                super::super::statistics::user_prompt(
                    tx,
                    body.request_id,
                    "chat",
                    &direct.id.to_string(),
                )?;
                if direct.selection.is_some() != body.selection.is_none() {
                    return Err(StoreError::Invalid(
                        "Chat settings can only be set on the first prompt",
                    ));
                }
                if tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
                    [prompt_command_id(body.request_id).to_string()],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(StoreError::RequestConflict);
                }
                if let Some(current) = current {
                    let input = PromptSession {
                        request_id: body.request_id,
                        prompt: body.prompt.clone(),
                        images: body.images.clone(),
                        files: body.files.clone(),
                    };
                    queue_followup(tx, &mut direct, &input, &current)?;
                    return Ok(direct);
                }
                let mut pinned_mcps = None;
                if let Some(selection) = &body.selection {
                    validate_chat_runner(runner_supports_directs)?;
                    let project = project(tx, direct.project_id)?;
                    let model = match &selection.model {
                        Some(model) => Some(model.clone()),
                        None => {
                            super::super::models::role_selection(tx, project.id, "implementer")?
                        }
                    };
                    if let Some(model) = &model {
                        super::super::models::require_available(tx, model)?;
                    }
                    let model = model.unwrap_or_else(|| ModelSelection {
                        access_id: project.profile.provider_id.clone(),
                        model_id: project.profile.model_id.clone(),
                    });
                    super::super::models::require_runner(
                        tx,
                        selection.runner_id,
                        &model.access_id,
                    )?;
                    line(&model.access_id, 120)?;
                    line(&model.model_id, 200)?;
                    let optional = match &selection.optional_mcps {
                        Some(mcps) => mcps.clone(),
                        None => super::super::mcp::default_optional(tx, project.id)?,
                    };
                    let mcps = super::super::mcp::resolve(tx, project.id, &optional)?;
                    pinned_mcps = Some(mcps);
                    let owner = Store::create_stream_in(
                        tx,
                        &CreateStream {
                            request_id: body.request_id,
                            project_id: project.id,
                            goal: if direct.release_agent {
                                "Project Engineer"
                            } else {
                                "Chat"
                            }
                            .into(),
                            runner_id: selection.runner_id,
                            ticket_ids: vec![],
                        },
                    )?;
                    direct.stream_id = Some(owner.id);
                    // Establish chat ownership before inserting the first command.
                    // Command triggers must see the same owner as later turns.
                    tx.execute(
                        "UPDATE directs SET stream_id=$2 WHERE id=$1",
                        params![direct.id.to_string(), owner.id.to_string()],
                    )?;
                    let reasoning = super::super::models::reasoning_for_role(
                        tx,
                        project.id,
                        "implementer",
                        &model,
                        &selection.reasoning,
                    )?;
                    direct.selection = Some(DirectSelection {
                        runner_id: selection.runner_id,
                        model: Some(model),
                        optional_mcps: Some(optional),
                        reasoning,
                    });
                }
                let turn = Turn {
                    request_id: Some(body.request_id),
                    prompt: body.prompt.clone(),
                    images: body.images.clone(),
                    files: body.files.clone(),
                    mcps: pinned_mcps,
                };
                // Chats start a native session directly in the existing checkout.
                // Workspace preparation and its pending-turn handoff are Factory work.
                enqueue_turn(tx, &mut direct, turn, None)?;
                save(tx, &direct)?;
                event(tx, "direct.prompted", id.to_string(), &direct)?;
                Ok(direct)
            },
        );
        result
    }

    pub fn set_direct_archived(&self, id: CommandId, body: SetDirectArchived) -> Result<Direct> {
        self.mutate(
            body.request_id,
            &format!("direct.archive/{id}"),
            &body,
            |tx| {
                let mut direct = load(tx, id)?;
                let next =
                    requested_archive_state(direct.state, body.archived, direct.release_agent)?;
                if next == direct.state {
                    return Ok(direct);
                }
                direct.state = next;
                save(tx, &direct)?;
                if next == DirectState::Archived {
                    super::super::workflow_storage::remove_direct_prompts(tx, id, None)?;
                    super::super::workflow_storage::clear_direct_pending_turn(tx, id)?;
                    stop_closed_chat(tx, &direct)?;
                }
                event(tx, "direct.state", id.to_string(), &direct)?;
                Ok(direct)
            },
        )
    }

    pub fn direct_finish_preview(&self, id: CommandId) -> Result<DirectFinishPreview> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        finish_preview(&tx, &load(&tx, id)?)
    }

    pub fn finish_direct(&self, id: CommandId, body: FinishDirect) -> Result<Direct> {
        // Keep replaying existing receipts without accepting any new close actions.
        self.mutate(
            body.request_id,
            &format!("direct.finish/{id}"),
            &body,
            |tx| {
                load(tx, id)?;
                Err(StoreError::Invalid(
                    "Archiviere oder lösche den Chat über das Chat-Menü.",
                ))
            },
        )
    }
}
