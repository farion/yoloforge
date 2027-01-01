use crate::desktop_reads::IntentRow;
use factory_core::*;

#[test]
fn typed_blockers_and_transient_recovery_never_share_colors() {
    use crate::AgentRecoveryAction::*;
    assert_eq!(
        McpProblem.failure_state(true).unwrap().label_de(),
        TicketState::McpProblem.label_de()
    );
    assert_eq!(
        McpProblem.failure_state(true).unwrap().overview(),
        TicketState::Validating.overview()
    );
    for action in [
        StorageFull,
        PermissionDenied,
        InternalError,
        McpProblem,
        GitFailure,
        ExternalFileMissing,
        ModelMissing,
        ModelUnavailable,
        ModelMismatch,
        WaitForSession,
        ServiceUnavailable,
        ControlFailure,
    ] {
        for review in [true, false] {
            let state = action.failure_state(review).unwrap();
            assert_eq!(state.pill_status(), "error", "{action:?}");
            assert_eq!(
                state.overview(),
                if review {
                    TicketState::Validating.overview()
                } else {
                    TicketState::InProgress.overview()
                },
                "{action:?}"
            );
        }
        let wire = serde_json::to_vec(&action).unwrap();
        assert_eq!(
            serde_json::from_slice::<crate::AgentRecoveryAction>(&wire).unwrap(),
            action
        );
    }
    for action in [
        ReconnectOpenCode,
        RestoreSession,
        DeliverPrompt,
        DeliverFollowup,
        WaitForPromptReceipt,
        WaitForRuntime,
        WaitForWorktree,
        WaitForTurn,
    ] {
        assert!(action.failure_state(false).is_none());
    }
    for action in [WaitForWorktree, WaitForTurn] {
        for review in [true, false] {
            let state = action.wait_state(review).unwrap();
            assert_eq!(state.pill_status(), "technical");
            assert!(!state.requires_attention());
            assert_eq!(
                state.overview(),
                if review {
                    TicketState::Validating.overview()
                } else {
                    TicketState::InProgress.overview()
                }
            );
        }
    }
}

#[test]
fn intent_runner_selection_distinguishes_legacy_auto_and_fixed() {
    use crate::{IntentRunnerSelection, SubmitTask};
    let mut body = serde_json::json!({"task":{
        "request_id":RequestId::new(), "expected_revision":0, "project_id":ProjectId::new(),
        "prompt":"Intent", "images":[]},"draft":true});
    let legacy: SubmitTask = serde_json::from_value(body.clone()).unwrap();
    assert!(legacy.runner_selection.is_none());
    assert!(serde_json::to_value(legacy)
        .unwrap()
        .get("runner_selection")
        .is_none());
    for runner in [None, Some(RunnerId::new())] {
        body["runner_selection"] = serde_json::json!({"runner_id":runner});
        let submit: SubmitTask = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(
            submit.runner_selection,
            Some(IntentRunnerSelection { runner_id: runner })
        );
        assert_eq!(
            serde_json::to_value(submit).unwrap()["runner_selection"],
            body["runner_selection"]
        );
    }
}

fn row(state: TicketState) -> IntentRow {
    IntentRow {
        keep_active: false,
        depends_on: vec![],
        id: TicketId::new(),
        project_id: ProjectId::new(),
        revision: Revision(1),
        key: "STATE-1".into(),
        title: "One canonical state".into(),
        intent_title: None,
        has_prompt: false,
        preview: String::new(),
        status: state,
        draft: state == TicketState::Draft,
        execution_command: None,
        requested_session: None,
        requested_runner: None,
        routing_note: String::new(),
        priority: 1,
        created_unix_ms: 1,
        updated_unix_ms: 2,
        state_changed_unix_ms: 2,
        attachment_count: 0,
    }
}

#[test]
fn legacy_paused_intents_wait_for_automatic_release_without_manual_actions() {
    for state in [TicketState::ExecutionPaused, TicketState::ValidationPaused] {
        assert!(!state.permits("resume"));
        assert!(!state.permits("pause"));
        assert_eq!(state.pill_status(), "technical");
    }
}

#[test]
fn list_transport_does_not_infer_state_actions_or_column_from_explanation() {
    for &state in TicketState::ALL {
        let mut metadata = row(state);
        for prose in [
            "Diskussion offen",
            "Ergebnis im Ziel-main bestätigt.",
            "Reviewer: Validierung blockiert",
            "This is arbitrary explanatory text.",
        ] {
            metadata.routing_note = prose.into();
            let wire = serde_json::to_vec(&metadata).unwrap();
            assert!(wire.len() < 200_000);
            let restored: IntentRow = serde_json::from_slice(&wire).unwrap();
            assert_eq!(restored.status, state);
            let ticket = restored.list_ticket();
            assert_eq!(ticket.status, state);
            assert_eq!(ticket.status.overview(), state.overview());
            assert_eq!(ticket.status.actions(), state.actions());
        }
    }
}

