use super::*;
include!("single_check_completion.rs");
#[test]
fn stateless_integration_receipt_waits_for_active_git_merge_only() {
    use TicketState::{TargetMainConfirmed, TargetMainPending};
    for (role, direct) in [
        (Some(APPROVED_PUBLICATION_ROLE), false),
        (Some(MERGER_ROLE), true),
    ] {
        for command in ["pending", "accepted"] {
            assert!(awaiting_merge_result(
                TargetMainConfirmed,
                command,
                role,
                direct
            ));
            assert!(!awaiting_merge_result(
                TargetMainPending,
                command,
                role,
                direct
            ));
        }
        for command in ["succeeded", "failed"] {
            assert!(!awaiting_merge_result(
                TargetMainConfirmed,
                command,
                role,
                direct
            ));
        }
    }
    assert!(!awaiting_merge_result(
        TargetMainConfirmed,
        "accepted",
        Some(MERGER_ROLE),
        false
    ));
    assert!(!awaiting_merge_result(
        TargetMainConfirmed,
        "accepted",
        None,
        false
    ));
}

#[test]
fn stateless_open_refreshes_stale_intent_contracts_without_rebuilding_current_ones() {
    assert!(contract_needs_refresh(None));
    assert!(contract_needs_refresh(Some("old-contract")));
    assert!(!contract_needs_refresh(Some(&contract_signature())));
    let lifecycle = lifecycle_sql();
    let mapping = lifecycle.split_once("$contract$;").unwrap().0;
    assert!(mapping.contains("IMMUTABLE CALLED ON NULL INPUT"));
    assert!(mapping.contains("SELECT CASE value") && mapping.ends_with("ELSE NULL END "));
    let constraint = contract_sql();
    let allowed = constraint
        .split_once("CHECK(status IN (")
        .unwrap()
        .1
        .split_once("));")
        .unwrap()
        .0
        .split(',')
        .map(|code| code.trim_matches('\''))
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        allowed,
        TicketState::ALL.iter().map(|state| state.code()).collect()
    );
    assert!(allowed.contains("integration_agent_merge"));
    assert!(!allowed.contains("blocked"));
    assert!(constraint.contains(&format!(
        "COMMENT ON CONSTRAINT tickets_status_check ON tickets IS '{}'",
        contract_signature()
    )));
    for state in TicketState::ALL {
        assert!(lifecycle.contains(&format!(
            "WHEN '{}' THEN '{}'",
            state.code(),
            state.lifecycle().code()
        )));
    }
    assert!(lifecycle.contains("WHEN 'integration_agent_merge' THEN 'in_progress'"));
    refresh_contract(Some(&contract_signature()), || panic!("already current")).unwrap();
    for previous in [None, Some("old-contract")] {
        let mut installed = false;
        refresh_contract(previous, || {
            installed = true;
            Ok(())
        })
        .unwrap();
        assert!(installed);
        assert!(refresh_contract(previous, || Err(StoreError::Internal)).is_err());
    }
}

#[test]
fn stateless_internal_pause_and_compaction_operations_never_offer_manual_resume() {
    for review in [false, true] {
        let column = if review {
            TicketState::Validating.overview()
        } else {
            TicketState::InProgress.overview()
        };
        for pause in [
            PauseState::Requested,
            PauseState::InterruptUnverified,
            PauseState::ResumeRequested,
        ] {
            let state = pause_operation(pause, review).unwrap();
            assert_eq!(state.overview(), column);
            assert_eq!(state.pill_status(), "working");
            assert!(!state.permits("resume"));
        }
        for pause in [
            PauseState::Frozen,
            PauseState::HeldBeforeExecution,
            PauseState::SessionInterrupted,
        ] {
            let state = pause_operation(pause, review).unwrap();
            assert_eq!(state.overview(), column);
            assert_eq!(state.pill_status(), "technical");
            assert!(!state.requires_attention());
            assert!(!state.permits("resume"));
        }
        assert!(pause_operation(PauseState::Released, review).is_none());
        for (compaction, pill) in [
            (CompactionState::Requested, "technical"),
            (CompactionState::Admitted, "working"),
            (CompactionState::Running, "working"),
            (CompactionState::Unknown, "technical"),
        ] {
            let state = compaction_operation(compaction, review).unwrap();
            assert_eq!(state.overview(), column);
            assert_eq!(state.pill_status(), pill);
            assert!(!state.requires_attention());
        }
        for terminal in [
            CompactionState::Succeeded,
            CompactionState::Failed,
            CompactionState::Rejected,
            CompactionState::Aborted,
        ] {
            assert!(compaction_operation(terminal, review).is_none());
        }
    }
    assert!(resolved_blocker(
        TicketState::ExecutionPaused,
        TicketState::RecoveryQueued
    ));
    assert!(resolved_blocker(
        TicketState::ValidationCompacting,
        TicketState::ValidationQueued
    ));
    assert!(resolved_blocker(
        TicketState::ExecutionResuming,
        TicketState::InProgress
    ));
}

