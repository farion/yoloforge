//! Retire superseded, unadmitted automatic evaluations without touching Intent work.
use super::*;

const OBSOLETE_ORCHESTRATORS: &str = "SELECT c.id FROM commands c
    JOIN streams s ON s.id=c.stream_id
    JOIN orchestrators current_controller ON current_controller.project_id=s.project_id AND current_controller.stream_id<>s.id
    JOIN command_agents a ON a.command_id=c.id
    LEFT JOIN command_progress progress ON progress.command_id=c.id
    LEFT JOIN command_recovery_actions recovery ON recovery.command_id=c.id
    WHERE c.kind='run_agent' AND a.role='orchestrator' AND a.read_only
      AND NOT a.discussion AND NOT a.manual_turn AND a.review_of IS NULL
      AND c.runner_id=s.runner_id AND c.ownership_epoch=s.ownership_epoch
      AND (c.state='pending' OR (c.state='accepted' AND progress.phase='unknown'
          AND recovery.action='wait_for_prompt_receipt'))
      AND NOT EXISTS(SELECT 1 FROM runtime_bindings b WHERE b.command_id=c.id)
      AND NOT EXISTS(SELECT 1 FROM validation_controllers v WHERE v.stream_id=s.id)
      AND NOT EXISTS(SELECT 1 FROM controls control WHERE control.stream_id=s.id AND control.state<>'released')
      AND NOT EXISTS(SELECT 1 FROM task_routing r JOIN tickets t ON t.id=r.ticket_id
          WHERE r.command_id=c.id AND NOT r.resolved AND NOT t.draft
            AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
      AND NOT EXISTS(SELECT 1 FROM task_title_runs r JOIN tickets t ON t.id=r.ticket_id
          WHERE r.command_id=c.id AND NOT r.resolved AND NOT t.draft
            AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
      AND NOT EXISTS(SELECT 1 FROM tickets t WHERE t.execution_command=c.id
          AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
      AND NOT EXISTS(SELECT 1 FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
          WHERE st.stream_id=s.id AND factory_intent_lifecycle(t.status) NOT IN ('done','cancelled'))
      AND (cardinality($1::text[])=0 OR c.id=ANY($1::text[]))
    ORDER BY c.rowid LIMIT 32 FOR UPDATE OF c,s";

pub(super) fn retire_superseded(tx: &Transaction<'_>,project:Option<ProjectId>) -> Result<()> {
    let query=OBSOLETE_ORCHESTRATORS.replacen("WHERE c.kind=",
        &format!("WHERE {} AND c.kind=",crate::background::project_scope(project,"s.project_id")),1);
    retire_commands(tx, super::command_storage::select(tx, &query,
        params![Vec::<String>::new()])?)
}

// Only read-only automatic evaluations can be retired after connection loss.
// Implementations, reviews, manual turns and user input retain their ownership.
const OFFLINE_EVALUATIONS: &str = "SELECT c.id FROM commands c
    JOIN streams s ON s.id=c.stream_id JOIN command_agents a ON a.command_id=c.id
    JOIN automatic_runner_contacts contact ON contact.runner_id=c.runner_id
    WHERE c.state IN ('pending','accepted') AND c.kind='run_agent'
      AND a.read_only AND NOT a.discussion AND NOT a.manual_turn AND a.review_of IS NULL
      AND a.role IN ('orchestrator','orchestrator-question','orchestrator-memory','supervisor','memorizer')
      AND c.runner_id=s.runner_id AND c.ownership_epoch=s.ownership_epoch
      AND contact.seen_ms<$1
      AND NOT EXISTS(SELECT 1 FROM live_automatic_runners live WHERE live.runner_id=c.runner_id AND live.seen_ms>=$1)
      AND NOT EXISTS(SELECT 1 FROM tickets t WHERE t.execution_command=c.id)
      AND NOT EXISTS(SELECT 1 FROM stream_tickets st WHERE st.stream_id=s.id)
    ORDER BY c.rowid LIMIT 32 FOR UPDATE OF c,s";

pub(super) fn retire_offline(tx: &Transaction<'_>, since: u64,project:Option<ProjectId>) -> Result<()> {
    let query=OFFLINE_EVALUATIONS.replacen("WHERE c.state",
        &format!("WHERE {} AND c.state",crate::background::project_scope(project,"s.project_id")),1);
    let commands = super::command_storage::select(tx, &query, params![since])?;
    for mut command in commands {
        let progress = AgentProgress {
            session_id: command.session_id(), message_id: agent_message_id(command.id),
            phase: AgentPhase::Interrupted,
            summary: "Automatische Auswertung nach Runner-Verbindungsverlust beendet. Das Ergebnis wird ohne erneuten Hintergrundlauf verarbeitet.".into(),
        };
        command.state = CommandState::Failed;
        command.agent_progress = Some(progress.clone());
        command.result = Some(CommandOutput::Agent { agent: progress });
        super::work::save_command(tx, &command, "failed")?;
    }
    Ok(())
}

pub(super) fn runner_online(tx: &Transaction<'_>, runner: RunnerId) -> Result<bool> {
    Ok(tx.query_row("SELECT EXISTS(SELECT 1 FROM live_automatic_runners
        WHERE runner_id=$1 AND seen_ms>=$2)", params![runner.to_string(),
            super::super::unix_ms().saturating_sub(30_000)], |r|r.get(0))?)
}

impl Store {
    /// Explicit operator repair uses exactly the scheduler's lifecycle guards.
    pub fn retire_superseded_orchestrators(&self, ids: &[CommandId], apply: bool) -> Result<Vec<CommandId>> {
        if ids.is_empty() || ids.len()>32 {return Err(StoreError::Invalid("Provide 1 to 32 command IDs"));}
        let mut db=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let commands=super::command_storage::select(&tx,OBSOLETE_ORCHESTRATORS,
            params![ids.iter().map(ToString::to_string).collect::<Vec<_>>()])?;
        if commands.len()!=ids.len() {return Err(StoreError::WorkConflict);}
        let selected=commands.iter().map(|c|c.id).collect();
        if apply {
            retire_commands(&tx,commands)?;
            tx.commit()?;
        }
        Ok(selected)
    }
}

fn retire_commands(tx: &Transaction<'_>, commands: Vec<RunnerCommand>) -> Result<()> {
    for mut command in commands {
        let progress = AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Interrupted,
            summary: "Orchestrator-Lauf durch aktuellen Projekt-Orchestrator ersetzt.".into(),
        };
        // This is cancellation of obsolete scheduling, never successful model output.
        command.state = CommandState::Failed;
        command.agent_progress = Some(progress.clone());
        command.result = Some(CommandOutput::Agent { agent: progress });
        super::work::save_command(tx, &command, "failed")?;
        tx.execute("DELETE FROM command_recovery_actions WHERE command_id=$1", [command.id.to_string()])?;
        let mut stream = super::work::stream(tx, command.stream_id)?;
        super::work::save_stream(tx, &mut stream, StreamState::Completed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_offline_failover_only_retires_automatic_read_only_evaluations() {
        for guard in ["a.read_only", "NOT a.discussion", "NOT a.manual_turn", "a.review_of IS NULL",
            "contact.seen_ms<$1", "live.seen_ms>=$1", "c.ownership_epoch=s.ownership_epoch",
            "t.execution_command=c.id", "st.stream_id=s.id", "FOR UPDATE OF c,s"] {
            assert!(OFFLINE_EVALUATIONS.contains(guard), "{guard}");
        }
        for role in ["'release-agent'", "'merger'", "'reviewer'", "'direct'"] {
            assert!(!OFFLINE_EVALUATIONS.contains(role), "{role}");
        }
    }

    #[test]
    fn stateless_retirement_is_limited_to_replaced_unadmitted_automatic_orchestrators() {
        for guard in ["current_controller.stream_id<>s.id", "a.role='orchestrator'", "a.read_only",
            "NOT a.discussion", "NOT a.manual_turn", "a.review_of IS NULL",
            "recovery.action='wait_for_prompt_receipt'", "runtime_bindings", "validation_controllers",
            "c.ownership_epoch=s.ownership_epoch", "stream_tickets",
            "task_routing", "task_title_runs", "NOT r.resolved",
            "factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')", "LIMIT 32"] {
            assert!(OBSOLETE_ORCHESTRATORS.contains(guard), "{guard}");
        }
        for forbidden in ["summary_utf8", "routing_note", "created_ms<", "json", "SELECT *"] {
            assert!(!OBSOLETE_ORCHESTRATORS.contains(forbidden), "{forbidden}");
        }
    }
}
