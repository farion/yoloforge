use super::*;
#[test]
fn exhausted_review_is_automatically_resumed_without_becoming_approval() {
    let state = TicketState::ValidationExhausted;
    assert!(!state.requires_attention());
    assert_eq!(state.pill_status(), "working");
    assert!(state.permits("handoff"));
    assert!(!state.completed());
    for state in [
        TicketState::InProgress,
        TicketState::ManualHeld,
        TicketState::ValidationBlocked,
        TicketState::HandoffBlocked,
    ] {
        assert!(state.permits("handoff"));
    }
    for state in [
        TicketState::Validating,
        TicketState::ValidationQueued,
        TicketState::HandoffPending,
        TicketState::WaitingAcceptance,
        TicketState::Cancelled,
    ] {
        assert!(
            !state.permits("handoff"),
            "Do not duplicate review or replace acceptance"
        );
    }
}

#[test]
fn implementation_queues_name_the_implementer_and_remain_automatic_waits() {
    for state in [TicketState::WaitingCapacity, TicketState::ReworkQueued] {
        assert!(state.label_de().contains("Wartet auf"));
        assert!(state.label_de().contains("Implementer"));
        assert!(state.label_en().contains("Implementer"));
        assert_eq!(state.pill_status(), "technical");
        assert!(!state.requires_attention());
        assert!(state.explanation(true).contains("automatisch"));
    }
}

#[test]
fn every_state_has_localized_explanation_and_errors_do_not_look_like_waits() {
    for &state in TicketState::ALL {
        for german in [true, false] {
            let detail = state.explanation(german);
            assert!(!detail.trim().is_empty(), "{state:?}");
            assert!(!detail.contains('\n'), "{state:?}");
            assert!(detail.ends_with('.'), "{state:?}");
        }
    }
    for state in [
        TicketState::TokenLimit,
        TicketState::McpProblem,
        TicketState::ModelProblem,
        TicketState::RunnerIncompatible,
        TicketState::StorageFull,
        TicketState::PermissionDenied,
        TicketState::InternalFailure,
        TicketState::ValidationGitFailure,
        TicketState::ValidationReviewFailed,
    ] {
        assert_eq!(state.pill_status(), "error", "{state:?}");
        assert_eq!(state.tone(), "error", "{state:?}");
    }
    assert_eq!(
        TicketState::ModelProblem.label_de(),
        TicketState::ExecutionModelMissing.label_de()
    );
    assert_eq!(
        TicketState::McpProblem.label_de(),
        TicketState::ExecutionMcpProblem.label_de()
    );
    for state in [
        TicketState::WaitingRunner,
        TicketState::WaitingWorktree,
        TicketState::WaitingSynchronization,
    ] {
        assert_eq!(state.pill_status(), "technical");
        assert!(!state.requires_attention());
    }
}

#[test]
fn changing_runner_never_migrates_an_existing_execution_or_native_session() {
    for state in [
        TicketState::RunnerIncompatible,
        TicketState::RunnerUnavailable,
        TicketState::WaitingRunner,
        TicketState::ModelProblem,
        TicketState::McpProblem,
    ] {
        assert!(state.allows_runner_reassignment(false, false));
        assert!(!state.allows_runner_reassignment(true, false));
        assert!(!state.allows_runner_reassignment(false, true));
    }
    assert!(!TicketState::InProgress.allows_runner_reassignment(false, false));
}
#[test]
fn removing_a_state_does_not_lock_existing_clients_out_of_updates() {
    assert!(supports_intent_state_capability(INTENT_STATE_CAPABILITY));
    assert!(!supports_intent_state_capability(
        PREVIOUS_INTENT_STATE_CAPABILITY
    ));
    assert!(!supports_intent_state_capability("typed-intent-state-v1"));
    assert!(!supports_intent_state_capability(""));
    assert_eq!(TicketState::parse("blocked"), None);
}
#[test]
fn every_state_has_one_column_and_round_trips_without_text_notes() {
    assert!(TicketState::ALL.len() > 9);
    for &state in TicketState::ALL {
        assert_eq!(TicketState::parse(state.code()), Some(state));
        assert_eq!(
            serde_json::from_str::<TicketState>(&serde_json::to_string(&state).unwrap()).unwrap(),
            state
        );
        assert!(!state.label_de().is_empty() && !state.label_en().is_empty());
        assert_eq!(
            state.overview() == IntentOverviewColumn::Completed,
            state.completed()
        );
    }
    assert_eq!(TicketState::parse("a newly invented state"), None);
}
#[test]
fn runner_wait_states_use_only_canonical_names() {
    assert!(TicketState::HandoffPending.permits("prompt"));
    assert!(TicketState::HandoffPending.permits("manual"));
    for &state in TicketState::ALL {
        assert!(!state.code().ends_with("_uncertain"));
        assert!(!state.label_de().contains("Nachweis"));
        assert!(!state.label_en().contains("proof missing"));
    }
    assert!(!TicketState::DiscussionWaitingRunner.requires_attention());
    assert!(!TicketState::ImplementationWaitingRunner.requires_attention());
}

#[test]
fn removed_state_aliases_are_rejected_by_both_parsers() {
    for removed in [
        "blocked",
        "target_main_blocked",
        "discussion_uncertain",
        "implementation_uncertain",
    ] {
        assert_eq!(TicketState::parse(removed), None);
        assert!(serde_json::from_value::<TicketState>(serde_json::json!(removed)).is_err());
        assert!(!TicketState::ALL.iter().any(|state| state.code() == removed));
    }
    assert_eq!(
        TicketState::parse("target_main_pending"),
        Some(TicketState::TargetMainPending)
    );
    assert!(!TicketState::TargetMainPending.requires_attention());
}

#[test]
fn queued_recovery_is_automatic_and_keeps_manual_recovery_actions() {
    let state = TicketState::RecoveryQueued;
    assert_eq!(state.lifecycle(), state);
    assert_eq!(state.overview(), IntentOverviewColumn::Orchestrator);
    assert_eq!(state.pill_status(), "technical");
    assert!(!state.requires_attention());
    for action in ["retry", "prompt", "manual", "cancel"] {
        assert!(state.permits(action), "{action}");
    }
    assert!(!state.permits("answer"));
    assert!(!TicketState::ValidationBlocked.blocks_implementation_prompt());
    assert!(TicketState::Validating.blocks_implementation_prompt());
}

#[test]
fn release_wait_is_automatic_orchestrator_work_not_a_user_question() {
    let state = TicketState::WaitingRelease;
    assert_eq!(state.label_de(), "Wartet auf Release");
    assert_eq!(state.label_en(), "Waiting for release");
    assert_eq!(state.lifecycle(), TicketState::Backlog);
    assert_eq!(state.overview(), IntentOverviewColumn::Orchestrator);
    assert!(!state.requires_attention());
    assert!(state.permits("cancel"));
    assert!(!state.permits("answer"));
}

#[test]
fn only_a_discussion_decision_permits_both_exits() {
    for &state in TicketState::ALL {
        assert_eq!(
            state.permits("implement") && state.permits("close"),
            state == TicketState::DiscussionNeedsDecision
        );
    }
}
