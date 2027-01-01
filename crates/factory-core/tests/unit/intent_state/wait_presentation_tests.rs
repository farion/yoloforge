use super::TicketState;
use super::TicketState::*;

#[test]
fn integration_bug_is_red_without_a_wait_deadline_or_an_invented_user_question() {
    assert_eq!(IntegrationBug.label_de(), "Bug erkannt");
    assert_eq!(IntegrationBug.label_en(), "Bug detected");
    assert_eq!(IntegrationBug.pill_status(), "error");
    assert_eq!(IntegrationBug.presentation_status(100, 100), "error");
    assert_eq!(IntegrationBug.presentation_status(100, u64::MAX), "error");
    assert!(IntegrationBug.requires_attention());
    assert!(IntegrationBug.is_candidate_phase());
    assert!(!IntegrationBug.milestone_working());
    assert!(!IntegrationBug.permits("answer"));
    assert_eq!(IntegrationBug.lifecycle(), InProgress);
}

#[test]
fn every_wait_uses_the_requested_boundary_without_changing_work_semantics() {
    let groups: &[(u64, &[TicketState])] = &[
        (
            60_000,
            &[
                WaitingRunner,
                DiscussionWaitingRunner,
                ImplementationWaitingRunner,
                HandoffPending,
                ExecutionReconnecting,
                IntegrationReconnecting,
                ExecutionWaitingPromptReceipt,
                ExecutionWaitingRuntime,
                ExecutionPaused,
                ValidationPaused,
            ],
        ),
        (
            300_000,
            &[
                WaitingSource,
                WaitingSynchronization,
                DispatchRetry,
                RecoveryQueued,
                IntegrationQueued,
                IntegrationCheckQueued,
                IntegrationRepairQueued,
                ExecutionCompactionQueued,
                ValidationCompactionQueued,
            ],
        ),
        (
            900_000,
            &[
                Backlog,
                DiscussionQueued,
                ImplementationQueued,
                Review,
                ValidationQueued,
                ValidationManualQueued,
                ReworkQueued,
                WaitingCapacity,
                DispatchWaiting,
                ExecutionWaitingCapacity,
                WaitingSession,
                ExecutionWaitingTurn,
                ValidationWaitingTurn,
                WaitingRelease,
                WaitingWorktree,
                ValidationWaitingWorktree,
            ],
        ),
    ];
    let since = 1_000_000;
    let mut covered = Vec::new();
    for &(limit, states) in groups {
        for &state in states {
            assert_eq!(state.wait_yellow_after_ms(), Some(limit), "{state:?}");
            assert_eq!(state.presentation_status(since, since - 1), "waiting");
            assert_eq!(state.presentation_status(since, since), "waiting");
            assert_eq!(
                state.presentation_status(since, since + limit - 1),
                "waiting"
            );
            assert_eq!(state.presentation_status(since, since + limit), "technical");
            assert_eq!(state.presentation_status(since, u64::MAX), "technical");
            assert!(!state.milestone_working(), "{state:?}");
            assert!(!state.requires_attention(), "{state:?}");
            // Repeated status delivery and unrelated edits retain the persisted
            // transition time; neither a read nor a render starts a local timer.
            for _ in 0..3 {
                assert_eq!(state.presentation_status(since, since + limit), "technical");
            }
            covered.push(state);
        }
    }
    for state in [
        ExecutionCompactionReconciling,
        ValidationCompactionReconciling,
    ] {
        assert_eq!(state.wait_yellow_after_ms(), None);
        assert_eq!(state.presentation_status(since, u64::MAX), "waiting");
        covered.push(state);
    }
    for &state in TicketState::ALL {
        assert_eq!(
            covered.contains(&state),
            state.pill_status() == "technical",
            "{state:?}"
        );
        if !covered.contains(&state) {
            assert_eq!(state.presentation_status(since, since), state.pill_status());
            assert_eq!(
                state.presentation_status(since, u64::MAX),
                state.pill_status()
            );
        }
    }
}

#[test]
fn grouped_display_text_does_not_merge_technical_states() {
    for (states, de, en) in [
        (
            &[ReworkQueued, WaitingCapacity][..],
            "Wartet auf Implementer",
            "Waiting for Implementer",
        ),
        (
            &[
                DiscussionWaitingRunner,
                ImplementationWaitingRunner,
                ExecutionReconnecting,
                IntegrationReconnecting,
            ][..],
            "Verbinde …",
            "Connecting …",
        ),
        (
            &[ExecutionWaitingRuntime, ExecutionWaitingPromptReceipt][..],
            "Wartet auf OpenCode",
            "Waiting for OpenCode",
        ),
        (
            &[ExecutionPaused, ValidationPaused][..],
            "Wartet auf Fortsetzung",
            "Waiting for resumption",
        ),
    ] {
        for &state in states {
            assert_eq!(state.label_de(), de);
            assert_eq!(state.label_en(), en);
            assert_eq!(TicketState::parse(state.code()), Some(state));
        }
    }
}