#[test]
fn stateless_resumed_work_and_questions_drop_the_previous_wait_or_error_cause() {
    for (previous, current) in [
        (TicketState::WaitingWorktree, TicketState::InProgress),
        (TicketState::ExecutionWaitingTurn, TicketState::InProgress),
        (
            TicketState::ValidationWaitingWorktree,
            TicketState::Validating,
        ),
        (
            TicketState::ValidationWaitingTurn,
            TicketState::ValidationNeedsApproval,
        ),
        (
            TicketState::InternalFailure,
            TicketState::ExecutionRestoringSession,
        ),
    ] {
        assert!(
            resolved_blocker(previous, current),
            "{previous:?} -> {current:?}"
        );
    }
    assert!(!resolved_blocker(
        TicketState::InternalFailure,
        TicketState::InternalFailure
    ));
    assert!(!resolved_blocker(
        TicketState::InProgress,
        TicketState::WaitingWorktree
    ));
    assert!(!resolved_blocker(
        TicketState::WaitingWorktree,
        TicketState::PermissionDenied
    ));
}

#[test]
fn stateless_integration_distinguishes_git_from_agent_and_returns_to_git() {
    use factory_protocol::project_sync::{Integration, IntegrationStatus};
    let mut row = Integration {
        sequence: 1,
        source: "intent".into(),
        command: Some(CommandId::new()),
        oid: "a".repeat(40),
        status: IntegrationStatus::Queued,
        base: None,
        resolution: None,
        result: None,
        target_confirmed: false,
        delivery_reason: None,
        merger_retry_available: false,
        working: true,
        blocker: None,
    };
    for (stage, state, label) in [
        (
            IntegrationStatus::Queued,
            TicketState::IntegrationRetry,
            "Git Merge",
        ),
        (
            IntegrationStatus::Conflict,
            TicketState::IntegrationAgentMerge,
            "Agent Merge",
        ),
        (
            IntegrationStatus::Proposed,
            TicketState::IntegrationRetry,
            "Git Merge",
        ),
    ] {
        row.status = stage;
        for text in ["git_failed", "model_missing", "Erfolgreich integriert"] {
            row.delivery_reason = Some(text.into());
            assert_eq!(integration_state(&row), state);
        }
        row.delivery_reason = None;
        assert_eq!(state.label_de(), label);
        assert_eq!(state.label_en(), label);
        assert_eq!(state.pill_status(), "working");
        row.working = false;
        assert_eq!(integration_state(&row), TicketState::IntegrationQueued);
        row.working = true;
    }
    row.status = IntegrationStatus::Conflict;
    row.blocker = Some("model_missing".into());
    assert_eq!(
        integration_state(&row),
        TicketState::IntegrationModelProblem
    );
}

