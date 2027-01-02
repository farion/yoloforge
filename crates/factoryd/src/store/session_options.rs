use super::*;
use factory_protocol::{directs::*, models::ModelSelection};
use std::collections::BTreeMap;

pub(super) fn reasoning(db: &Connection, root: CommandId) -> Result<Option<Reasoning>> {
    Ok(db
        .query_row(
            "SELECT variant FROM session_reasoning WHERE root_id=$1",
            [root.to_string()],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?
        .map(Reasoning::from_stored))
}

pub(super) fn reasonings(
    db: &Connection,
    roots: Option<Vec<String>>,
) -> Result<BTreeMap<CommandId, Reasoning>> {
    // Resolve from stored relations in this one bounded projection. The options
    // editor still reads the independent raw preference through reasoning().
    let filter = if roots.is_some() {
        "WHERE r.root_id=ANY($1::text[])"
    } else {
        ""
    };
    let sql = format!("WITH selected AS (
        SELECT r.root_id,COALESCE(o.access_id,a.provider_id) AS access_id,
            COALESCE(o.model_id,a.model_id) AS model_id,
            COALESCE(r.variant,p.variant,f.variant,d.variant,'') AS variant
        FROM session_reasoning r JOIN commands c ON c.id=r.root_id
        JOIN command_agents a ON a.command_id=c.id JOIN streams s ON s.id=c.stream_id
        LEFT JOIN session_model_overrides o ON o.root_id=r.root_id
        LEFT JOIN project_reasoning p ON p.project_id=s.project_id AND p.role=CASE
            WHEN a.role IN ('orchestrator','orchestrator-question','orchestrator-memory') THEN 'orchestrator'
            WHEN a.role IN ('reviewer','supervisor','memorizer','merger') THEN a.role ELSE 'implementer' END
        LEFT JOIN factory_reasoning f ON f.settings_id=1 AND f.role=CASE
            WHEN a.role IN ('orchestrator','orchestrator-question','orchestrator-memory') THEN 'orchestrator'
            WHEN a.role IN ('reviewer','supervisor','memorizer','merger') THEN a.role ELSE 'implementer' END
        LEFT JOIN factory_reasoning d ON d.settings_id=1 AND d.role='default' {filter}
        ) SELECT root_id,CASE WHEN variant<>'' AND NOT (
            EXISTS(SELECT 1 FROM model_reasoning_variants v WHERE v.access_id=selected.access_id
                AND v.model_id=selected.model_id AND v.variant=selected.variant)
            OR access_id='claude-agent' AND EXISTS(SELECT 1 FROM claude_reasoning_variants v
                JOIN factory_model_settings f ON f.claude_runner_id=v.runner_id
                WHERE f.id=1 AND v.model_id=selected.model_id AND v.variant=selected.variant))
            THEN '' ELSE variant END FROM selected");
    let rows = db
        .prepare(&sql)?
        .query_map(roots.map_or_else(Vec::new, |roots| params![roots]), |row| {
            let id = relational::parsed(row, 0)?;
            Ok((id, Reasoning::from_stored(row.get(1)?)))
        })?
        .collect::<pg::Result<_>>()?;
    Ok(rows)
}

pub(super) fn model(db: &Connection, root: CommandId) -> Result<Option<ModelSelection>> {
    Ok(db
        .query_row(
            "SELECT access_id,model_id FROM session_model_overrides WHERE root_id=$1",
            [root.to_string()],
            |r| {
                Ok(ModelSelection {
                    access_id: r.get(0)?,
                    model_id: r.get(1)?,
                })
            },
        )
        .optional()?)
}

pub(super) fn models(
    db: &Connection,
    roots: Option<Vec<String>>,
) -> Result<BTreeMap<CommandId, ModelSelection>> {
    let sql = "SELECT root_id,access_id,model_id FROM session_model_overrides";
    let row = |r: &pg::Row| {
        Ok((
            r.get::<_, String>(0)?,
            ModelSelection {
                access_id: r.get(1)?,
                model_id: r.get(2)?,
            },
        ))
    };
    let rows = if let Some(roots) = roots {
        db.prepare(&format!("{sql} WHERE root_id=ANY($1::text[])"))?
            .query_map([roots], row)?
            .collect::<pg::Result<Vec<_>>>()?
    } else {
        db.prepare(sql)?
            .query_map([], row)?
            .collect::<pg::Result<Vec<_>>>()?
    };
    rows.into_iter()
        .map(|(root, model)| Ok((root.parse().map_err(|_| StoreError::Internal)?, model)))
        .collect()
}

fn selected_model(spec: &AgentSpec, selected: Option<ModelSelection>) -> ModelSelection {
    selected.unwrap_or_else(|| ModelSelection {
        access_id: spec.profile.provider_id.clone(),
        model_id: spec.profile.model_id.clone(),
    })
}

/// Continuing a native session preserves its current model, not the Intent's
/// original assignment pin. A user-selected session override takes precedence.
pub(super) fn continuation_model(
    db: &Connection,
    command: &RunnerCommand,
) -> Result<ModelSelection> {
    resolve_continuation(command, |root| model(db, root))
}

fn resolve_continuation(
    command: &RunnerCommand,
    lookup: impl FnOnce(CommandId) -> Result<Option<ModelSelection>>,
) -> Result<ModelSelection> {
    let spec = command
        .agent_spec
        .as_ref()
        .ok_or(StoreError::WorkConflict)?;
    Ok(selected_model(spec, lookup(command.session_root())?))
}

pub(super) fn implementation_continuation(
    db: &Connection,
    ticket: &Ticket,
    previous: &RunnerCommand,
) -> Result<(ModelSelection, super::skills::SkillProfile, McpProfile)> {
    Ok((
        continuation_model(db, previous)?,
        super::skills::for_ticket(db, ticket.id, ticket.project_id)?,
        super::mcp::for_ticket(db, ticket.id, ticket.project_id)?,
    ))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/session_options/support/stateless_rework_preserves_yolo_702_session_model_instead_of_original_intent_pin.rs"));

pub(super) fn optional(db: &Connection, root: CommandId) -> Result<Option<Vec<String>>> {
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_mcp_overrides WHERE root_id=$1)",
        [root.to_string()],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(None);
    }
    Ok(Some(
        db.prepare("SELECT mcp_id FROM session_optional_mcps WHERE root_id=$1 ORDER BY mcp_id")?
            .query_map([root.to_string()], |r| r.get(0))?
            .collect::<pg::Result<Vec<_>>>()?,
    ))
}

