use super::*;

fn submission() -> DelayEvidence {
    DelayEvidence {
        integration: 42,
        source: "desktop/device-a".into(),
        oid: "b".repeat(40),
        status: "queued".into(),
        head: Some("a".repeat(40)),
        base: Some("a".repeat(40)),
        ..Default::default()
    }
}

#[test]
fn stateless_sync_delay_reports_actual_git_action_error_and_persisted_retry() {
    let row = DelayEvidence {
        git_failed: true,
        git_action: Some("fetch".into()),
        git_exit: Some(128),
        git_stderr: Some("fatal: connection reset by peer".into()),
        retry_at_ms: 12_000,
        ..submission()
    };
    let delay = project_delay(&row, None, 1_000).unwrap();
    assert_eq!(delay.source, "desktop/device-a");
    assert_eq!(delay.integration, 42);
    assert_eq!(delay.command, None);
    assert_eq!(delay.retry_at_ms, Some(12_000));
    assert!(!delay.blocker.contains("Einreichung 42"));
    assert!(delay.blocker.contains(&"b".repeat(40)));
    assert!(delay.blocker.contains("fetch endete mit Exit-Code 128"));
    assert!(delay.blocker.contains("connection reset by peer"));
    assert!(delay.blocker.contains("automatisch erneut"));
    assert_eq!(project_delay(&row, None, 12_001).unwrap().retry_at_ms, None);
}

#[test]
fn stateless_sync_delay_identifies_shared_worktree_owner_only_for_unassigned_conflict() {
    let owner = CommandId::new();
    let mut row = DelayEvidence {
        status: "conflict".into(),
        busy: ExecutionEvidence {
            command: Some(owner),
            state: Some("accepted".into()),
            blocker: Some("opencode_unavailable".into()),
            retry_at_ms: Some(5_000),
        },
        busy_integration: Some(41),
        busy_detail: Some("Session api-main: connection refused".into()),
        ..submission()
    };
    let delay = project_delay(&row, None, 1_000).unwrap();
    assert_eq!(delay.command, Some(owner));
    assert_eq!(delay.integration, 42);
    assert_eq!(delay.retry_at_ms, Some(5_000));
    assert!(!delay.blocker.contains(&owner.to_string()));
    assert!(delay.blocker.contains("durch Einreichung 41"));
    assert!(delay
        .blocker
        .contains("gemeinsame Integrator-Arbeitsbereich"));
    assert!(delay.blocker.contains("OpenCode-Dienst nicht erreichen"));
    assert!(delay
        .blocker
        .contains("Session api-main: connection refused"));
    row.status = "queued".into();
    assert!(project_delay(&row, None, 1_000).is_none());
    row.status = "conflict".into();
    row.base = Some("c".repeat(40));
    assert!(project_delay(&row, None, 1_000).is_none());
    row.base = row.head.clone();
    row.execution.command = Some(CommandId::new());
    assert!(project_delay(&row, None, 1_000).is_none());
    row.execution.command = None;
    row.busy = ExecutionEvidence::default();
    assert!(project_delay(&row, None, 1_000).is_none());
}

#[test]
fn stateless_sync_delay_excludes_intent_validation_and_already_completed_submissions() {
    let mut row = submission();
    row.source = "intent/command-a".into();
    row.paused = true;
    assert!(project_delay(&row, None, 1_000).is_none());
    row.source = "desktop/device-a".into();
    row.status = "integrated".into();
    assert!(project_delay(&row, None, 1_000).is_none());
    row.status = "queued".into();
    row.paused = false;
    row.processing_until_ms = 9_000;
    assert!(project_delay(&row, None, 1_000).is_none());
}

#[test]
fn stateless_sync_delay_preserves_question_owner_and_concrete_model_error() {
    let owner = CommandId::new();
    let mut row = DelayEvidence {
        status: "conflict".into(),
        question: Some((
            owner,
            "question-3".into(),
            "Konfliktstrategie wählen".into(),
        )),
        retry_at_ms: 9_000,
        ..submission()
    };
    let delay = project_delay(&row, None, 1_000).unwrap();
    assert_eq!(delay.command, Some(owner));
    assert_eq!(delay.retry_at_ms, None);
    assert!(delay.blocker.contains("question-3"));
    assert!(delay.blocker.contains("Konfliktstrategie wählen"));
    row.question = None;
    let delay =
        project_delay(&row, Some("Modellzugang Provider-A ist deaktiviert"), 1_000).unwrap();
    assert_eq!(delay.command, None);
    assert!(delay
        .blocker
        .contains("Modellzugang Provider-A ist deaktiviert"));
}

