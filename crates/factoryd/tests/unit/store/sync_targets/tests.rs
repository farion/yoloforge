#[test]
fn stateless_runner_requests_survive_offline_restarts_and_deduplicate_completed_delivery() {
    let schema=include_str!("../../../../postgres/current/runner_checkouts.sql");
    assert!(schema.contains("request_id text PRIMARY KEY"));
    assert!(schema.contains("FOREIGN KEY(project_id,runner_id)"));
    assert!(schema.contains("WHERE NOT completed"));
    for forbidden in ["json","lease_until","expires","online","integration_request"] {
        assert!(!schema.contains(forbidden));
    }
    let source=include_str!("../../../../src/store/sync_targets.rs").split("#[cfg(test)]").next().unwrap();
    assert!(source.contains("ON CONFLICT(request_id) DO NOTHING"));
    assert!(source.contains("request_id=$3 AND NOT completed"));
    assert!(source.contains("ORDER BY sequence LIMIT 1"));
    assert!(source.contains("if count>0"));
}

#[test]
fn stateless_identical_local_reports_do_not_become_sync_changes_as_they_age() {
    let source=include_str!("../../../../src/store/sync_targets.rs");
    let report=source.split("pub(crate) fn report_local_target(").nth(1).unwrap()
        .split("pub(crate) fn remove_local_target(").next().unwrap();
    let comparison=report.split_once("WHERE (t.name,").unwrap().1.split_once("RETURNING 1").unwrap().0;
    for field in ["excluded.name","excluded.path","excluded.commit_oid","excluded.phase",
        "excluded.auto_submit_at_ms","excluded.error","IS DISTINCT FROM"] {
        assert!(comparison.contains(field),"Missing actual checkout input {field}");
    }
    assert!(!comparison.contains("seen_ms"));
    assert!(!comparison.contains("FRESHNESS"));
    let compact = report.split_whitespace().collect::<String>();
    let guarded = compact.split_once("ifchanged{").unwrap().1.split_once('}').unwrap().0;
    assert!(!report.contains("sync_targets::changed("),"Receipts must not wake the reporting checkout");
    assert!(report.contains("path=$4 AND commit_oid IS NOT DISTINCT FROM $5"));
    for call in ["publish_revision(&db,project,\"project.checkout\")?;", "ifgit_changed{db.sync_project_on_commit(project);"] {
        assert!(guarded.contains(call), "{call} must depend on changed checkout inputs");
        assert_eq!(compact.matches(call).count(), 1, "Duplicate sync trigger: {call}");
    }
    let reads=include_str!("../../../../src/store/project_sync_storage.rs");
    assert!(reads.contains("db.connected_sync_desktops()"),"Presence remains transport-owned");
    let local_reads=source.split("fn local_target_entries(").nth(1).unwrap();
    assert!(local_reads.contains("desktop_id=ANY($3::text[])"));
    assert!(local_reads.contains("connected:Some(row.get(7)?)"));
    assert!(!local_reads.contains("CASE WHEN"),"Do not fabricate Git report timestamps to express presence");
    assert!(!reads.contains("wire::LOCAL_TARGET_FRESHNESS_MS"),"Report age cannot establish a live connection");
}
#[test]
fn sync_revision_decodes_full_unsigned_numeric_range() {
    assert_eq!(super::parse_revision("0").unwrap(),0);
    assert_eq!(super::parse_revision("18446744073709551615").unwrap(),u64::MAX);
    for invalid in ["-1","18446744073709551616","1.5",""] {
        assert!(super::parse_revision(invalid).is_err());
    }
}

#[test]
fn sync_revision_updates_return_numeric_as_text() {
    for source in [include_str!("../../../../src/store/sync_targets.rs"),include_str!("../../../../src/store/project_integrations.rs")] {
        let source=source.split("#[cfg(test)]").next().unwrap();
        assert!(source.contains("RETURNING revision::text"));
        assert!(source.contains("decode_revision"));
    }
}

#[test]
fn stateless_sync_schema_keeps_targets_queues_and_claims_relational() {
    let schema=concat!(include_str!("../../../../postgres/current/integration_support.sql"),
        include_str!("../../../../postgres/current/integrations.sql"));
    for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {
        assert!(!schema.contains(forbidden));
    }
    for required in ["PRIMARY KEY(project_id,desktop_id)","processing_token","project_mergers",
        "project_merger_prompts_pending","WHERE command_id IS NULL"] {
        assert!(schema.contains(required));
    }
}