pub(super) fn mcps(
    db: &Connection,
    root: CommandId,
    project: ProjectId,
) -> Result<Option<McpProfile>> {
    let Some(mut ids) = optional(db, root)? else {
        return Ok(None);
    };
    // Revoking a project grant also removes it from subsequent turns in an
    // existing session, without blocking the next prompt on an obsolete ID.
    let granted = super::mcp::project(db, project)?.optional;
    ids.retain(|id| granted.contains(id));
    Ok(Some(super::mcp::resolve(db, project, &ids)?))
}

fn context(
    tx: &Transaction<'_>,
    root: CommandId,
) -> Result<(RunnerCommand, Workstream, Option<Ticket>)> {
    if let Some(direct) = super::workflow_storage::direct_by_root(tx, root)? {
        super::workflow_storage::load_direct(tx, direct.id)?;
        if direct.state == DirectState::Archived {
            return Err(StoreError::WorkConflict);
        }
        let owner = super::work::stream(tx, direct.stream_id.ok_or(StoreError::WorkConflict)?)?;
        let command = super::work::command(
            tx,
            direct.current_command_id.ok_or(StoreError::WorkConflict)?,
            owner.runner_id,
            owner.ownership_epoch,
        )?;
        if command.session_root() != root || super::sessions::closed(tx, root)? {
            return Err(StoreError::WorkConflict);
        }
        Ok((command, owner, None))
    } else if let Some(command) = super::command_storage::select(
        tx,
        "SELECT c.id FROM project_mergers m
        JOIN active_projects p ON p.id=m.project_id
        JOIN commands c ON c.id=m.command_id JOIN command_agents a ON a.command_id=c.id
        WHERE COALESCE(a.continuation_root,c.id)=$1 AND c.runner_id=$2",
        params![root.to_string(), FACTORY_EXECUTOR_ID],
    )?
    .pop()
    {
        let owner = super::work::stream(tx, command.stream_id)?;
        if super::sessions::closed(tx, root)? {
            return Err(StoreError::WorkConflict);
        }
        Ok((command, owner, None))
    } else {
        let (command, owner, ticket) = super::manual_sessions::context(tx, root)?;
        if ticket.status.blocks_implementation_prompt()
            || super::manual_sessions::has_deferred(tx, root)?
        {
            return Err(StoreError::WorkConflict);
        }
        Ok((command, owner, Some(ticket)))
    }
}

