use factory_core::{Project, ProjectId, ProjectRunnerMapping, RequestId, Revision, RunnerId};
use factory_protocol::{CreateProject, ProjectLogoUpdate, UpdateProject};
use serde_json::{json, Value};

fn create() -> Value {
    json!({
        "request_id": RequestId::new(),
        "name": "Project",
        "key": "PRJ",
        "repository": "factory:managed",
        "base_branch": "main",
    })
}

fn update() -> Value {
    json!({
        "request_id": RequestId::new(),
        "expected_revision": 7,
        "key": "NEW",
        "name": "Renamed",
        "repository": "git@example.test:project",
        "base_branch": "develop",
    })
}

#[test]
fn current_project_requests_roundtrip_without_runner_mapping() {
    let payload = create();
    let request: CreateProject = serde_json::from_value(payload.clone()).unwrap();
    assert_eq!(serde_json::to_value(request).unwrap(), payload);
    let payload = update();
    let request: UpdateProject = serde_json::from_value(payload.clone()).unwrap();
    assert_eq!(serde_json::to_value(request).unwrap(), payload);
}

#[test]
fn project_requests_reject_retired_mapping_including_explicit_null() {
    for mapping in [
        Value::Null,
        json!("automatic"),
        json!({"runner": RunnerId::new()}),
    ] {
        let mut payload = create();
        payload["runner_mapping"] = mapping.clone();
        let error = serde_json::from_value::<CreateProject>(payload).unwrap_err();
        assert!(
            error.to_string().contains("unknown field `runner_mapping`"),
            "{error}"
        );
        let mut payload = update();
        payload["runner_mapping"] = mapping;
        let error = serde_json::from_value::<UpdateProject>(payload).unwrap_err();
        assert!(
            error.to_string().contains("unknown field `runner_mapping`"),
            "{error}"
        );
    }
}

#[test]
fn project_update_keeps_logo_omission_removal_and_partial_update_semantics() {
    let mut payload = json!({"request_id": RequestId::new(), "expected_revision": 7});
    let request: UpdateProject = serde_json::from_value(payload.clone()).unwrap();
    assert!(request.logo.is_none());
    assert!(request.name.is_none());
    assert!(request.repository.is_none());
    assert!(request.base_branch.is_none());
    assert!(request.key.is_none());
    assert_eq!(request.expected_revision, Revision(7));
    assert!(serde_json::to_value(&request)
        .unwrap()
        .get("logo")
        .is_none());
    payload["logo"] = json!({"image": null});
    let request: UpdateProject = serde_json::from_value(payload).unwrap();
    assert!(matches!(
        request.logo,
        Some(ProjectLogoUpdate { image: None })
    ));
    assert_eq!(
        serde_json::to_value(request).unwrap()["logo"],
        json!({"image": null})
    );
}

#[test]
fn historical_project_records_keep_their_mapping() {
    for mapping in [
        ProjectRunnerMapping::Automatic,
        ProjectRunnerMapping::Runner(RunnerId::new()),
    ] {
        let payload = json!({
            "id": ProjectId::new(),
            "revision": 7,
            "name": "Historical project",
            "repository": "/historical/repository",
            "base_branch": "main",
            "created_unix_ms": 42,
            "runner_mapping": mapping,
        });
        let project: Project = serde_json::from_value(payload).unwrap();
        assert_eq!(project.runner_mapping, Some(mapping));
        let restored: Project =
            serde_json::from_value(serde_json::to_value(project).unwrap()).unwrap();
        assert_eq!(restored.runner_mapping, Some(mapping));
    }
}
