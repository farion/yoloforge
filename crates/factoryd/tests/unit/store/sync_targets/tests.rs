#[test]
fn stateless_runner_requests_survive_offline_restarts_and_deduplicate_completed_delivery() {
    let schema=include_str!("../../../../postgres/166_runner_checkout_sync.sql");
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
    let schema=include_str!("../../../../postgres/081_sync_targets.sql");
    for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {
        assert!(!schema.contains(forbidden));
    }
    for required in ["PRIMARY KEY(project_id,desktop_id)","processing_token","project_mergers",
        "project_merger_prompts_pending","WHERE command_id IS NULL"] {
        assert!(schema.contains(required));
    }
}
