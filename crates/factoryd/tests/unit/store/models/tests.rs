#[path = "../../../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
fn model_removal_clears_project_roles_but_protects_open_intents() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    store.enable_model_settings().unwrap();
    let access = ModelAccess {
        details: Default::default(),
        id: "factory-removal-test".into(),
        name: "Test".into(),
        models: vec!["model".into()],
        transports: Default::default(),
    };
    let model = store
        .add_connected_model_access(access.clone(), "test-credential")
        .unwrap()
        .unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            request_id: RequestId::new(),
            key: None,
            name: "Models".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    store
        .set_project_models(
            project.id,
            SetProjectModels {
                request_id: RequestId::new(),
                settings: ProjectModelSettings {
                    reasoning: Default::default(),
                    revision: Revision(0),
                    roles: RoleModels {
                        implementer: Some(model),
                        ..Default::default()
                    },
                },
            },
        )
        .unwrap();
    let task = store
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: project.id,
            prompt: "Test access pin".into(),
            requested_session: None,
            images: vec![],
        }))
        .unwrap();
    assert!(matches!(
        store.remove_model_access(&access.id),
        Err(StoreError::Invalid(_))
    ));
    {
        let db = store.0.get().unwrap();
        db.execute(
            "UPDATE tickets SET status='done' WHERE id=$1",
            [task.id.to_string()],
        )
        .unwrap();
    }
    let (settings, credential) = store.remove_model_access(&access.id).unwrap();
    assert!(settings.accesses.is_empty() && settings.default_model.is_none());
    assert!(store
        .project_models(project.id)
        .unwrap()
        .roles
        .implementer
        .is_none());
    assert_eq!(credential.as_deref(), Some("test-credential"));
    assert!(store
        .task_models(task.id)
        .unwrap()
        .unwrap()
        .implementer
        .is_some());
}

#[test]
fn only_first_connected_access_sets_a_default_and_roles_inherit_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("factory.state");
    let store = Store::open_test(&path).unwrap();
    store.enable_model_settings().unwrap();
    let access = |id: &str, model: &str| ModelAccess {
        details: Default::default(),
        id: format!("factory-{id}"),
        name: id.into(),
        models: vec![model.into()],
        transports: Default::default(),
    };
    let first = store
        .add_connected_model_access(access("work", "first-model"), "credential-1")
        .unwrap()
        .expect("first access auto-selects a model");
    assert_eq!(first.access_id, "factory-work");
    assert_eq!(first.model_id, "first-model");
    assert!(store
        .add_connected_model_access(access("personal", "other-model"), "credential-2")
        .unwrap()
        .is_none());
    drop(store);
    let settings = Store::open_test(&path).unwrap().factory_models().unwrap();
    assert_eq!(settings.default_model, Some(first.clone()));
    for role in [
        "orchestrator",
        "implementer",
        "reviewer",
        "supervisor",
        "memorizer",
    ] {
        assert_eq!(
            resolve(&settings, &RoleModels::default(), role),
            Some(first.clone())
        );
    }
}
