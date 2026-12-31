//! Model starts need a durable task relationship. Polling/time is never a cause.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Repair {
    Intent(TicketId),
    Release(RequestId),
    Integration(u64),
}

impl Repair {
    fn aggregate(self) -> String {
        match self {
            Self::Intent(id) => format!("agent.repair.intent/{id}"),
            Self::Release(id) => format!("agent.repair.release/{id}"),
            Self::Integration(id) => format!("agent.repair.integration/{id}"),
        }
    }
    fn columns(self) -> (Option<String>, Option<String>, Option<u64>) {
        match self {
            Self::Intent(id) => (Some(id.to_string()), None, None),
            Self::Release(id) => (None, Some(id.to_string()), None),
            Self::Integration(id) => (None, None, Some(id)),
        }
    }
}

fn authorization(db: &Connection, cause: Repair) -> Result<Option<u64>> {
    Ok(db.query_row(
        "SELECT MAX(sequence) FROM events
        WHERE kind='agent.repair_authorized' AND aggregate_id=$1",
        [cause.aggregate()],
        |r| r.get(0),
    )?)
}

pub(super) fn authorize(tx: &Transaction<'_>, cause: Repair) -> Result<()> {
    // Called only by deliberate user-action endpoints, never by a scheduler.
    event(tx, "agent.repair_authorized", cause.aggregate(), &())
}

pub(super) fn available(db: &Connection, cause: Repair) -> Result<bool> {
    // An unresolved integration is itself a durable work order. Its subsequent
    // conflict-resolution turns do not need another user authorization.
    if continuing_repair(cause) {
        return Ok(true);
    }
    let (ticket, release, integration) = cause.columns();
    let recorded = db
        .query_row(
            "SELECT authorization_sequence FROM agent_repair_attempts
        WHERE ticket_id=$1 OR release_id=$2 OR integration=$3 ORDER BY id DESC LIMIT 1",
            params![ticket, release, integration],
            |r| r.get::<_, Option<u64>>(0),
        )
        .optional()?;
    Ok(repair_available(authorization(db, cause)?, recorded))
}

fn repair_available(authorization: Option<u64>, recorded: Option<Option<u64>>) -> bool {
    recorded.is_none_or(|used| used != authorization)
}

fn continuing_repair(cause: Repair) -> bool {
    matches!(cause, Repair::Integration(_))
}

pub(super) fn claim(tx: &Transaction<'_>, cause: Repair, command: CommandId) -> Result<()> {
    let (ticket, release, integration) = cause.columns();
    if tx.execute("INSERT INTO agent_repair_attempts(command_id,ticket_id,release_id,integration,authorization_sequence)
        VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
        params![command.to_string(),ticket,release,integration,authorization(tx,cause)?])? != 1 {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

pub(super) fn primary_role(role: &str, read_only: bool) -> bool {
    !read_only && matches!(role, "" | "implementer" | "direct" | "release-agent")
}

pub(super) fn question_source(role: &str) -> bool {
    primary_role(role, false) || matches!(role, "reviewer" | MERGER_ROLE)
}

pub(super) fn postprocessing_sql(source: &str) -> String {
    format!("SELECT EXISTS(SELECT 1 FROM commands primary_command
        JOIN command_agents primary_agent ON primary_agent.command_id=primary_command.id
        WHERE primary_command.id={source} AND primary_command.state='succeeded' AND NOT primary_agent.read_only
        AND primary_agent.role IN ('','implementer','direct','release-agent')
        AND NOT EXISTS(SELECT 1 FROM supervisor_evaluations e WHERE e.followup_command_id=primary_command.id)
        AND NOT EXISTS(SELECT 1 FROM agent_repair_attempts repair WHERE repair.command_id=primary_command.id)
        AND (EXISTS(SELECT 1 FROM stream_tickets linked JOIN tickets t ON t.id=linked.ticket_id
            WHERE linked.stream_id=primary_command.stream_id AND NOT t.draft AND factory_intent_lifecycle(t.status)='done'
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))
            OR EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=primary_command.stream_id AND NOT d.deleted)
            OR EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=primary_command.id AND e.kind='agent.user_requested')))")
}

