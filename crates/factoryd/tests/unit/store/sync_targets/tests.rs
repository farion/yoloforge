use super::*;

#[test]
fn stateless_sync_delay_updates_notify_only_changed_metadata_of_actual_dependencies() {
    for (metadata_changed, dependent, expected) in [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let mut published = false;
        notify_delay_change(metadata_changed, dependent, || {
            published = true;
            Ok(())
        })
        .unwrap();
        assert_eq!(published, expected);
    }
    assert!(matches!(
        notify_delay_change(true, true, || Err(StoreError::Internal)),
        Err(StoreError::Internal)
    ));
}

#[test]
fn stateless_runner_requests_survive_offline_restarts_and_deduplicate_completed_delivery() {
    let schema = include_str!("../../../../postgres/current/runner_checkouts.sql");
    assert!(schema.contains("request_id text PRIMARY KEY"));
    assert!(schema.contains("FOREIGN KEY(project_id,runner_id)"));
    assert!(schema.contains("WHERE NOT completed"));
    for forbidden in [
        "json",
        "lease_until",
        "expires",
        "online",
        "integration_request",
    ] {
        assert!(!schema.contains(forbidden));
    }
    assert!(schema.contains("completed boolean NOT NULL DEFAULT false"));
    assert!(schema.contains("sequence bigint GENERATED ALWAYS AS IDENTITY UNIQUE"));
    assert_eq!(INSERT_REQUEST.split_whitespace().collect::<Vec<_>>().join(" "),
        "INSERT INTO runner_checkout_requests(request_id,project_id,runner_id) VALUES($1,$2,$3) ON CONFLICT(request_id) DO NOTHING");
    assert_eq!(
        REQUEST_OWNER,
        "SELECT project_id=$2 AND runner_id=$3 FROM runner_checkout_requests WHERE request_id=$1"
    );
    assert!(RUNNER_CHECKOUTS.split_whitespace().collect::<Vec<_>>().join(" ").contains(
        "(SELECT request_id FROM runner_checkout_requests q WHERE q.project_id=t.project_id AND q.runner_id=t.runner_id AND NOT q.completed ORDER BY sequence LIMIT 1)"));
    assert_eq!(COMPLETE_REQUEST.split_whitespace().collect::<Vec<_>>().join(" "),
        "UPDATE runner_checkout_requests SET completed=true WHERE project_id=$1 AND runner_id=$2 AND request_id=$3 AND NOT completed");
}

#[test]
fn stateless_only_new_requests_notify_the_owner_and_reusing_another_owners_id_fails() {
    assert!(request_inserted(1, true).unwrap());
    assert!(!request_inserted(0, true).unwrap());
    assert!(matches!(
        request_inserted(0, false),
        Err(StoreError::RequestConflict)
    ));
}

#[test]
fn stateless_identical_local_reports_do_not_become_sync_changes_as_they_age() {
    let sql = REPORT_LOCAL
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(sql.contains(concat!(
        "WHERE (t.name,t.path,t.commit_oid,t.phase,t.auto_submit_at_ms,t.error) ",
        "IS DISTINCT FROM (excluded.name,excluded.path,excluded.commit_oid,excluded.phase,excluded.auto_submit_at_ms,excluded.error) ",
        "RETURNING 1) SELECT EXISTS(SELECT 1 FROM written), ",
        "NOT EXISTS(SELECT 1 FROM project_local_targets ",
        "WHERE project_id=$1 AND desktop_id=$2 AND path=$4 AND commit_oid IS NOT DISTINCT FROM $5) ",
        "FROM active_projects WHERE id=$1"
    )));
}

