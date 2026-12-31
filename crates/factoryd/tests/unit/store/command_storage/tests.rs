use super::*;

#[test]
fn stateless_command_enums_have_total_explicit_scalar_mappings() {
    for kind in [
        CommandKind::CheckOpenCode,
        CommandKind::PrepareWorkspace,
        CommandKind::RunAgent,
        CommandKind::Checkpoint,
        CommandKind::ReviewCheckpoint,
        CommandKind::IntegrateReview,
        CommandKind::TargetGit,
    ] {
        assert_eq!(read_kind(kind_name(kind)).unwrap(), kind);
        assert_eq!(
            serde_json::to_value(kind).unwrap().as_str(),
            Some(kind_name(kind))
        );
    }
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        assert_eq!(read_state(state_name(state)).unwrap(), state);
        assert_eq!(
            serde_json::to_value(state).unwrap().as_str(),
            Some(state_name(state))
        );
    }
    for phase in [
        AgentPhase::Starting,
        AgentPhase::Running,
        AgentPhase::WaitingInput,
        AgentPhase::Finalizing,
        AgentPhase::Unknown,
        AgentPhase::Succeeded,
        AgentPhase::Failed,
        AgentPhase::Interrupted,
    ] {
        assert_eq!(read_phase(phase_name(phase)).unwrap(), phase);
        assert_eq!(
            serde_json::to_value(phase).unwrap().as_str(),
            Some(phase_name(phase))
        );
    }
    assert!(read_kind("unmodeled").is_err());
    assert!(read_state("unmodeled").is_err());
    assert!(read_phase("unmodeled").is_err());
    for forbidden in ["json", "data", "prompt", "summary"] {
        assert!(!HEADER.contains(forbidden));
    }
}

// Compile-only without explicit database test permission.
