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
            Self::Intent(id)=>format!("agent.repair.intent/{id}"),
            Self::Release(id)=>format!("agent.repair.release/{id}"),
            Self::Integration(id)=>format!("agent.repair.integration/{id}"),
        }
    }
    fn columns(self) -> (Option<String>,Option<String>,Option<u64>) {
        match self {
            Self::Intent(id)=>(Some(id.to_string()),None,None),
            Self::Release(id)=>(None,Some(id.to_string()),None),
            Self::Integration(id)=>(None,None,Some(id)),
        }
    }
}

fn authorization(db: &Connection,cause: Repair) -> Result<Option<u64>> {
    Ok(db.query_row("SELECT MAX(sequence) FROM events
        WHERE kind='agent.repair_authorized' AND aggregate_id=$1",
        [cause.aggregate()],|r|r.get(0))?)
}

pub(super) fn authorize(tx: &Transaction<'_>,cause: Repair) -> Result<()> {
    // Called only by deliberate user-action endpoints, never by a scheduler.
    event(tx,"agent.repair_authorized",cause.aggregate(),&serde_json::json!({}))
}

pub(super) fn available(db: &Connection, cause: Repair) -> Result<bool> {
    let (ticket,release,integration)=cause.columns();
    Ok(!db.query_row("SELECT EXISTS(SELECT 1 FROM agent_repair_attempts
        WHERE (ticket_id=$1 OR release_id=$2 OR integration=$3)
            AND authorization_sequence IS NOT DISTINCT FROM $4::bigint)",
        params![ticket,release,integration,authorization(db,cause)?],|r|r.get::<_,bool>(0))?)
}

pub(super) fn claim(tx: &Transaction<'_>, cause: Repair, command: CommandId) -> Result<()> {
    let (ticket,release,integration)=cause.columns();
    if tx.execute("INSERT INTO agent_repair_attempts(command_id,ticket_id,release_id,integration,authorization_sequence)
        VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
        params![command.to_string(),ticket,release,integration,authorization(tx,cause)?])? != 1 {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

pub(super) fn primary_role(role: &str, read_only: bool) -> bool {
    !read_only && matches!(role,""|"direct"|"release-agent")
}

pub(super) fn postprocessing_sql(source: &str) -> String {
    format!("SELECT EXISTS(SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
        WHERE c.id={source} AND c.state='succeeded' AND NOT a.read_only
        AND a.role IN ('','direct','release-agent')
        AND NOT EXISTS(SELECT 1 FROM supervisor_evaluations e WHERE e.followup_command_id=c.id)
        AND (EXISTS(SELECT 1 FROM stream_tickets linked JOIN tickets t ON t.id=linked.ticket_id
            WHERE linked.stream_id=c.stream_id AND NOT t.draft AND factory_intent_lifecycle(t.status)='done'
            AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))
            OR EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=c.stream_id AND NOT d.deleted)))")
}

pub(super) fn postprocessing_source(db: &Connection, command: CommandId) -> Result<bool> {
    Ok(db.query_row(&postprocessing_sql("$1"),[command.to_string()],|r|r.get(0))?)
}

pub(super) fn memory_source(db: &Connection, command: CommandId) -> Result<bool> {
    // Delivery may wrap the original Implementer. Never memorize the output of
    // a Memorizer, Supervisor or automatic project maintenance as a new task.
    let source=db.query_row("SELECT COALESCE(a.merge_source,c.id) FROM commands c
        JOIN command_agents a ON a.command_id=c.id WHERE c.id=$1",
        [command.to_string()],|r|r.get::<_,String>(0)).optional()?;
    match source {
        Some(source)=>postprocessing_source(db,source.parse().map_err(|_|StoreError::Internal)?),
        None=>Ok(false),
    }
}

