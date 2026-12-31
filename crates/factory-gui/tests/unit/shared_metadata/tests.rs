use super::*;
#[test]
fn shared_scope_ignores_paging_but_never_crosses_project_selection() {
    let first = ViewQuery {
        project: Some(ProjectId::new()),
        ..Default::default()
    };
    let mut second = first.clone();
    second.before_id = Some("cursor".into());
    second.q = "search".into();
    assert!(same_scope(&first, &second));
    second.navigation_project = Some(ProjectId::new());
    assert!(!same_scope(&first, &second));
}
#[test]
fn shared_reuse_preserves_live_context_and_rejects_restarts() {
    let mut first = crate::scroll_window::tests::page(
        &serde_json::from_value(serde_json::json!({
            "protocol_version":factory_protocol::PROTOCOL_VERSION,"server_version":"test",
            "boot_id":BootId::new(),"revision":1,"runners":[],
        }))
        .unwrap(),
        25,
    );
    first
        .snapshot
        .server_capabilities
        .push(SHARED_METADATA_CAPABILITY.into());
    first
        .snapshot
        .runner_names
        .insert(RunnerId::new(), "runner".into());
    let project = ProjectId::new();
    first.project_picker.insert(
        project,
        ProjectPickerEntry {
            has_logo: true,
            overview_attention: Some(OverviewAttention::Working),
            ..Default::default()
        },
    );
    let query = ViewQuery::default();
    let mut shared = Shared::default();
    assert!(shared.receive(&query, &mut first));
    let request = shared.prepare(&query);
    assert_eq!(request.shared_boot, Some(first.snapshot.boot_id));
    let mut next = first.clone();
    next.snapshot
        .server_capabilities
        .push(SHARED_UNCHANGED.into());
    next.snapshot.runner_names.clear();
    next.project_picker = [(
        project,
        ProjectPickerEntry {
            validation_script: Some(true),
            validation_script_observation: Some(
                factory_protocol::project_sync::ObservationStatus::Ready,
            ),
            ..Default::default()
        },
    )]
    .into();
    next.counts.clear();
    assert!(shared.receive(&query, &mut next));
    assert_eq!(next.snapshot.runner_names, first.snapshot.runner_names);
    assert!(next.project_picker[&project].has_logo);
    assert_eq!(
        next.project_picker[&project].overview_attention,
        Some(OverviewAttention::Working)
    );
    assert_eq!(next.project_picker[&project].validation_script, Some(true));
    assert!(
        next.counts.is_empty(),
        "Live content must not be copied from the old response"
    );
    next.snapshot.boot_id = BootId::new();
    assert!(!shared.receive(&query, &mut next));
    assert!(shared.prepare(&query).shared_since.is_none());
}
