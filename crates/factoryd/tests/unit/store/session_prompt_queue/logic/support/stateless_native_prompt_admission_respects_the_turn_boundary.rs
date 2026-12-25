#[test]
fn stateless_native_prompt_admission_respects_the_turn_boundary() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        for phase in [None, Some(AgentPhase::Starting), Some(AgentPhase::Running), Some(AgentPhase::WaitingInput)] {
            assert!(native_inbox_open(state, phase, true, false), "{state:?} {phase:?}");
            assert!(!native_inbox_open(state, phase, false, false));
            assert!(!native_inbox_open(state, phase, true, true));
        }
        for phase in [AgentPhase::Finalizing, AgentPhase::Unknown, AgentPhase::Succeeded,
            AgentPhase::Failed, AgentPhase::Interrupted] {
            assert!(!native_inbox_open(state, Some(phase), true, false));
        }
    }
    for state in [CommandState::Succeeded, CommandState::Failed] {
        assert!(!native_inbox_open(state, None, true, false));
        assert!(!native_inbox_open(state, Some(AgentPhase::Starting), true, false));
    }
    assert!(native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), true, false));
    assert!(native_inbox_open(CommandState::Accepted, Some(AgentPhase::WaitingInput), true, false));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), true, true));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Finalizing), true, false));
    assert!(!native_inbox_open(CommandState::Succeeded, Some(AgentPhase::Running), true, false));
    assert!(!native_inbox_open(CommandState::Accepted, Some(AgentPhase::Running), false, false));
}
