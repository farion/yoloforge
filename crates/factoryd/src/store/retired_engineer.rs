//! Upgrade cleanup only. Never opens, prepares or replays an Engineer session.
use super::*;

pub(super) fn retire(tx: &Transaction<'_>) -> Result<()> {
    let active = command_storage::select(tx, "SELECT c.id FROM commands c
        JOIN streams s ON s.id=c.stream_id LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE c.state IN ('pending','accepted') AND (a.role='release-agent'
            OR EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=s.id AND d.release_agent))", [])?;
    for mut command in active {
        let reason = "Projekt-Engineer entfernt. Für weitere Arbeit einen neuen Chat öffnen. Dateien und Verlauf bleiben erhalten.";
        if command.state == CommandState::Accepted {
            // Existing native executions must actually stop before their
            // command becomes terminal. Reuse the normal cancellation path.
            agent_policy::stop_with_reason(tx, &command, reason)?;
            continue;
        }
        questions::close(tx, command.id)?;
        tx.execute("INSERT INTO agent_policy_stops(command_id,reason) VALUES($1,$2) ON CONFLICT DO NOTHING",
            params![command.id.to_string(), reason])?;
        let progress = AgentProgress { session_id: command.session_id(),
            message_id: agent_message_id(command.id), phase: AgentPhase::Interrupted, summary: reason.into() };
        command.state = CommandState::Failed;
        command.agent_progress = Some(progress.clone());
        command.result = Some(if command.kind == CommandKind::PrepareWorkspace {
            CommandOutput::WorkspaceError { workspace_error: reason.into() }
        } else {
            CommandOutput::Agent { agent: progress }
        });
        work::save_command(tx, &command, "failed")?;
        let mut owner = work::stream(tx, command.stream_id)?;
        work::save_stream(tx, &mut owner, StreamState::Completed)?;
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/retired_engineer/support/stateless_engineer_retirement_revokes_grants_and_queues_without_deleting_history.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/retired_engineer/support/stateless_retired_engineer_has_no_publication_or_session_revival_workers.rs"));