pub(super) fn permitted(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<bool> {
    if command.kind!=CommandKind::RunAgent {return Ok(true);}
    let Some(spec)=&command.agent_spec else {return Ok(false);};
    let id=command.id.to_string();
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM agent_policy_stops WHERE command_id=$1)",
        [&id],|r|r.get::<_,bool>(0))? {return Ok(false);}
    let sql=match spec.role.as_str() {
        ""|"direct"|"release-agent" => return Ok(!tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM supervisor_evaluations WHERE followup_command_id=$1)",
            [&id],|r|r.get::<_,bool>(0))?),
        "reviewer"=>"SELECT EXISTS(SELECT 1 FROM validations v JOIN tickets t ON t.id=v.ticket_id
            WHERE v.reviewer_id=$1 AND NOT t.draft AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))",
        "orchestrator"=>"SELECT EXISTS(SELECT 1 FROM task_routing WHERE command_id=$1)
            OR EXISTS(SELECT 1 FROM task_title_runs WHERE command_id=$1)
            OR EXISTS(SELECT 1 FROM workspace_recoveries WHERE controller_id=$1)",
        "orchestrator-question"=>"SELECT EXISTS(SELECT 1 FROM question_evaluations e
            JOIN questions q ON q.id=e.question_id WHERE e.command_id=$1)",
        "memorizer"=>{
            let source=tx.query_row("SELECT source_command_id FROM memory_evaluations WHERE command_id=$1",
                [&id],|r|r.get::<_,String>(0)).optional()?;
            return match source {Some(source)=>memory_source(tx,source.parse().map_err(|_|StoreError::Internal)?),None=>Ok(false)};
        }
        "supervisor"=>{
            let source=tx.query_row("SELECT target_command_id FROM supervisor_evaluations WHERE command_id=$1",
                [&id],|r|r.get::<_,String>(0)).optional()?;
            return match source {Some(source)=>postprocessing_source(tx,source.parse().map_err(|_|StoreError::Internal)?),None=>Ok(false)};
        }
        MERGER_ROLE=>{
            if direct_merge_source(command).is_some()
                || spec.prompt.starts_with(MERGE_PARENT_PREFIX) {
                return Ok(super::merger::reviewed_source(tx,command)?.is_some());
            }
            if let Some((integration,base,source))=personal_merger(command) {
                return Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM project_integrations i
                    WHERE i.sequence=$1 AND i.base_oid=$2 AND COALESCE(i.resolution_oid,i.oid)=$3
                    AND i.status='conflict' AND i.merger_command=$4
                    AND EXISTS(SELECT 1 FROM agent_repair_attempts repair WHERE repair.integration=i.sequence AND repair.command_id=$4))",
                    params![integration,base,source,id],|r|r.get(0))?);
            }
            if project_merger_base(command).is_some() {
                return Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM project_engineer_requests q
                    JOIN project_releases r ON r.id=q.release_id JOIN agent_repair_attempts attempt ON attempt.release_id=r.id
                    WHERE q.command_id=$1 AND attempt.command_id=$1 AND r.status='failed' AND r.failure_kind='product')",
                    [&id],|r|r.get(0))?);
            }
            return Ok(false);
        }
        _=>return Ok(false),
    };
    Ok(tx.query_row(sql,[id],|r|r.get(0))?)
}

pub(super) fn stop(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let reason="Automatischer Agentenlauf beendet: kein freigegebener auftragsbezogener Auslöser. Arbeitsstand und Verlauf bleiben erhalten.";
    if tx.execute("INSERT INTO agent_policy_stops(command_id,reason) VALUES($1,$2) ON CONFLICT DO NOTHING",
        params![command.id.to_string(),reason])?==0 {return Ok(());}
    event(tx,"agent.policy_stopped",command.id.to_string(),&serde_json::json!({"reason":reason}))?;
    super::questions::close(tx,command.id)?;
    if command.state==CommandState::Pending {
        let mut command=command.clone();
        command.state=CommandState::Failed;
        let progress=AgentProgress {session_id:command.session_id(),message_id:agent_message_id(command.id),
            phase:AgentPhase::Interrupted,summary:reason.into()};
        command.agent_progress=Some(progress.clone());
        command.result=Some(CommandOutput::Agent {agent:progress});
        super::work::save_command(tx,&command,"failed")?;
    } else if command.runner_id==super::factory_merger::actor() {
        tx.execute("INSERT INTO session_interrupts(request_id,command_id) VALUES($1,$2)",
            params![RequestId::new().to_string(),command.id.to_string()])?;
    } else {
        super::tasks::stop_closed_command(tx,command.clone())?;
    }
    Ok(())
}

pub(super) fn retire_untriggered(tx: &Transaction<'_>) -> Result<()> {
    let commands=super::command_storage::select(tx,"SELECT c.id FROM commands c JOIN command_agents a ON a.command_id=c.id
        WHERE c.state IN ('pending','accepted') AND c.kind='run_agent'
        AND a.role NOT IN ('','direct','release-agent')
        AND NOT EXISTS(SELECT 1 FROM agent_policy_stops stopped WHERE stopped.command_id=c.id)
        ORDER BY c.rowid LIMIT 128",[])?;
    for command in commands {
        if !permitted(tx,&command)? {stop(tx,&command)?;}
    }
    Ok(())
}

impl Store {
    pub fn factory_agent_policy_stop(&self, id: CommandId) -> Result<Option<String>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(db.query_row("SELECT reason FROM agent_policy_stops WHERE command_id=$1",
            [id.to_string()],|r|r.get(0)).optional()?)
    }
    pub fn factory_agent_start_permitted(&self, id: CommandId) -> Result<bool> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=connection.transaction()?;
        let command=super::command_storage::load(&tx,id)?;
        let allowed=permitted(&tx,&command)?;
        if !allowed {stop(&tx,&command)?;}
        tx.commit()?;
        Ok(allowed)
    }
}

#[test]
fn stateless_postprocessing_never_treats_auxiliary_agents_as_new_work() {
    for role in ["","direct","release-agent"] {assert!(primary_role(role,false));assert!(!primary_role(role,true));}
    for role in ["supervisor","memorizer","merger","reviewer","orchestrator","orchestrator-question"] {
        assert!(!primary_role(role,false));
    }
}