pub(super) fn postprocessing_source(db: &Connection, command: CommandId) -> Result<bool> {
    Ok(
        db.query_row(&postprocessing_sql("$1"), [command.to_string()], |r| {
            r.get(0)
        })?,
    )
}

pub(super) fn memory_source(db: &Connection, command: CommandId) -> Result<bool> {
    // Delivery may wrap the original Implementer. Never memorize the output of
    // a Memorizer, Supervisor or automatic project maintenance as a new task.
    let source = db
        .query_row(
            "SELECT COALESCE(a.merge_source,c.id) FROM commands c
        JOIN command_agents a ON a.command_id=c.id WHERE c.id=$1",
            [command.to_string()],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    match source {
        Some(source) => {
            postprocessing_source(db, source.parse().map_err(|_| StoreError::Internal)?)
        }
        None => Ok(false),
    }
}

pub(super) fn permitted(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<bool> {
    if command.kind != CommandKind::RunAgent {
        return Ok(true);
    }
    let Some(spec) = &command.agent_spec else {
        return Ok(false);
    };
    let id = command.id.to_string();
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_policy_stops WHERE command_id=$1)",
        [&id],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(false);
    }
    permitted_role(tx, command.id, &spec.role, Some(command))
}

// Both callers have excluded policy stops in this transaction. Only Merger
// authorization depends on the prompt, workspace and publication lineage.
fn permitted_role(
    tx: &Transaction<'_>,
    command_id: CommandId,
    role: &str,
    loaded: Option<&RunnerCommand>,
) -> Result<bool> {
    let id = command_id.to_string();
    let sql=match role {
        ""|"implementer"|"direct" => "SELECT
            NOT EXISTS(SELECT 1 FROM supervisor_evaluations WHERE followup_command_id=$1)
            AND (EXISTS(SELECT 1 FROM events WHERE aggregate_id=$1 AND kind='agent.user_requested')
                OR EXISTS(SELECT 1 FROM commands c JOIN directs d ON d.stream_id=c.stream_id
                    WHERE c.id=$1 AND NOT d.deleted AND d.state<>'archived')
                OR EXISTS(SELECT 1 FROM commands c JOIN stream_tickets linked ON linked.stream_id=c.stream_id
                    JOIN tickets t ON t.id=linked.ticket_id WHERE c.id=$1 AND NOT t.draft
                    AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                    AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)))",
        "reviewer"=>"SELECT EXISTS(SELECT 1 FROM validations v JOIN tickets t ON t.id=v.ticket_id
            WHERE v.reviewer_id=$1 AND NOT t.draft AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))",
        "orchestrator"=>"SELECT EXISTS(SELECT 1 FROM task_routing WHERE command_id=$1)
            OR EXISTS(SELECT 1 FROM task_title_runs WHERE command_id=$1)
            OR EXISTS(SELECT 1 FROM workspace_recoveries e JOIN agent_repair_attempts repair
                ON repair.command_id=e.controller_id AND repair.ticket_id=e.ticket_id WHERE e.controller_id=$1)",
        "orchestrator-question"=>{
            let source=tx.query_row("SELECT q.command_id FROM question_evaluations e
                JOIN questions q ON q.id=e.question_id WHERE e.command_id=$1",
                [&id],|r|r.get::<_,String>(0)).optional()?;
            let Some(source)=source else {return Ok(false);};
            let target=super::command_storage::load(tx,source.parse().map_err(|_|StoreError::Internal)?)?;
            return Ok(target.agent_spec.as_ref().is_some_and(|spec|question_source(&spec.role))
                && permitted(tx,&target)?);
        }
        "memorizer"=>{
            let source=tx.query_row("SELECT source_command_id FROM memory_evaluations WHERE command_id=$1",
                [&id],|r|r.get::<_,String>(0)).optional()?;
            return match source {Some(source)=>memory_source(tx,source.parse().map_err(|_|StoreError::Internal)?),None=>Ok(false)};
        }
        "supervisor"=>{
            let source=tx.query_row("SELECT target_command_id FROM supervisor_evaluations e WHERE command_id=$1
                AND NOT EXISTS(SELECT 1 FROM supervisor_evaluations old
                    WHERE old.target_command_id=e.target_command_id AND old.rowid<e.rowid)",
                [&id],|r|r.get::<_,String>(0)).optional()?;
            return match source {Some(source)=>postprocessing_source(tx,source.parse().map_err(|_|StoreError::Internal)?),None=>Ok(false)};
        }
        MERGER_ROLE=>{
            let fetched;
            let command=match loaded {
                Some(command)=>command,
                None=>{
                    fetched=super::command_storage::load(tx,command_id)?;
                    &fetched
                }
            };
            let Some(spec)=command.agent_spec.as_ref() else {return Ok(false);};
            if factory_protocol::project_sync::is_checkout_repair(command) {
                return super::checkout_repairs::permitted(tx,command);
            }
            if direct_merge_source(command).is_some()
                || spec.prompt.starts_with(MERGE_PARENT_PREFIX) {
                if super::merger::reviewed_source(tx,command)?.is_some() {return Ok(true);}
                let parent=spec.prompt.lines().next().and_then(|line|line.strip_prefix(MERGE_PARENT_PREFIX))
                    .and_then(|id|id.parse::<CommandId>().ok());
                if let Some(parent)=parent {
                    let source=super::command_storage::load(tx,parent)?;
                    let owner=super::work::stream(tx,source.stream_id)?;
                    return Ok(owner.id==command.stream_id && super::merger::owns_conflict(&source,&owner)
                        && tx.query_row("SELECT EXISTS(SELECT 1 FROM agent_repair_attempts WHERE command_id=$1)",
                            [&id],|r|r.get::<_,bool>(0))?);
                }
                return Ok(false);
            }
            if let Some((integration,base,source))=personal_merger(command) {
                return Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM project_integrations i
                    WHERE i.sequence=$1 AND i.merger_command=$4
                    AND ($5 OR (i.base_oid=$2 AND COALESCE(i.resolution_oid,i.oid)=$3
                        AND (i.status='conflict' OR (i.status='proposed' AND EXISTS(
                            SELECT 1 FROM project_validation_runs v
                                JOIN project_integrations checked ON checked.sequence=v.integration
                                WHERE checked.project_id=i.project_id
                                AND v.commit_oid=i.resolution_oid AND v.repair_command=$4
                                AND v.state IN ('failed','script_error'))))))
                    AND EXISTS(SELECT 1 FROM agent_repair_attempts repair WHERE repair.integration=i.sequence AND repair.command_id=$4))",
                    params![integration,base,source,id,command.state==CommandState::Accepted],|r|r.get(0))?);
            }
            if project_merger_base(command).is_some() {
                return Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM agent_repair_attempts attempt
                    JOIN project_releases r ON r.id=attempt.release_id
                    WHERE attempt.command_id=$1 AND r.status='failed' AND r.failure_kind='product')",
                    [&id],|r|r.get(0))?);
            }
            return Ok(false);
        }
        _=>return Ok(false),
    };
    Ok(tx.query_row(sql, [id], |r| r.get(0))?)
}