#[test]
fn stateless_integration_failure_is_red_and_clears_after_factory_integration() {
    use factory_protocol::project_sync::{Integration, IntegrationStatus};
    let mut integration = Integration {
        sequence: 1,
        source: "intent".into(),
        command: Some(CommandId::new()),
        oid: "a".repeat(40),
        status: IntegrationStatus::Queued,
        base: None,
        resolution: None,
        result: None,
        target_confirmed: false,
        delivery_reason: None,
        merger_retry_available: false,
        working: false,
        blocker: None,
    };
    assert_eq!(
        integration_state(&integration),
        TicketState::IntegrationQueued
    );
    integration.working = true;
    assert_eq!(
        integration_state(&integration),
        TicketState::IntegrationRetry
    );
    integration.status = IntegrationStatus::Conflict;
    assert_eq!(
        integration_state(&integration),
        TicketState::IntegrationAgentMerge
    );
    assert_eq!(integration_state(&integration).pill_status(), "working");
    assert!(!integration_state(&integration).requires_attention());
    integration.status = IntegrationStatus::Queued;
    integration.working = false;
    for (blocker, state) in [
        ("git_failed", TicketState::ValidationGitFailure),
        ("model_missing", TicketState::IntegrationModelProblem),
        ("internal_failure", TicketState::IntegrationFailure),
        ("workspace_failed", TicketState::IntegrationFailure),
        ("unsupported_blocker", TicketState::IntegrationFailure),
    ] {
        integration.blocker = Some(blocker.into());
        assert_eq!(integration_state(&integration), state);
        assert_eq!(state.pill_status(), "error");
    }
    integration.blocker = Some("agent_failed".into());
    assert_eq!(
        integration_state(&integration),
        TicketState::IntegrationQueued
    );
    assert!(!integration_state(&integration).requires_attention());
    for blocker in [
        "opencode_unavailable",
        "archive_failed",
        "prompt_unconfirmed",
    ] {
        integration.blocker = Some(blocker.into());
        assert_eq!(
            integration_state(&integration),
            TicketState::IntegrationReconnecting
        );
        assert_eq!(integration_state(&integration).pill_status(), "technical");
    }
    integration.status = IntegrationStatus::Integrated;
    integration.result = Some("b".repeat(40));
    assert_eq!(
        integration_state(&integration),
        TicketState::TargetMainConfirmed,
        "A stale error cannot downgrade a completed Factory integration"
    );
}

#[test]
fn stateless_candidate_notes_name_the_runner_only_when_factory_reports_for_it() {
    for state in [
        TicketState::IntegrationCheckPreparing,
        TicketState::IntegrationCheckRunning,
    ] {
        let note = candidate_note(
            state,
            Some("running"),
            "abcdef0123456890",
            Some("Laptop"),
            None,
        );
        assert_eq!(
            note,
            format!("{} Prüfstand: abcdef012345.", state.explanation(true))
        );
        assert!(!note.contains("Runner"));
        assert!(!note.contains("Laptop"));
    }
    let note = candidate_note(
        TicketState::IntegrationRepairQueued,
        Some("failed"),
        "abcdef0123456890",
        Some("Laptop"),
        Some(17),
    );
    assert!(note.contains("Runner: Laptop."));
    assert!(note.contains("Exit-Code: 17."));
}

#[test]
fn stateless_candidate_reports_the_check_then_repair_until_main_receipt() {
    use factory_protocol::project_sync::{Integration, IntegrationStatus};
    use TicketState::*;
    let mut row: Integration = serde_json::from_value(serde_json::json!({
        "sequence":14,"source":"intent","oid":"a".repeat(40),"status":"proposed"
    }))
    .unwrap();
    for (check, started, merger, expected) in [
        ("queued", false, None, IntegrationCheckQueued),
        ("running", false, None, IntegrationCheckPreparing),
        ("running", true, None, IntegrationCheckRunning),
        ("failed", true, Some("pending"), IntegrationRepairQueued),
        ("interrupted", true, None, IntegrationRepairQueued),
        (
            "script_error",
            true,
            Some("accepted"),
            IntegrationRepairRunning,
        ),
        ("succeeded", true, None, IntegrationQueued),
    ] {
        let state = candidate_state(&row, Some(check), started, merger);
        assert_eq!(state, expected);
        assert_eq!(
            state.visible_overview_column(),
            Some(factory_core::IntentOverviewColumn::Validation)
        );
        assert!(!state.permits("accept"));
    }
    let note = candidate_note(
        IntegrationRepairQueued,
        Some("failed"),
        "abcdef0123456890",
        Some("Linux"),
        Some(17),
    );
    for fact in ["abcdef012345", "Linux", "17", "Reparatur"] {
        assert!(note.contains(fact));
    }
    row.blocker = Some("model_missing".into());
    assert_eq!(
        candidate_state(&row, Some("failed"), true, Some("accepted")),
        IntegrationModelProblem
    );
    row.status = IntegrationStatus::Integrated;
    row.result = Some("c".repeat(40));
    assert_eq!(
        candidate_state(&row, Some("failed"), true, Some("accepted")),
        TargetMainConfirmed
    );
}

