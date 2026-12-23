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

#[test]
fn stateless_engineer_retirement_revokes_grants_and_queues_without_deleting_history() {
    let sql = include_str!("../../postgres/161_retire_engineer.sql");
    for table in ["settings_value_consumers", "settings_value_run_grants",
        "session_prompt_queue", "direct_pending_turns"] {
        assert!(sql.contains(&format!("DELETE FROM {table}")));
    }
    for table in ["commands", "archive_messages", "projects", "project_releases", "directs"] {
        assert!(!sql.contains(&format!("DELETE FROM {table}")));
    }
    assert!(sql.contains("UPDATE directs SET state='archived' WHERE release_agent"));
    let retirement = include_str!("retired_engineer.rs").split("#[test]").next().unwrap();
    assert!(retirement.contains("agent_policy::stop_with_reason"));
    let router = include_str!("../lib.rs");
    for path in ["/engineer-runtime/{runner}/{command}", "/v1/projects/{id}/project-engineer",
        "/v1/projects/{id}/release-agent", "/v1/projects/{id}/agents/engineer/reset"] {
        assert!(!router.contains(&format!(".route(\"{path}\"")));
    }
    assert!(!factory_protocol::settings_values::AGENTS.contains(&"release-agent"));
}

#[test]
fn stateless_retired_engineer_has_no_publication_or_session_revival_workers() {
    for (source, functions) in [
        (include_str!("project_checks.rs"), &[
            "pending_engineer_publications", "engineer_publication_needed", "engineer_release_request",
            "engineer_publication", "engineer_publication_at_source", "engineer_publication_error",
            "publish_engineer", "record_engineer_publication",
        ][..]),
        (include_str!("directs.rs"), &["retire_deleted_engineer_context", "reset_engineer_session"][..]),
        (include_str!("directs/logic.rs"), &["engineer_checkout", "publication_source_matches"][..]),
        (include_str!("project_agents.rs"), &["engineer_deletion"][..]),
        (include_str!("../../../factory-runner/src/project_checks.rs"), &["publish_engineer"][..]),
        (include_str!("releases.rs"), &["checkout"][..]),
    ] {
        for function in functions {
            assert!(!source.contains(&format!("fn {function}(")), "Retired worker {function} must not be reintroduced");
        }
    }
}