pub(super) fn stop(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let reason="Automatischer Agentenlauf beendet: kein freigegebener auftragsbezogener Auslöser. Arbeitsstand und Verlauf bleiben erhalten.";
    stop_with_reason(tx, command, reason)
}

pub(super) fn stop_with_reason(
    tx: &Transaction<'_>,
    command: &RunnerCommand,
    reason: &str,
) -> Result<()> {
    if tx.execute(
        "INSERT INTO agent_policy_stops(command_id,reason) VALUES($1,$2) ON CONFLICT DO NOTHING",
        params![command.id.to_string(), reason],
    )? == 0
    {
        return Ok(());
    }
    event(tx, "agent.policy_stopped", command.id.to_string(), &reason)?;
    super::questions::close(tx, command.id)?;
    if command.state == CommandState::Pending {
        let mut command = command.clone();
        command.state = CommandState::Failed;
        let progress = AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Interrupted,
            summary: reason.into(),
        };
        command.agent_progress = Some(progress.clone());
        command.result = Some(CommandOutput::Agent { agent: progress });
        super::work::save_command(tx, &command, "failed")?;
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE stream_id=$1 AND id<>$2
            AND state IN ('pending','accepted'))",
            params![command.stream_id.to_string(), command.id.to_string()],
            |r| r.get::<_, bool>(0),
        )? {
            let mut owner = super::work::stream(tx, command.stream_id)?;
            super::work::save_stream(tx, &mut owner, StreamState::Blocked)?;
        }
    } else if command.runner_id == super::factory_merger::actor() {
        tx.execute(
            "INSERT INTO session_interrupts(request_id,command_id) VALUES($1,$2)",
            params![RequestId::new().to_string(), command.id.to_string()],
        )?;
        super::session_prompt_queue::notify_interrupt(tx, command.runner_id)?;
    } else {
        super::tasks::stop_closed_command(tx, command.clone())?;
    }
    tx.wake_command_on_commit(command.runner_id, command.id);
    Ok(())
}