#[test]
fn stateless_database_bug_overrides_queue_wait_and_successful_admission_clears_it() {
    use factory_protocol::project_sync::{Integration, IntegrationStatus};
    use TicketState::*;
    let mut row: Integration = serde_json::from_value(serde_json::json!({
        "sequence":14,"source":"intent","oid":"a".repeat(40),"status":"proposed",
        "blocker":"database_bug",
        "delivery_reason":"PostgreSQL 42P08: inconsistent types deduced for parameter $4"
    }))
    .unwrap();
    assert_eq!(
        candidate_state(&row, Some("queued"), false, None),
        IntegrationBug
    );
    assert_eq!(
        integration_note(&row, IntegrationBug),
        "PostgreSQL 42P08: inconsistent types deduced for parameter $4"
    );
    row.blocker = None;
    row.delivery_reason = None;
    assert_eq!(
        candidate_state(&row, Some("running"), false, None),
        IntegrationCheckPreparing
    );
    assert_eq!(
        candidate_state(&row, Some("running"), true, None),
        IntegrationCheckRunning
    );
    row.status = IntegrationStatus::Integrated;
    row.result = Some("b".repeat(40));
    row.blocker = Some("database_bug".into());
    assert_eq!(
        candidate_state(&row, Some("queued"), false, None),
        TargetMainConfirmed,
        "late error observations must never downgrade a completed integration"
    );
}

#[test]
fn stateless_integration_recovery_replaces_current_error_but_never_claims_early_success() {
    use factory_protocol::project_sync::{Integration, IntegrationStatus};
    for blocker in [
        "internal_failure",
        "workspace_failed",
        "git_failed",
        "validation_failed",
    ] {
        let mut row: Integration = serde_json::from_value(serde_json::json!({
            "sequence":704,"source":"intent","oid":"a".repeat(40),
            "status":"conflict","blocker":blocker,"delivery_reason":"previous failure"
        }))
        .unwrap();
        let failed = integration_state(&row);
        assert_eq!(failed.pill_status(), "error");
        let historical_error = integration_note(&row, failed);
        // The execution write clears the blocker and replaces the owner;
        // merely setting working cannot suppress a still-active error.
        row.working = true;
        assert_eq!(integration_state(&row), failed);
        row.blocker = None;
        row.delivery_reason = None;
        let recovering = integration_state(&row);
        assert_eq!(recovering, TicketState::IntegrationAgentMerge);
        assert_eq!(recovering.pill_status(), "working");
        assert_ne!(integration_note(&row, recovering), historical_error);
        assert!(!row.factory_integrated());
        // Another failed attempt becomes the current error again.
        row.working = false;
        row.blocker = Some("workspace_failed".into());
        row.delivery_reason = Some("new failure".into());
        assert_eq!(integration_state(&row), TicketState::IntegrationFailure);
        assert_eq!(
            integration_note(&row, integration_state(&row)),
            "new failure"
        );
        assert_eq!(historical_error, "previous failure");
        row.blocker = None;
        row.delivery_reason = None;
        row.working = true;
        assert_eq!(integration_state(&row), recovering);
        row.status = IntegrationStatus::Proposed;
        assert_eq!(integration_state(&row), TicketState::IntegrationRetry);
        assert!(!row.factory_integrated());
        row.status = IntegrationStatus::Integrated;
        row.result = Some("b".repeat(40));
        // Historical diagnostics must never become the success detail.
        row.delivery_reason = Some("previous failure".into());
        assert_eq!(integration_state(&row), TicketState::TargetMainConfirmed);
        assert_eq!(
            integration_note(&row, integration_state(&row)),
            INTEGRATION_CONFIRMED_NOTE
        );
    }
}

