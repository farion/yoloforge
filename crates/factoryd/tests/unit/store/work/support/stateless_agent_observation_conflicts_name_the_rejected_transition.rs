#[test]
fn stateless_agent_observation_conflicts_name_the_rejected_transition() {
    assert!(require_agent_observation(
        CommandKind::RunAgent,
        CommandState::Accepted,
        AgentPhase::Running
    )
    .is_ok());
    for (state, expected) in [
        (CommandState::Pending, "pending"),
        (CommandState::Succeeded, "already succeeded"),
        (CommandState::Failed, "already failed"),
    ] {
        assert!(
            matches!(require_agent_observation(CommandKind::RunAgent,state,AgentPhase::Starting),
            Err(StoreError::WorkState(reason)) if reason.contains(expected))
        );
    }
    for phase in [
        AgentPhase::Succeeded,
        AgentPhase::Failed,
        AgentPhase::Interrupted,
    ] {
        assert!(
            matches!(require_agent_observation(CommandKind::RunAgent,CommandState::Accepted,phase),
            Err(StoreError::WorkState(reason)) if reason.contains("result delivery"))
        );
    }
    assert!(
        matches!(require_agent_observation(CommandKind::PrepareWorkspace,CommandState::Accepted,AgentPhase::Starting),
        Err(StoreError::WorkState(reason)) if reason.contains("non-agent"))
    );
}