pub(super) fn retire_untriggered(
    db: &mut Connection<'_>,
    project: Option<ProjectId>,
) -> Result<()> {
    // A question evaluator reads its parent while completion can visit the
    // same pair in reverse. Never lock the project's active graph for a scan.
    let tx = db.read_transaction()?;
    let scope = crate::background::project_scope(project, "s.project_id");
    let commands = tx
        .prepare(&format!(
            "SELECT c.id,a.role FROM commands c JOIN command_agents a ON a.command_id=c.id
        JOIN streams s ON s.id=c.stream_id
        WHERE {scope} AND c.state IN ('pending','accepted') AND c.kind='run_agent'
        AND NOT EXISTS(SELECT 1 FROM agent_policy_stops stopped WHERE stopped.command_id=c.id)
        ORDER BY c.rowid"
        ))?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?
                    .parse::<CommandId>()
                    .map_err(|_| pg::Error::Conversion)?,
                row.get::<_, String>(1)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut candidates = Vec::new();
    for (id, role) in commands {
        if !permitted_role(&tx, id, &role, None)? {
            candidates.push(id);
        }
    }
    drop(tx);
    for id in candidates {
        let tx = db.transaction()?;
        let command = super::command_storage::load(&tx, id)?;
        if matches!(
            command.state,
            CommandState::Pending | CommandState::Accepted
        ) && !permitted(&tx, &command)?
        {
            stop(&tx, &command)?;
        }
        tx.commit()?;
    }
    Ok(())
}

impl Store {
    pub fn factory_agent_policy_stop(&self, id: CommandId) -> Result<Option<String>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db
            .query_row(
                "SELECT reason FROM agent_policy_stops WHERE command_id=$1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn factory_agent_start_permitted(&self, id: CommandId) -> Result<bool> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = connection.transaction()?;
        let command = super::command_storage::load(&tx, id)?;
        let allowed = permitted(&tx, &command)?;
        if !allowed {
            stop(&tx, &command)?;
        }
        tx.commit()?;
        Ok(allowed)
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/agent_policy/support/stateless_postprocessing_never_treats_auxiliary_agents_as_new_work.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/agent_policy/support/stateless_unresolved_integrations_are_not_limited_to_one_agent_turn.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/agent_policy/support/stateless_repair_budget_survives_reload_and_requires_a_new_user_authorization.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/agent_policy/support/stateless_repair_identity_is_bound_to_the_source_not_the_agent.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/agent_policy/support/stateless_agent_policy_events_have_closed_replay_contracts.rs"));
