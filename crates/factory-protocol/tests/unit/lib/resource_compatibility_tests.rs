use super::*;

#[test]
fn telemetry_samples_remain_optional_when_no_sample_is_available() {
    let heartbeat: Heartbeat = serde_json::from_value(serde_json::json!({
        "registration_id": RegistrationId::new(),
        "opencode": {"status": "not_configured"}
    }))
    .unwrap();
    assert!(heartbeat.resources.is_none());
    assert!(serde_json::to_value(heartbeat)
        .unwrap()
        .get("resources")
        .is_none());
    let presence: DesktopPresence = serde_json::from_value(serde_json::json!({
        "runners": [], "instances": [], "clients": []
    }))
    .unwrap();
    assert!(presence.server_resources.is_none());
    assert!(presence.project_sync.is_none());
    assert!(presence.runner_activity.is_none());
    assert!(presence.runner_work.is_none());
}

#[test]
fn presence_preserves_global_project_sync_and_distinguishes_empty_from_missing() {
    let project = ProjectId::new();
    let mut presence = DesktopPresence {
        connected_desktops: None,
        server_resources: None,
        runners: vec![],
        instances: vec![],
        clients: vec![],
        runner_activity: Some(Default::default()),
        runner_work: Some(Default::default()),
        project_sync: Some(Default::default()),
    };
    assert_eq!(
        serde_json::to_value(&presence).unwrap()["project_sync"],
        serde_json::json!({})
    );
    assert_eq!(
        serde_json::to_value(&presence).unwrap()["runner_activity"],
        serde_json::json!({})
    );
    assert!(serde_json::to_value(&presence)
        .unwrap()
        .get("connected_desktops")
        .is_none());
    presence.connected_desktops = Some(vec![]);
    assert_eq!(
        serde_json::to_value(&presence).unwrap()["connected_desktops"],
        serde_json::json!([])
    );
    presence.connected_desktops = Some(vec![RequestId::new()]);
    presence.runner_activity.as_mut().unwrap().insert(
        RunnerId::new(),
        RunnerActivity {
            running: 2,
            waiting: 1,
            queued: 0,
        },
    );
    presence.project_sync.as_mut().unwrap().insert(
        project,
        project_sync::HeaderProject {
            head: Some("a".repeat(40)),
            conflicted: false,
            integration: project_sync::IntegrationActivity {
                waiting: 1,
                working: true,
                blocked: false,
                ..Default::default()
            },
        },
    );
    let decoded: DesktopPresence =
        serde_json::from_value(serde_json::to_value(&presence).unwrap()).unwrap();
    assert_eq!(decoded.project_sync, presence.project_sync);
    assert_eq!(decoded.runner_activity, presence.runner_activity);
    assert_eq!(decoded.connected_desktops, presence.connected_desktops);
}
