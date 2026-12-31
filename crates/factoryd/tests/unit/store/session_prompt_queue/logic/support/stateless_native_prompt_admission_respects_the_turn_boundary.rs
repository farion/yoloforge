#[test]
fn stateless_running_chat_applies_mcp_changes_on_the_next_turn() {
    use factory_core::{AgentSpec, ExecutionProfile, McpProfile};
    let mut current: AgentSpec = serde_json::from_value(serde_json::json!({
        "prompt":"Continue", "profile":ExecutionProfile::default(),
        "remote_mcps":[{"id":"openart","name":"OpenArt","revision":3}]
    }))
    .unwrap();
    assert!(native_inbox_open(
        CommandState::Accepted,
        Some(AgentPhase::Running),
        true,
        false
    ));
    let selected = McpProfile::from_agent(&current);
    current.remote_mcps.clear();
    assert_eq!(
        queued_chat_admission(&current, None),
        PromptAdmission::Native
    );
    assert_eq!(
        queued_chat_admission(&current, Some(&selected)),
        PromptAdmission::DirectContinuation
    );
    assert!(current.remote_mcps.is_empty());
    current.remote_mcps = selected.remote.clone();
    assert_eq!(
        queued_chat_admission(&current, Some(&selected)),
        PromptAdmission::Native
    );
    assert_eq!(
        queued_chat_admission(&current, Some(&McpProfile::default())),
        PromptAdmission::DirectContinuation
    );
    assert!(selected.matches(&current));
}

#[test]
fn stateless_native_prompt_admission_respects_the_turn_boundary() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        for phase in [
            None,
            Some(AgentPhase::Starting),
            Some(AgentPhase::Running),
            Some(AgentPhase::WaitingInput),
        ] {
            assert!(
                native_inbox_open(state, phase, true, false),
                "{state:?} {phase:?}"
            );
            assert!(!native_inbox_open(state, phase, false, false));
            assert!(!native_inbox_open(state, phase, true, true));
        }
        for phase in [
            AgentPhase::Finalizing,
            AgentPhase::Unknown,
            AgentPhase::Succeeded,
            AgentPhase::Failed,
            AgentPhase::Interrupted,
        ] {
            assert!(!native_inbox_open(state, Some(phase), true, false));
        }
    }
    for state in [CommandState::Succeeded, CommandState::Failed] {
        assert!(!native_inbox_open(state, None, true, false));
        assert!(!native_inbox_open(
            state,
            Some(AgentPhase::Starting),
            true,
            false
        ));
    }
    assert!(native_inbox_open(
        CommandState::Accepted,
        Some(AgentPhase::Running),
        true,
        false
    ));
    assert!(native_inbox_open(
        CommandState::Accepted,
        Some(AgentPhase::WaitingInput),
        true,
        false
    ));
    assert!(!native_inbox_open(
        CommandState::Accepted,
        Some(AgentPhase::Running),
        true,
        true
    ));
    assert!(!native_inbox_open(
        CommandState::Accepted,
        Some(AgentPhase::Finalizing),
        true,
        false
    ));
    assert!(!native_inbox_open(
        CommandState::Succeeded,
        Some(AgentPhase::Running),
        true,
        false
    ));
    assert!(!native_inbox_open(
        CommandState::Accepted,
        Some(AgentPhase::Running),
        false,
        false
    ));
}
