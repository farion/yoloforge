#[test]
fn stateless_direct_prompt_recovers_across_seal_completion_and_stale_client_snapshots() {
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Succeeded,
        CommandState::Failed,
    ] {
        for phase in [
            None,
            Some(AgentPhase::Starting),
            Some(AgentPhase::Running),
            Some(AgentPhase::WaitingInput),
            Some(AgentPhase::Finalizing),
            Some(AgentPhase::Succeeded),
            Some(AgentPhase::Failed),
        ] {
            for sealed in [false, true] {
                for deferred in [false, true] {
                    for supported in [false, true] {
                        let native =
                            !deferred && native_inbox_open(state, phase, supported, sealed);
                        let decision = prompt_admission(native, true, PromptDelivery::Queue);
                        assert_eq!(decision, if native { PromptAdmission::Native }
                            else { PromptAdmission::DirectContinuation },
                            "state={state:?} phase={phase:?} sealed={sealed} deferred={deferred} supported={supported}");
                        if sealed
                            || deferred
                            || !matches!(state, CommandState::Pending | CommandState::Accepted)
                        {
                            assert_eq!(
                                decision,
                                PromptAdmission::DirectContinuation,
                                "Never reopen the old inbox or overtake an accepted continuation"
                            );
                        }
                        for delivery in [
                            PromptDelivery::Steer,
                            PromptDelivery::Interrupt,
                            PromptDelivery::Cancel,
                        ] {
                            assert_eq!(
                                prompt_admission(native, true, delivery),
                                if native {
                                    PromptAdmission::Native
                                } else {
                                    PromptAdmission::Other
                                }
                            );
                        }
                        assert_eq!(
                            prompt_admission(native, false, PromptDelivery::Queue),
                            if native {
                                PromptAdmission::Native
                            } else {
                                PromptAdmission::Other
                            },
                            "Do not grant Direct continuation semantics to supervised sessions"
                        );
                    }
                }
            }
        }
    }
}
