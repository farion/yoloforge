use super::*;

#[test]
fn stateless_integration_projection_only_rebuilds_missing_or_changed_revisions() {
    let project=ProjectId::new();
    let rows=vec![(project,10,3,false),(project,11,8,false),(project,12,4,false)];
    let value=factory_protocol::desktop_reads::IntentIntegration {
        progress:serde_json::from_value(serde_json::json!({
            "integration":10,"status":"integrated","working":false,"target_confirmed":false
        })).unwrap(),
        steps:vec![],timeline:None,
    };
    let cached=BTreeMap::from([
        (10,Arc::new(Sample {project,revision:3,value:value.clone()})),
        (11,Arc::new(Sample {project,revision:7,value})),
    ]);
    assert_eq!(pending(rows.iter(),&cached),rows[1..]);
    let moved=[(ProjectId::new(),10,3,false)];
    assert_eq!(pending(moved.iter(),&cached),moved,"A cached observation cannot cross project ownership");
    assert!(BATCH>0 && BATCH<=32);
    let source=include_str!("../../../src/store/integration_observations.rs");
    let request=source.split("fn observed_intent_integration").nth(1).unwrap()
        .split("fn continue_integration_observations").next().unwrap();
    assert!(!request.contains("integration_projection("));
    assert!(!request.contains("factory_background_enqueue"));
}

#[test]
fn stateless_integration_revision_feed_covers_timeline_sources_without_document_copies() {
    let sql=concat!(include_str!("../../../postgres/current/integration_reads.sql"),
        include_str!("../../../postgres/current/integration_lookup.sql")).replace("\r\n","\n");
    assert!(!sql.contains(" ON project_mergers\n"));
    assert!(!sql.contains("JOIN project_mergers m ON m.project_id=i.project_id"));
    assert!(sql.contains("ON project_merger_git_operations(project_id,integration_sequence,sequence DESC);"));
    assert!(sql.contains("ON project_validation_runs(integration,sequence DESC)"));
    for relation in ["project_integrations","project_validation_runs","integration_merger_commands",
        "project_handoffs","project_merger_git_operations","project_merger_git_arguments",
        "project_merger_git_output","commands","command_agents","command_results",
        "factory_merger_executions","tickets","runner_identities","project_local_targets","release_agents"] {
        assert!(sql.contains(&format!(" ON {relation}\n")),"Missing invalidation for {relation}");
    }
    assert!(sql.contains("OLD IS NOT DISTINCT FROM NEW"));
    let table=sql.split("CREATE TABLE integration_read_revisions").nth(1).unwrap().split(");").next().unwrap();
    assert!(table.contains("REFERENCES project_integrations(sequence) ON DELETE CASCADE"));
    assert!(!table.contains("json") && !table.contains("timeline"));
}
