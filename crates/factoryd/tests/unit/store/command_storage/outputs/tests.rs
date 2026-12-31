use super::*;

#[test]
fn stateless_interrupted_snapshot_retains_snapshot_evidence_but_enters_recovery_not_review() {
    let report = format!("{PUBLICATION_PREPARED_PREFIX}\n{NO_GIT_CHANGES_MARKER}\n{SESSION_STOPPED_PREFIX}\nOriginal\0λ");
    let mut output = CommandOutput::Agent {
        agent: AgentProgress {
            session_id: "session".into(),
            message_id: "message".into(),
            phase: AgentPhase::Succeeded,
            summary: report.clone(),
        },
    };
    normalize_implementation_result(&mut output);
    let fields = Fields::from_output(&output);
    assert_eq!(fields.agent_phase, Some("failed"));
    assert!(
        fields.session_stopped,
        "The indexed recovery predicate must include legacy snapshots"
    );
    assert!(
        fields.publication_prepared,
        "Keep snapshot availability independent of execution"
    );
    assert!(!fields.publication_confirmed);
    assert_eq!(fields.agent_summary.as_deref(), Some(report.as_bytes()));
}

#[test]
fn stateless_command_outputs_have_exact_arity_and_keep_native_nul_as_original_text_bytes() {
    assert_eq!(FIELDS.split(',').count(), 45);
    let values = Fields::from_output(&CommandOutput::Agent {
        agent: AgentProgress {
            session_id: "session".into(),
            message_id: "message".into(),
            phase: AgentPhase::Finalizing,
            summary: "Original\0λ\\u0000".into(),
        },
    });
    assert_eq!(
        values.agent_summary.as_deref(),
        Some("Original\0λ\\u0000".as_bytes())
    );
    assert_eq!(values.kind, "agent");
    assert_eq!(values.values(CommandId::new()).len(), 46);
    assert!(values.git_summary.is_none());
    assert!(values.error.is_none());
    let checkpoint = Fields::from_output(&CommandOutput::Checkpoint {
        checkpoint: GitCheckpoint {
            commit: "a".repeat(40),
            parent: "b".repeat(40),
            tree: "c".repeat(40),
            bundle_path: "original".into(),
            bundle_sha256: "d".repeat(64),
            bundle_bytes: u64::MAX,
            manifest_path: "original-manifest".into(),
        },
    });
    assert_eq!(checkpoint.checkpoint_bytes, Some(u64::MAX));
}

#[test]
fn stateless_command_publication_flags_match_native_and_legacy_evidence_without_read_time_parsing()
{
    for summary in ["Nothing published",PUBLICATION_CONFIRMED_PREFIX,PUBLICATION_BLOCKED_PREFIX,
        PUBLICATION_CONFLICT_PREFIX,"Original\n\nErgebnis automatisch im Projektordner bereitgestellt: target",
        "Original\nErgebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert: conflict",
        "Native\0text λ"] {
        let fields=Fields::from_output(&CommandOutput::Agent {agent:AgentProgress {
            session_id:"session".into(),message_id:"message".into(),phase:AgentPhase::Succeeded,summary:summary.into(),
        }});
        assert_eq!(fields.publication_confirmed,publication_was_confirmed(summary));
        assert_eq!(fields.publication_confirmed_prefix,summary.starts_with(PUBLICATION_CONFIRMED_PREFIX));
        assert_eq!(fields.publication_blocked,publication_was_blocked(summary));
        assert_eq!(fields.agent_summary.as_deref(),Some(summary.as_bytes()));
    }
}