// A session preference belongs to the next turn. It never mutates the
// accepted command or its live tool permissions.
fn mcp_editable(spec: &AgentSpec) -> bool {
    !spec.read_only && !spec.discussion && spec.role != MERGER_ROLE
}

fn options(tx: &Connection, command: &RunnerCommand, project: ProjectId) -> Result<SessionOptions> {
    let spec = command
        .agent_spec
        .as_ref()
        .ok_or(StoreError::WorkConflict)?;
    let root = command.session_root();
    let grants = super::mcp::project(tx, project)?;
    let optional_mcps = match optional(tx, root)? {
        Some(ids) => ids
            .into_iter()
            .filter(|id| grants.optional.contains(id))
            .collect(),
        None => grants
            .optional
            .into_iter()
            .filter(|id| {
                spec.local_mcps.iter().any(|m| m.id == *id)
                    || spec.remote_mcps.iter().any(|m| m.id == *id)
            })
            .collect(),
    };
    Ok(SessionOptions {
        model: continuation_model(tx, command)?,
        reasoning: reasoning(tx, root)?.unwrap_or_else(|| {
            spec.profile
                .reasoning_variant
                .clone()
                .map_or(Reasoning::ModelDefault, |id| Reasoning::Variant { id })
        }),
        optional_mcps,
        mcp_editable: mcp_editable(spec),
    })
}

impl Store {
    pub fn session_options(&self, root: CommandId) -> Result<SessionOptions> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let (command, owner, ticket) = context(&tx, root)?;
        let mut settings = options(&tx, &command, owner.project_id)?;
        if let Some(ticket) = ticket {
            settings.optional_mcps = super::mcp::task_optional(&tx, ticket.id)?;
        }
        Ok(settings)
    }

    pub fn set_session_options(
        &self,
        root: CommandId,
        body: SetSessionOptions,
        supported: &[RunnerId],
    ) -> Result<bool> {
        self.mutate(body.request_id,&format!("session.options/{root}"),&body,|tx| {
            let (command, owner, ticket) = context(tx,root)?;
            if owner.runner_id != super::factory_merger::actor() && !supported.contains(&owner.runner_id) {
                return Err(StoreError::Invalid("The session runner is offline or does not support session settings"));
            }
            match &body.change {
                SessionOptionChange::Model(model) | SessionOptionChange::Selection { model, .. } => {
                    super::models::require_available(tx,model)?;
                    super::models::require_runner(tx,owner.runner_id,&model.access_id)?;
                    tx.execute("INSERT INTO session_model_overrides(root_id,access_id,model_id) VALUES($1,$2,$3)
                        ON CONFLICT(root_id) DO UPDATE SET access_id=EXCLUDED.access_id,model_id=EXCLUDED.model_id",
                         params![root.to_string(),model.access_id,model.model_id])?;
                    let preference = match &body.change {
                        SessionOptionChange::Selection { reasoning, .. } => reasoning.clone(),
                        _ => reasoning(tx,root)?.unwrap_or_else(||command.agent_spec.as_ref()
                            .and_then(|spec|spec.profile.reasoning_variant.clone())
                            .map_or(Reasoning::ModelDefault,|id|Reasoning::Variant {id})),
                    };
                    let value = if preference.is_inherited() { preference } else {
                        super::models::reasoning_for_role(tx,owner.project_id,"implementer",model,&preference)?
                    };
                    tx.execute("INSERT INTO session_reasoning(root_id,variant) VALUES($1,$2)
                        ON CONFLICT(root_id) DO UPDATE SET variant=EXCLUDED.variant",
                        params![root.to_string(),value.stored()])?;
                    tx.execute("INSERT INTO session_selection_delivery(root_id,request_id,command_id) VALUES($1,$2,$3)
                        ON CONFLICT(root_id) DO UPDATE SET request_id=EXCLUDED.request_id,command_id=EXCLUDED.command_id,settled=false",
                        params![root.to_string(),body.request_id.to_string(),command.id.to_string()])?;
                    tx.wake_command_on_commit(command.runner_id,command.id);
                }
                SessionOptionChange::OptionalMcps(ids) => {
                    if !command.agent_spec.as_ref().is_some_and(mcp_editable) {
                        return Err(StoreError::Invalid("This session does not allow MCP tools"));
                    }
                    let grants = super::mcp::project(tx, owner.project_id)?;
                    let ids = super::mcp::reconcile_optional(&grants, ids, &[])?;
                    if let Some(mut ticket) = ticket {
                        super::mcp::intent_selection::save_selection(tx, &mut ticket, ids)?;
                        return Ok(true);
                    }
                    tx.execute("INSERT INTO session_mcp_overrides(root_id) VALUES($1) ON CONFLICT DO NOTHING",[root.to_string()])?;
                    tx.execute("DELETE FROM session_optional_mcps WHERE root_id=$1",[root.to_string()])?;
                    for id in ids {
                        tx.execute("INSERT INTO session_optional_mcps(root_id,mcp_id) VALUES($1,$2)",params![root.to_string(),id])?;
                    }
                }
            }
            Ok(true)
        })
    }
}