#[test]
fn stateless_sync_delay_redacts_diagnostics_without_losing_submission_or_git_context() {
    let row = DelayEvidence {
        git_failed: true,
        git_action: Some("fetch".into()),
        git_exit: Some(128),
        git_stderr: Some("Authorization: Bearer private-value\nfatal: connection reset".into()),
        ..submission()
    };
    let delay = project_delay(&row, None, 1_000).unwrap();
    assert!(!delay.blocker.contains("private-value"));
    assert!(!delay.blocker.contains("Einreichung 42"));
    assert!(delay.blocker.contains(&"b".repeat(40)));
    assert!(delay.blocker.contains("fetch"));
    assert!(delay.blocker.contains("fatal: connection reset"));
    assert!(delay.blocker.contains("REDACTED"));
}

#[test]
fn stateless_sync_delay_does_not_invent_a_reason_from_a_retry_timer_alone() {
    let row = DelayEvidence {
        retry_at_ms: 9_000,
        ..submission()
    };
    assert!(project_delay(&row, None, 1_000).is_none());
}

#[test]
fn stateless_sync_delay_respects_explicit_stop_instead_of_promising_automatic_execution() {
    let owner = CommandId::new();
    let row = DelayEvidence {
        stopped: Some((owner, "session".into())),
        command: Some(owner),
        status: "conflict".into(),
        execution: ExecutionEvidence {
            command: Some(owner),
            state: Some("failed".into()),
            ..Default::default()
        },
        retry_at_ms: 9_000,
        ..submission()
    };
    let delay = project_delay(&row, None, 1_000).unwrap();
    assert_eq!(delay.command, Some(owner));
    assert_eq!(delay.retry_at_ms, None);
    assert!(delay.blocker.contains("ausdrücklich unterbrochen"));
    assert!(!delay.blocker.contains("automatisch"));
}

#[test]
fn stateless_sync_delay_does_not_invent_git_exit_or_transport_cause_for_processing_failure() {
    let row = DelayEvidence {
        git_failed: true,
        retry_at_ms: 9_000,
        ..submission()
    };
    let delay = project_delay(&row, None, 1_000).unwrap();
    assert!(delay.blocker.contains("Verarbeitung"));
    assert!(delay.blocker.contains("keinen Fehlertext gespeichert"));
    assert!(!delay.blocker.contains("Exit-Code"));
    assert!(!delay.blocker.contains("Verbindung"));
}

#[test]
fn stateless_sync_delay_project_pause_is_not_attributed_to_an_assigned_agent() {
    let row = DelayEvidence {
        command: Some(CommandId::new()),
        paused: true,
        retry_at_ms: 9_000,
        ..submission()
    };
    let delay = project_delay(&row, None, 1_000).unwrap();
    assert_eq!(delay.command, None);
    assert_eq!(delay.retry_at_ms, None);
    assert!(delay.blocker.contains("Projekt ist pausiert"));
}

#[test]
fn stateless_sync_delay_git_action_skips_hooks_configuration_and_other_global_options() {
    for (arguments, expected) in [
        (
            vec!["-c", "core.hooksPath=/dev/null", "fetch", "origin"],
            Some("fetch"),
        ),
        (
            vec![
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "merge.renames=true",
                "merge-tree",
            ],
            Some("merge-tree"),
        ),
        (
            vec!["-C", "/repo", "--git-dir", "/repo/.git", "status"],
            Some("status"),
        ),
        (
            vec![
                "--git-dir=/repo/.git",
                "-ccore.hooksPath=/dev/null",
                "update-ref",
            ],
            Some("update-ref"),
        ),
        (vec!["-c"], None),
        (vec![], None),
    ] {
        let arguments = arguments.into_iter().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(git_subcommand(&arguments), expected);
    }
}