#[test]
fn stateless_local_receipts_publish_only_checkout_changes_and_only_git_inputs_schedule_distances() {
    for (changed, git_changed, event, distances) in [
        (false, false, false, false),
        (false, true, false, false),
        (true, false, true, false),
        (true, true, true, true),
    ] {
        let mut published = false;
        let mut scheduled = false;
        notify_local_report(
            changed,
            git_changed,
            || {
                published = true;
                Ok(())
            },
            || scheduled = true,
        )
        .unwrap();
        assert_eq!(published, event);
        assert_eq!(scheduled, distances);
    }
    assert!(matches!(
        notify_local_report(
            true,
            true,
            || Err(StoreError::Internal),
            || panic!("failed publication must not schedule work")
        ),
        Err(StoreError::Internal)
    ));
}

#[test]
fn stateless_local_target_presence_is_transport_membership_independent_of_report_timestamp() {
    let desktop = RequestId::new();
    let report = wire::TargetReport {
        name: "Laptop".into(),
        path: "/work/project".into(),
        commit: None,
        phase: wire::TargetPhase::Waiting,
        auto_submit_at_ms: None,
    };
    for (seen, online) in [(1, true), (crate::unix_ms(), false)] {
        let target = local_target(desktop, report.clone(), seen, online, None);
        assert_eq!(target.connected, Some(online));
        assert_eq!(target.seen_ms, seen);
    }
    assert_eq!(LOCAL_TARGETS.split_whitespace().collect::<Vec<_>>().join(" "),concat!(
        "SELECT desktop_id,name,path,commit_oid,phase, seen_ms,auto_submit_at_ms,desktop_id=ANY($3::text[]) AS connected,error ",
        "FROM project_local_targets WHERE project_id=$1 AND desktop_id>$2 ORDER BY desktop_id LIMIT $4"
    ));
}

#[test]
fn stateless_offline_copy_keeps_last_evidence_but_does_not_claim_running_work() {
    let report = wire::TargetReport {
        name: "Desktop".into(),
        path: "/work/project".into(),
        commit: Some("a".repeat(40)),
        phase: wire::TargetPhase::Syncing,
        auto_submit_at_ms: None,
    };
    let desktop = RequestId::new();
    let online = local_target(desktop, report.clone(), 123, true, None);
    assert_eq!(online.phase, wire::TargetPhase::Syncing);
    let offline = local_target(
        desktop,
        report.clone(),
        123,
        false,
        Some("fetch reset".into()),
    );
    assert_eq!(offline.phase, wire::TargetPhase::Unavailable);
    assert_eq!(offline.connected, Some(false));
    assert_eq!(offline.seen_ms, 123);
    assert_eq!(offline.commit, report.commit);
    assert_eq!(offline.error.as_deref(), Some("fetch reset"));
    let recovered = local_target(desktop, report, 456, true, None);
    assert_eq!(recovered.phase, wire::TargetPhase::Syncing);
    assert!(recovered.error.is_none());
}

#[test]
fn stateless_sync_revision_decodes_full_unsigned_numeric_range() {
    assert_eq!(super::parse_revision("0").unwrap(), 0);
    assert_eq!(
        super::parse_revision("18446744073709551615").unwrap(),
        u64::MAX
    );
    for invalid in ["-1", "18446744073709551616", "1.5", ""] {
        assert!(super::parse_revision(invalid).is_err());
    }
}

#[test]
fn stateless_sync_revision_updates_return_numeric_as_text() {
    assert_eq!(
        PUBLISH_REVISION,
        "UPDATE project_sync SET revision=revision+1 WHERE project_id=$1 RETURNING revision::text"
    );
}

#[test]
fn stateless_sync_schema_keeps_targets_queues_and_claims_relational() {
    let schema = concat!(
        include_str!("../../../../postgres/current/integration_support.sql"),
        include_str!("../../../../postgres/current/integrations.sql")
    );
    for forbidden in ["json", "payload", "CREATE VIEW", "CREATE TRIGGER"] {
        assert!(!schema.contains(forbidden));
    }
    for required in [
        "PRIMARY KEY(project_id,desktop_id)",
        "processing_token",
        "project_mergers",
        "project_merger_prompts_pending",
        "WHERE command_id IS NULL",
    ] {
        assert!(schema.contains(required));
    }
}