#[test]
fn missing_or_unknown_canonical_state_never_falls_back_to_free_text() {
    let mut value = serde_json::to_value(row(TicketState::DiscussionNeedsDecision)).unwrap();
    value["routing_note"] = serde_json::json!("Diskussion offen");
    value["status"] = serde_json::json!("unsupported_state_v99");
    assert!(serde_json::from_value::<IntentRow>(value.clone()).is_err());
    value.as_object_mut().unwrap().remove("status");
    assert!(serde_json::from_value::<IntentRow>(value).is_err());
}

#[test]
fn snapshot_retry_and_recovered_review_share_the_same_client_state_contract() {
    for (state, column) in [
        (TicketState::SnapshotRetry, IntentOverviewColumn::Validation),
        (
            TicketState::ValidationQueued,
            IntentOverviewColumn::Validation,
        ),
        (TicketState::Validating, IntentOverviewColumn::Validation),
    ] {
        let mut metadata = row(state);
        metadata.routing_note = format!(
            "{SNAPSHOT_RETRY_NOTE} Git write-tree timed out; next automatic attempt follows."
        );
        let restored: IntentRow =
            serde_json::from_slice(&serde_json::to_vec(&metadata).unwrap()).unwrap();
        assert_eq!(restored.status, state);
        assert_eq!(restored.list_ticket().status.overview(), column);
        assert_eq!(restored.routing_note, metadata.routing_note);
        assert!(!state.permits("implement"));
        if state == TicketState::SnapshotRetry {
            assert!(!state.permits("approve"));
        }
    }
}

#[test]
fn discussion_decision_permissions_are_identical_for_all_callers() {
    use crate::{DiscussionAction, IntentAction};
    for &state in TicketState::ALL {
        assert_eq!(
            DiscussionAction::Close.permitted_by(state),
            state == TicketState::DiscussionNeedsDecision
        );
        assert_eq!(
            DiscussionAction::Implement.permitted_by(state),
            state == TicketState::DiscussionNeedsDecision
        );
        assert_eq!(
            DiscussionAction::Resume.permitted_by(state),
            state == TicketState::DiscussionClosed
        );
        assert_eq!(
            IntentAction::Requeue.permitted_by(state),
            state.permits("enqueue") || state.permits("reopen") || state.permits("retry")
        );
        assert_eq!(
            IntentAction::Implement.permitted_by(state),
            state.permits("implement") || state.permits("retry") || state.permits("reopen")
        );
        assert_eq!(
            IntentAction::Validate.permitted_by(state),
            state.permits("validate")
        );
        assert_eq!(
            IntentAction::Merge.permitted_by(state),
            state.permits("approve")
        );
        assert_eq!(
            IntentAction::Accept.permitted_by(state),
            matches!(
                state,
                TicketState::TargetMainConfirmed
                    | TicketState::WaitingAcceptance
                    // The Factory separately verifies the failed Merger before accepting.
                    | TicketState::MergerExhausted
            ),
            "{state:?}"
        );
        for action in [IntentAction::Archive, IntentAction::Unarchive] {
            assert_eq!(
                action.permitted_by(state),
                matches!(
                    state,
                    TicketState::Done
                        | TicketState::Cancelled
                        | TicketState::DiscussionClosed
                        | TicketState::Accepted
                ),
                "{state:?}"
            );
        }
    }
}

#[test]
#[cfg(feature = "client")]
fn old_or_unknown_state_envelopes_get_an_explicit_upgrade_error_before_row_decode() {
    use crate::client::{validate_intent_state_envelope, ClientError};
    let mut envelope = serde_json::json!({"snapshot":{"server_capabilities":[]},
        "rows":[{"status":"in_progress"}]});
    let check = |value: &serde_json::Value| {
        validate_intent_state_envelope(&serde_json::to_vec(value).unwrap())
    };
    assert!(matches!(
        check(&envelope),
        Err(ClientError::UnsupportedIntentState)
    ));
    envelope["snapshot"]["server_capabilities"] = serde_json::json!([INTENT_STATE_CAPABILITY]);
    assert!(matches!(
        check(&envelope),
        Err(ClientError::UnsupportedIntentState)
    ));
    envelope["rows"][0]["state_changed_unix_ms"] = serde_json::json!(42);
    assert!(check(&envelope).is_ok());
    envelope["rows"][0]["status"] = serde_json::json!("future_state");
    assert!(matches!(
        check(&envelope),
        Err(ClientError::UnsupportedIntentState)
    ));
}