#[test]
fn stateless_permission_requests_are_distinct_from_user_questions() {
    let command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    let status = review_state(
        Some(&command),
        ReplyStatus {
            needs_reply: true,
            needs_approval: true,
            submitted: false,
        },
    );
    assert_eq!(status, TicketState::ValidationNeedsApproval);
    assert_eq!(status.pill_status(), "user");
}
#[test]
fn stateless_assigned_continuation_is_implementation_not_runner_queue() {
    for (command, expected) in [
        (CommandState::Pending, TicketState::ImplementationStarting),
        (CommandState::Accepted, TicketState::InProgress),
    ] {
        // Same decision used when enqueueing an automatic continuation.
        let state = implementation_state(CommandKind::RunAgent, command, false, false);
        assert_eq!(state, expected);
        assert_eq!(state.overview(), IntentOverviewColumn::Implementer);
        assert_eq!(state.lifecycle(), TicketState::InProgress);
    }
}
#[test]
fn stateless_manual_ownership_does_not_make_agent_work_user_attention() {
    for (command, followup, expected, pill) in [
        (
            CommandState::Pending,
            false,
            TicketState::ImplementationStarting,
            "working",
        ),
        (
            CommandState::Accepted,
            false,
            TicketState::InProgress,
            "working",
        ),
        (
            CommandState::Succeeded,
            true,
            TicketState::ImplementationStarting,
            "working",
        ),
        (
            CommandState::Succeeded,
            false,
            TicketState::InProgress,
            "working",
        ),
        (
            CommandState::Failed,
            false,
            TicketState::RecoveryQueued,
            "technical",
        ),
    ] {
        let state = implementation_state(CommandKind::RunAgent, command, true, followup);
        assert_eq!(state, expected);
        assert_eq!(state.pill_status(), pill);
    }
    assert_eq!(TicketState::ImplementationNeedsReply.pill_status(), "user");
    assert!(TicketState::ManualHeld.permits("handoff"));
}
#[test]
fn stateless_execution_recovery_reports_the_operation_not_diagnostic_prose() {
    for action in [
        AgentRecoveryAction::ReconnectOpenCode,
        AgentRecoveryAction::RestoreSession,
        AgentRecoveryAction::DeliverPrompt,
        AgentRecoveryAction::DeliverFollowup,
        AgentRecoveryAction::ModelMissing,
        AgentRecoveryAction::ModelMismatch,
        AgentRecoveryAction::WaitForSession,
        AgentRecoveryAction::WaitForPromptReceipt,
        AgentRecoveryAction::WaitForRuntime,
    ] {
        let state = recovery_state(action);
        assert!(state.is_execution_recovery());
        assert_eq!(state.overview(), IntentOverviewColumn::Implementer);
        assert!(!state.label_de().contains("prüf"));
        assert!(!state.label_de().contains("Nachweis"));
        assert!(!state.permits("reconcile"));
        assert_eq!(
            state.requires_attention(),
            matches!(
                action,
                AgentRecoveryAction::ModelMissing
                    | AgentRecoveryAction::ModelMismatch
                    | AgentRecoveryAction::WaitForSession
            )
        );
    }
    let report:ObserveAgentReport=serde_json::from_value(serde_json::json!({
        "ownership_epoch":1,"progress":{"session_id":"s","message_id":"m","phase":"unknown","summary":"raw native detail"}
    })).unwrap();
    assert_eq!(
        report.recovery, None,
        "Legacy observations do not invent an operation"
    );
}
#[test]
fn stateless_handoff_tracks_native_work_snapshot_and_receipt_before_review() {
    use agent_handoff::pending_status as handoff_state;
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_progress":{"session_id":"s","message_id":"m","phase":"running","summary":""}
    }))
    .unwrap();
    for confirmed in [false, true] {
        assert_eq!(handoff_state(&command, confirmed), TicketState::InProgress);
    }
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Finalizing;
    assert_eq!(
        handoff_state(&command, true),
        TicketState::ImplementationSaving
    );
    let mut agent = command.agent_progress.take().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = PUBLICATION_PREPARED_PREFIX.into();
    command.result = Some(CommandOutput::Agent { agent });
    command.state = CommandState::Succeeded;
    assert_eq!(handoff_state(&command, false), TicketState::HandoffPending);
    assert_eq!(handoff_state(&command, true), TicketState::ValidationQueued);
}

