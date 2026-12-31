use super::*;

#[test]
fn stateless_cold_timeline_backfill_notifies_only_pending_readers_and_revisions() {
    let project = ProjectId::new();
    let mut backlog = Backfill::default();
    backlog.observed_missing.insert((project, 17));
    for id in 1..=16 {
        assert!(!backlog.published(project, id, false));
    }
    assert!(!backlog.published(ProjectId::new(), 17, false));
    assert!(backlog.published(project, 17, false));
    assert!(!backlog.published(project, 17, false));
    assert!(backlog.published(project, 17, true));
    assert!(backlog.observed_missing.is_empty());
}

#[test]
fn stateless_integration_backfill_keeps_deadline_across_unrelated_desktop_events() {
    let project = ProjectId::new();
    let changed = BTreeSet::from([project]);
    let mut backlog = Backfill::default();
    let mut rows = (1..=3 * BATCH as u64)
        .map(|id| (project, id, 1, false))
        .collect::<Vec<_>>();
    let (first, remaining, due) = backlog.select(&changed, rows.clone(), 100);
    assert_eq!(first, rows[..BATCH]);
    assert_eq!(remaining, changed);
    rows.drain(..BATCH);
    for now in [101, 200, due - 1] {
        assert_eq!(
            backlog.select(&changed, rows.clone(), now),
            (vec![], changed.clone(), due)
        );
    }
    rows[3].2 += 1;
    let (edited, _, next) = backlog.select(&changed, rows.clone(), due - 1);
    assert_eq!(edited, [rows.remove(3)]);
    assert_eq!(next, due);
    assert_eq!(backlog.select(&changed, rows.clone(), due).0, rows[..BATCH]);
}

#[test]
fn stateless_integration_projection_only_rebuilds_missing_or_changed_revisions() {
    let project = ProjectId::new();
    let rows = vec![
        (project, 10, 3, false),
        (project, 11, 8, false),
        (project, 12, 4, false),
    ];
    let value = factory_protocol::desktop_reads::IntentIntegration {
        progress: serde_json::from_value(serde_json::json!({
            "integration":10,"status":"integrated","working":false,"target_confirmed":false
        }))
        .unwrap(),
        steps: vec![],
        timeline: None,
    };
    let cached = BTreeMap::from([
        (
            10,
            Arc::new(Sample {
                project,
                revision: 3,
                value: value.clone(),
            }),
        ),
        (
            11,
            Arc::new(Sample {
                project,
                revision: 7,
                value,
            }),
        ),
    ]);
    assert_eq!(pending(rows.iter(), &cached), rows[1..]);
    let moved = [(ProjectId::new(), 10, 3, false)];
    assert_eq!(
        pending(moved.iter(), &cached),
        moved,
        "A cached observation cannot cross project ownership"
    );
    assert!(BATCH > 0 && BATCH <= 32);
    let mut cache = super::super::read_observations::Observations::default();
    cache.integrations = cached;
    let hit = observed_sample(&mut cache, project, 10).unwrap();
    assert!(Arc::ptr_eq(&hit, &cache.integrations[&10]));
    assert!(cache.integration_backfill.observed_missing.is_empty());
    let other = moved[0].0;
    assert!(observed_sample(&mut cache, other, 10).is_none());
    assert!(observed_sample(&mut cache, project, 12).is_none());
    assert_eq!(
        cache.integration_backfill.observed_missing,
        BTreeSet::from([(other, 10), (project, 12)])
    );
    assert!(cache.integration_backfill.pending.is_empty());
}

#[test]
fn stateless_integration_revision_feed_covers_timeline_sources_without_document_copies() {
    let sql = concat!(
        include_str!("../../../postgres/current/integration_reads.sql"),
        include_str!("../../../postgres/current/integration_lookup.sql")
    )
    .replace("\r\n", "\n");
    assert!(!sql.contains(" ON project_mergers\n"));
    assert!(!sql.contains("JOIN project_mergers m ON m.project_id=i.project_id"));
    assert!(sql.contains(
        "ON project_merger_git_operations(project_id,integration_sequence,sequence DESC);"
    ));
    assert!(sql.contains("ON project_validation_runs(integration,sequence DESC)"));
    for relation in [
        "project_integrations",
        "project_validation_runs",
        "integration_merger_commands",
        "project_handoffs",
        "project_merger_git_operations",
        "project_merger_git_arguments",
        "project_merger_git_output",
        "commands",
        "command_agents",
        "command_results",
        "factory_merger_executions",
        "tickets",
        "runner_identities",
        "project_local_targets",
        "release_agents",
    ] {
        assert!(
            sql.contains(&format!(" ON {relation}\n")),
            "Missing invalidation for {relation}"
        );
    }
    assert!(sql.contains("OLD IS NOT DISTINCT FROM NEW"));
    let table = sql
        .split("CREATE TABLE integration_read_revisions")
        .nth(1)
        .unwrap()
        .split(");")
        .next()
        .unwrap();
    assert!(table.contains("REFERENCES project_integrations(sequence) ON DELETE CASCADE"));
    assert!(!table.contains("json") && !table.contains("timeline"));
}
