use super::*;
use serde_json::json;

fn implementation(phase: AgentPhase, summary: &str) -> RunnerCommand {
    let mut command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"succeeded", "created_unix_ms":1,
        "agent_spec":{"role":"implementer", "defer_publication":true,
            "prompt":"Complete the original requirement", "profile":ExecutionProfile::default()}
    }))
    .unwrap();
    command.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase,
            summary: summary.into(),
        },
    });
    command
}

#[test]
fn worker_session_lost_is_not_a_success_or_permission_to_replay_a_stopped_session() {
    let mut command = implementation(AgentPhase::Failed, WORKER_SESSION_LOST);
    command.state = CommandState::Failed;
    command.workspace_spec = Some(WorkspaceSpec {
        project_id: ProjectId::new(),
        branch: "retained".into(),
        base_branch: "main".into(),
        setup: None,
        target_git: None,
        checkpoint: None,
    });
    assert!(worker_session_lost(&command.result));
    assert!(worker_session_recovery_scope(&command));
    assert!(!implementation_complete(&command));
    assert!(!review_handoff_ready(&command));
    assert!(
        !resumable_interrupted_implementation(&command),
        "The absent ID must not be continued"
    );
    for phase in [
        AgentPhase::Starting,
        AgentPhase::Running,
        AgentPhase::WaitingInput,
        AgentPhase::Finalizing,
        AgentPhase::Unknown,
        AgentPhase::Succeeded,
        AgentPhase::Interrupted,
    ] {
        assert!(!worker_session_lost(
            &implementation(phase, WORKER_SESSION_LOST).result
        ));
    }
    for field in 0..5 {
        let mut other = command.clone();
        let spec = other.agent_spec.as_mut().unwrap();
        match field {
            0 => spec.role = "reviewer".into(),
            1 => spec.read_only = true,
            2 => spec.manual_turn = true,
            3 => spec.discussion = true,
            _ => other.workspace_spec = None,
        }
        assert!(!worker_session_recovery_scope(&other));
    }
}

#[test]
fn snapshot_availability_never_completes_an_interrupted_implementation() {
    for unchanged in [false, true] {
        let report = format!(
            "{PUBLICATION_PREPARED_PREFIX}\n{}{SESSION_STOPPED_PREFIX}\nUseful partial work",
            if unchanged {
                format!("{NO_GIT_CHANGES_MARKER}\n")
            } else {
                String::new()
            }
        );
        for phase in [
            AgentPhase::Failed,
            AgentPhase::Interrupted,
            AgentPhase::Succeeded,
        ] {
            let mut command = implementation(phase, &report);
            assert!(
                !implementation_complete(&command),
                "Legacy snapshot success must not reach Review"
            );
            assert!(!review_handoff_ready(&command));
            let Some(CommandOutput::Agent { agent }) = &command.result else {
                unreachable!()
            };
            assert!(
                !agent_execution_succeeded(agent),
                "Do not snapshot or publish an unfinished execution"
            );
            assert!(session_stopped_without_result(&command.result));
            normalize_implementation_result(command.result.as_mut().unwrap());
            command.state = CommandState::Failed;
            assert!(resumable_interrupted_implementation(&command));
            let normalized = command.result.clone();
            normalize_implementation_result(command.result.as_mut().unwrap());
            assert_eq!(
                command.result, normalized,
                "Result redelivery is idempotent"
            );
            let Some(CommandOutput::Agent { agent }) = &command.result else {
                unreachable!()
            };
            assert_eq!(agent.summary, report, "Retain the exact original report");
            assert_eq!(agent.phase, AgentPhase::Failed);
            let restored: RunnerCommand =
                serde_json::from_slice(&serde_json::to_vec(&command).unwrap()).unwrap();
            assert!(
                resumable_interrupted_implementation(&restored),
                "Recovery survives restart"
            );
            assert!(!implementation_complete(&restored));
        }
    }
}

