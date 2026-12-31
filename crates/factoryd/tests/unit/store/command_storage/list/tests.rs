use super::*;

#[test]
fn stateless_runner_presence_query_selects_latest_per_session_without_quadratic_rescans() {
    let sql = presence_sql();
    assert!(sql.contains("MAX(c.rowid) OVER(PARTITION BY c.kind,CASE WHEN c.kind='run_agent'"));
    assert!(sql.contains("THEN COALESCE(a.continuation_root,c.id) ELSE c.stream_id END"));
    assert!(sql.contains("WHERE c.runner_id=$1 AND (c.kind='run_agent' OR (c.kind='prepare_workspace' AND c.state='succeeded'))"));
    assert!(sql.contains("FROM candidates x WHERE (rowid=latest OR rowid IS NULL)"));
    assert!(sql.contains("kind='prepare_workspace' OR NOT EXISTS("));
    assert!(sql.contains("session_closures sc WHERE sc.root_command_id=x.root"));
    assert!(sql.ends_with("ORDER BY rowid NULLS FIRST"));
    assert_eq!(sql.matches("FROM commands ").count(), 1);
    for forbidden in [
        "JOIN commands ",
        "command_progress",
        "command_results",
        "summary_utf8",
        "prompt_utf8",
    ] {
        assert!(!sql.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn stateless_presence_routes_only_session_and_workspace_metadata_to_their_batches() {
    let agent = CommandId::new();
    let workspace = CommandId::new();
    let continuation = CommandId::new();
    let (agents, workspaces) = presence_metadata_ids(
        [
            (agent, CommandKind::RunAgent),
            (workspace, CommandKind::PrepareWorkspace),
            (CommandId::new(), CommandKind::Checkpoint),
            (continuation, CommandKind::RunAgent),
        ]
        .into_iter(),
    );
    assert_eq!(agents, [agent.to_string(), continuation.to_string()]);
    assert_eq!(workspaces, [workspace.to_string()]);
    assert_eq!(presence_metadata_ids(std::iter::empty()), (vec![], vec![]));
}

#[test]
fn stateless_command_list_reads_metadata_not_execution_inputs() {
    for sql in [AGENT_COLUMNS, PROGRESS_COLUMNS, RESULT_COLUMNS] {
        for forbidden in [
            "json",
            "prompt_utf8",
            "user_prompt",
            "toolchain",
            "start_command",
            "test_command",
            "input_blobs",
            "content",
            "local_mcps",
        ] {
            assert!(!sql.contains(forbidden));
        }
    }
    for sql in [PROGRESS_COLUMNS, RESULT_COLUMNS] {
        assert!(sql.contains("FROM 1 FOR 644"));
    }
    assert!(PROGRESS_COLUMNS.contains(" AS progress_id"));
    assert!(RESULT_COLUMNS.contains(" AS result_id"));
    assert!(RESULT_COLUMNS.contains(" AS result_preview"));
    assert!(!RESULT_COLUMNS.contains(" AS preview"));
}

#[test]
fn stateless_command_list_previews_preserve_unicode_boundaries_nuls_and_publication_markers() {
    for text in [
        "Original\0λ\\u0000".to_owned(),
        "🙂".repeat(200),
        "λ".repeat(400),
    ] {
        let prefix = text.as_bytes().iter().take(644).copied().collect();
        let expected = if text.chars().count() > 160 {
            text.chars().take(159).chain(std::iter::once('…')).collect()
        } else {
            text.clone()
        };
        assert_eq!(preview(prefix).unwrap(), expected);
    }
    assert_eq!(preview(vec![b'a', 0xf0, 0x9f]).unwrap(), "a");
    assert!(preview(vec![0xff, b'a']).is_err());
    assert_eq!(
        markers(None, true, true),
        format!("\n{MERGER_RECOVERY_PROMPT_MARKER}\n{REVIEWED_MERGER_POLICY}")
    );
    let id = CommandId::new().to_string();
    assert_eq!(
        markers(Some(id.clone()), false, false),
        format!("{DIRECT_MERGE_PREFIX}{id}")
    );
}
