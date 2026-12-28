use super::*;
use factory_protocol::{directs::*, models::ModelSelection};
use std::collections::BTreeMap;

pub(super) fn model(db: &Connection, root: CommandId) -> Result<Option<ModelSelection>> {
    Ok(db.query_row("SELECT access_id,model_id FROM session_model_overrides WHERE root_id=$1",
        [root.to_string()], |r| Ok(ModelSelection { access_id:r.get(0)?, model_id:r.get(1)? })).optional()?)
}

pub(super) fn models(db: &Connection, roots: Option<Vec<String>>) -> Result<BTreeMap<CommandId, ModelSelection>> {
    let sql = "SELECT root_id,access_id,model_id FROM session_model_overrides";
    let row = |r: &pg::Row| Ok((r.get::<_, String>(0)?, ModelSelection {
        access_id: r.get(1)?, model_id: r.get(2)?,
    }));
    let rows = if let Some(roots) = roots {
        db.prepare(&format!("{sql} WHERE root_id=ANY($1::text[])"))?
            .query_map([roots], row)?.collect::<pg::Result<Vec<_>>>()?
    } else {
        db.prepare(sql)?.query_map([], row)?.collect::<pg::Result<Vec<_>>>()?
    };
    rows.into_iter().map(|(root, model)| Ok((root.parse().map_err(|_| StoreError::Internal)?, model))).collect()
}

fn selected_model(spec: &AgentSpec, selected: Option<ModelSelection>) -> ModelSelection {
    selected.unwrap_or_else(|| ModelSelection {
        access_id: spec.profile.provider_id.clone(), model_id: spec.profile.model_id.clone(),
    })
}

/// Continuing a native session preserves its current model, not the Intent's
/// original assignment pin. A user-selected session override takes precedence.
pub(super) fn continuation_model(db: &Connection, command: &RunnerCommand) -> Result<ModelSelection> {
    let spec = command.agent_spec.as_ref().ok_or(StoreError::WorkConflict)?;
    Ok(selected_model(spec, model(db, command.session_root())?))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/session_options/support/stateless_rework_preserves_yolo_702_session_model_instead_of_original_intent_pin.rs"));

fn optional(db: &Connection, root: CommandId) -> Result<Option<Vec<String>>> {
    if !db.query_row("SELECT EXISTS(SELECT 1 FROM session_mcp_overrides WHERE root_id=$1)",
        [root.to_string()], |r| r.get::<_, bool>(0))? { return Ok(None); }
    Ok(Some(db.prepare("SELECT mcp_id FROM session_optional_mcps WHERE root_id=$1 ORDER BY mcp_id")?
        .query_map([root.to_string()], |r| r.get(0))?.collect::<pg::Result<Vec<_>>>()?))
}

pub(super) fn mcps(db: &Connection, root: CommandId, project: ProjectId) -> Result<Option<McpProfile>> {
    let Some(mut ids) = optional(db,root)? else { return Ok(None); };
    // Revoking a project grant also removes it from subsequent turns in an
    // existing session, without blocking the next prompt on an obsolete ID.
    let granted = super::mcp::project(db,project)?.optional;
    ids.retain(|id| granted.contains(id));
    Ok(Some(super::mcp::resolve(db,project,&ids)?))
}

fn context(tx: &Transaction<'_>, root: CommandId) -> Result<(RunnerCommand, Workstream)> {
    if let Some(direct) = super::workflow_storage::direct_by_root(tx, root)? {
        super::workflow_storage::load_direct(tx, direct.id)?;
        if direct.state == DirectState::Archived { return Err(StoreError::WorkConflict); }
        let owner = super::work::stream(tx,direct.stream_id.ok_or(StoreError::WorkConflict)?)?;
        let command = super::work::command(tx,direct.current_command_id.ok_or(StoreError::WorkConflict)?,owner.runner_id,owner.ownership_epoch)?;
        if command.session_root() != root || super::sessions::closed(tx,root)? { return Err(StoreError::WorkConflict); }
        Ok((command,owner))
    } else if let Some(command) = super::command_storage::select(tx,"SELECT c.id FROM project_mergers m
        JOIN active_projects p ON p.id=m.project_id
        JOIN commands c ON c.id=m.command_id JOIN command_agents a ON a.command_id=c.id
        WHERE COALESCE(a.continuation_root,c.id)=$1 AND c.runner_id=$2",
        params![root.to_string(),FACTORY_EXECUTOR_ID])?.pop() {
        let owner = super::work::stream(tx, command.stream_id)?;
        if super::sessions::closed(tx,root)? { return Err(StoreError::WorkConflict); }
        Ok((command,owner))
    } else {
        let (command,owner,ticket) = super::manual_sessions::context(tx,root)?;
        if ticket.status.blocks_implementation_prompt() || super::manual_sessions::has_deferred(tx,root)? {
            return Err(StoreError::WorkConflict);
        }
        Ok((command,owner))
    }
}

fn options(tx: &Connection, command: &RunnerCommand, project: ProjectId) -> Result<SessionOptions> {
    let spec = command.agent_spec.as_ref().ok_or(StoreError::WorkConflict)?;
    let root = command.session_root();
    let grants = super::mcp::project(tx,project)?;
    let optional_mcps = match optional(tx,root)? {
        Some(ids) => ids.into_iter().filter(|id|grants.optional.contains(id)).collect(),
        None => grants.optional.into_iter().filter(|id|
            spec.local_mcps.iter().any(|m| m.id == *id) || spec.remote_mcps.iter().any(|m| m.id == *id)).collect(),
    };
    Ok(SessionOptions {
        model: continuation_model(tx, command)?,
        optional_mcps,
        mcp_editable: !spec.read_only && !spec.discussion && spec.role != MERGER_ROLE,
    })
}

impl Store {
    pub fn session_options(&self, root: CommandId) -> Result<SessionOptions> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let (command,owner) = context(&tx,root)?;
        options(&tx,&command,owner.project_id)
    }

    pub fn set_session_options(&self, root: CommandId, body: SetSessionOptions, supported: &[RunnerId]) -> Result<bool> {
        self.mutate(body.request_id,&format!("session.options/{root}"),&body,|tx| {
            let (command, owner) = context(tx,root)?;
            if !super::manual_sessions::idle(tx,&command)? {
                return Err(StoreError::Invalid("Warte, bis der laufende OpenCode-Turn beendet ist."));
            }
            if owner.runner_id != super::factory_merger::actor() && !supported.contains(&owner.runner_id) {
                return Err(StoreError::Invalid("The session runner is offline or does not support session settings"));
            }
            match &body.change {
                SessionOptionChange::Model(model) => {
                    super::models::require_available(tx,model)?;
                    super::models::require_runner(tx,owner.runner_id,&model.access_id)?;
                    tx.execute("INSERT INTO session_model_overrides(root_id,access_id,model_id) VALUES($1,$2,$3)
                        ON CONFLICT(root_id) DO UPDATE SET access_id=EXCLUDED.access_id,model_id=EXCLUDED.model_id",
                        params![root.to_string(),model.access_id,model.model_id])?;
                }
                SessionOptionChange::OptionalMcps(ids) => {
                    if !options(tx,&command,owner.project_id)?.mcp_editable {
                        return Err(StoreError::Invalid("This session does not allow MCP tools"));
                    }
                    super::mcp::resolve(tx,owner.project_id,ids)?;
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