#[test]
fn legacy_result_normalization_cannot_finalize_an_active_observation() {
    let report = format!("{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}\nPartial work");
    for phase in [
        AgentPhase::Starting,
        AgentPhase::Running,
        AgentPhase::WaitingInput,
        AgentPhase::Unknown,
        AgentPhase::Finalizing,
    ] {
        let mut command = implementation(phase, &report);
        let before = command.result.clone();
        normalize_implementation_result(command.result.as_mut().unwrap());
        assert_eq!(command.result, before);
    }
    let mut command = implementation(AgentPhase::Succeeded, PROVIDER_INTERRUPTED_SUMMARY);
    normalize_implementation_result(command.result.as_mut().unwrap());
    command.state = CommandState::Failed;
    assert!(resumable_interrupted_implementation(&command));
    let Some(CommandOutput::Agent { agent }) = command.result else {
        unreachable!()
    };
    assert_eq!(agent.summary, PROVIDER_INTERRUPTED_SUMMARY);
}

#[test]
fn execution_completion_and_snapshot_retry_are_independent() {
    for summary in [
        "Implemented and tested",
        PUBLICATION_PREPARED_PREFIX,
        PUBLICATION_BLOCKED_PREFIX,
    ] {
        let mut command = implementation(AgentPhase::Succeeded, summary);
        assert!(implementation_complete(&command));
        assert_eq!(
            review_handoff_ready(&command),
            summary == PUBLICATION_PREPARED_PREFIX
        );
        assert_eq!(
            review_snapshot_retry_pending(&command),
            summary == PUBLICATION_BLOCKED_PREFIX
        );
        assert!(
            !resumable_interrupted_implementation(&command),
            "Do not rerun a completed implementation for a Git failure"
        );
        command.state = CommandState::Accepted;
        assert!(
            !implementation_complete(&command),
            "Result delivery must settle before Review"
        );
        assert!(!review_handoff_ready(&command));
    }
    for phase in [
        AgentPhase::Starting,
        AgentPhase::Running,
        AgentPhase::WaitingInput,
        AgentPhase::Finalizing,
        AgentPhase::Unknown,
        AgentPhase::Failed,
        AgentPhase::Interrupted,
    ] {
        assert!(!implementation_complete(&implementation(
            phase,
            "Positive interim report"
        )));
    }
}

#[test]
fn automatic_continuation_keeps_input_and_technical_failures_distinct() {
    let mut command = implementation(AgentPhase::Failed, PROVIDER_INTERRUPTED_SUMMARY);
    command.state = CommandState::Failed;
    for role in ["", "implementer"] {
        command.agent_spec.as_mut().unwrap().role = role.into();
        assert!(resumable_interrupted_implementation(&command));
    }
    command.agent_spec.as_mut().unwrap().read_only = true;
    assert!(!resumable_interrupted_implementation(&command));
    command.agent_spec.as_mut().unwrap().read_only = false;
    for role in ["reviewer", MERGER_ROLE, "direct"] {
        command.agent_spec.as_mut().unwrap().role = role.into();
        assert!(!resumable_interrupted_implementation(&command));
    }
    for (phase, summary) in [
        (AgentPhase::WaitingInput, "User answer required"),
        (AgentPhase::Interrupted, "Explicit user stop"),
        (AgentPhase::Failed, "Authentication failed"),
    ] {
        let mut command = implementation(phase, summary);
        command.state = CommandState::Failed;
        assert!(!resumable_interrupted_implementation(&command));
    }
}

#[test]
fn execution_activity_ends_without_archive_markers() {
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        for phase in [
            AgentPhase::Starting,
            AgentPhase::Running,
            AgentPhase::WaitingInput,
            AgentPhase::Finalizing,
            AgentPhase::Succeeded,
            AgentPhase::Failed,
            AgentPhase::Interrupted,
        ] {
            let mut command = implementation(phase, "");
            command.state = state;
            command.agent_progress = match command.result.take() {
                Some(CommandOutput::Agent { agent }) => Some(agent),
                _ => unreachable!(),
            };
            assert_eq!(
                agent_execution_finished(&command),
                matches!(state, CommandState::Succeeded | CommandState::Failed)
                    || matches!(
                        phase,
                        AgentPhase::Succeeded | AgentPhase::Failed | AgentPhase::Interrupted
                    )
            );
        }
    }
}