#[test]
fn stateless_review_status_requires_a_running_reviewer_not_just_a_validation_request() {
    let no_questions = ReplyStatus::default();
    assert_eq!(
        review_state(None, no_questions),
        TicketState::ValidationQueued
    );
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1
    }))
    .unwrap();
    assert_eq!(
        review_state(Some(&command), no_questions),
        TicketState::ValidationQueued
    );
    command.state = CommandState::Accepted;
    for (phase, state) in [
        (AgentPhase::Starting, TicketState::ValidationStarting),
        (AgentPhase::Running, TicketState::Validating),
        (AgentPhase::Unknown, TicketState::ValidationRecovering),
        (AgentPhase::Interrupted, TicketState::ValidationRecovering),
        (AgentPhase::WaitingInput, TicketState::ValidationNeedsReply),
        (AgentPhase::Finalizing, TicketState::ValidationFinalizing),
    ] {
        command.agent_progress = Some(AgentProgress {
            session_id: "s".into(),
            message_id: "m".into(),
            phase,
            summary: "This prose is not state evidence".into(),
        });
        assert_eq!(review_state(Some(&command), no_questions), state);
        if state != TicketState::ValidationNeedsReply {
            assert!(!state.requires_attention());
        }
        assert_ne!(state.tone(), "error");
    }
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    assert_eq!(
        review_state(
            Some(&command),
            ReplyStatus {
                needs_reply: false,
                submitted: true,
                needs_approval: false
            }
        ),
        TicketState::Validating
    );
    assert_eq!(
        review_state(
            Some(&command),
            ReplyStatus {
                needs_reply: true,
                submitted: true,
                needs_approval: false
            }
        ),
        TicketState::ValidationNeedsReply
    );
    command.state = CommandState::Failed;
    let failure = review_state(Some(&command), no_questions);
    assert_eq!(failure, TicketState::ValidationReviewFailed);
    assert_eq!(failure.pill_status(), "error");
    assert_eq!(failure.lifecycle(), TicketState::Validating);
    let mut retry = command.clone();
    retry.id = CommandId::new();
    retry.state = CommandState::Pending;
    retry.agent_progress = None;
    assert_eq!(
        review_state(Some(&retry), no_questions),
        TicketState::ValidationQueued
    );
    retry.state = CommandState::Accepted;
    assert_eq!(
        review_state(Some(&retry), no_questions),
        TicketState::ValidationStarting
    );
    assert_eq!(
        review_state(
            Some(&retry),
            ReplyStatus {
                needs_reply: true,
                ..Default::default()
            }
        ),
        TicketState::ValidationNeedsReply
    );
    let mut result = command.agent_progress.clone().unwrap();
    result.phase = AgentPhase::Failed;
    result.summary = "Git rev-parse failed (exit 128): required Git revision missing".into();
    command.result = Some(CommandOutput::Agent {
        agent: result.clone(),
    });
    let note = validation::review_failure(&command, "fallback");
    assert!(note.starts_with(&result.summary));
    assert!(note.contains("automatisch"));
    command.result = None;
    command.agent_progress = Some(result);
    assert_eq!(validation::review_failure(&command, "fallback"), note);
    command.agent_progress = None;
    command.result = Some(CommandOutput::WorkspaceError {
        workspace_error: "Git fetch failed (exit 128)".into(),
    });
    assert!(
        validation::review_failure(&command, "fallback").starts_with("Git fetch failed (exit 128)")
    );
    command.result = None;
    command.state = CommandState::Succeeded;
    assert_eq!(
        review_state(Some(&command), no_questions),
        TicketState::ValidationFinalizing
    );
}
#[test]
fn stateless_notes_are_never_state_inputs() {
    let contract = lifecycle_sql();
    assert!(!contract.contains("routing_note"));
    assert!(!contract.contains("delivery_reason"));
    for &state in TicketState::ALL {
        assert_eq!(TicketState::parse(state.code()), Some(state));
    }
    for state in [
        TicketState::InProgress,
        TicketState::IntegrationQueued,
        TicketState::IntegrationRetry,
        TicketState::TargetMainPending,
    ] {
        assert!(!state.requires_attention());
    }
    for state in [
        TicketState::StateUnresolved,
        TicketState::DiscussionNeedsDecision,
        TicketState::DiscussionNeedsReply,
    ] {
        assert!(state.requires_attention());
    }
    assert!(!TicketState::TargetMainPending.requires_attention());
    assert_eq!(TicketState::parse("target_main_blocked"), None);
}