pub(super) fn pin_queued_selection(
    tx: &Transaction<'_>,
    command: &RunnerCommand,
    project: ProjectId,
    request: RequestId,
) -> Result<()> {
    let Some(spec) = command.agent_spec.as_ref() else {
        return Ok(());
    };
    let model = continuation_model(tx, command)?;
    let variant = match reasoning(tx, command.session_root())? {
        Some(preference) => {
            super::models::reasoning_for_role(tx, project, &spec.role, &model, &preference)?
                .variant()
                .map(str::to_owned)
        }
        None => spec.profile.reasoning_variant.clone(),
    };
    tx.execute(
        "INSERT INTO session_prompt_selections(sequence,access_id,model_id,reasoning_variant)
        SELECT sequence,$2,$3,$4 FROM session_prompt_queue WHERE request_id=$1",
        params![
            request.to_string(),
            model.access_id,
            model.model_id,
            variant
        ],
    )?;
    Ok(())
}

pub(super) fn queued_selection(
    db: &Connection,
    request: RequestId,
) -> Result<Option<(ModelSelection, Option<String>)>> {
    Ok(db.query_row("SELECT s.access_id,s.model_id,s.reasoning_variant
        FROM session_prompt_selections s JOIN session_prompt_queue q USING(sequence) WHERE q.request_id=$1",
        [request.to_string()],|row|Ok((ModelSelection {access_id:row.get(0)?,model_id:row.get(1)?},row.get(2)?))).optional()?)
}

impl Store {
    pub fn poll_session_selection(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: SessionSelectionPoll,
    ) -> Result<Option<SessionSelectionUpdate>> {
        if body.settled.is_none() {
            let db = self.0.read().map_err(|_| StoreError::Internal)?;
            let (_, pending) = super::work::inventory_access(
                &db,
                id,
                runner,
                body.ownership_epoch,
                super::work::Inventory::Selection,
            )?;
            if !pending {
                return Ok(None);
            }
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command_access(&tx, id, runner, body.ownership_epoch, true)?;
        let root = command.session_root();
        if let Some(settled) = body.settled {
            tx.execute("UPDATE session_selection_delivery SET settled=true WHERE root_id=$1 AND request_id=$2 AND command_id=$3",
                params![root.to_string(),settled.to_string(),id.to_string()])?;
        }
        let pending: Option<String> = tx
            .query_row(
                "SELECT request_id FROM session_selection_delivery
            WHERE root_id=$1 AND command_id=$2 AND NOT settled",
                params![root.to_string(), id.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        let update = if let Some(request) = pending {
            let command = super::command_storage::load(&tx, id)?;
            let owner = super::work::stream(&tx, command.stream_id)?;
            let model = continuation_model(&tx, &command)?;
            let preference = reasoning(&tx, root)?.unwrap_or_default();
            let role = command
                .agent_spec
                .as_ref()
                .map_or("implementer", |spec| spec.role.as_str());
            let resolved = super::models::reasoning_for_role(
                &tx,
                owner.project_id,
                role,
                &model,
                &preference,
            )?;
            Some(SessionSelectionUpdate {
                request_id: request.parse().map_err(|_| StoreError::Internal)?,
                model,
                reasoning_variant: resolved.variant().map(str::to_owned),
            })
        } else {
            None
        };
        tx.commit()?;
        Ok(update)
    }
}
