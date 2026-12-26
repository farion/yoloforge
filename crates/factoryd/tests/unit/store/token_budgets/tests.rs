use super::*;



// Compile-only without explicit database test permission.

#[test]
fn categories_default_unlimited_and_revision_fenced_limits_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("budget.db");
    let store = Store::open_test(&path).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "budget".into(),
            repository: "/repo".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    assert_eq!(
        store.token_budget(project.id).unwrap().limits,
        TokenLimits::default()
    );
    let body = SetTokenBudget {
        request_id: RequestId::new(),
        expected_revision: Revision(0),
        limits: TokenLimits {
            work: Some(0),
            orchestration: None,
            memory: Some(0),
        },
    };
    let saved = store.set_token_budget(project.id, body.clone()).unwrap();
    assert_eq!(
        store.set_token_budget(project.id, body.clone()).unwrap(),
        saved
    );
    assert!(store
        .set_token_budget(
            project.id,
            SetTokenBudget {
                request_id: RequestId::new(),
                ..body
            }
        )
        .is_err());
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.token_budget(project.id).unwrap(), saved);
    let mut db = store.0.get().unwrap();
    let tx = db.transaction().unwrap();
    for role in ["", "work", "memorizer", "orchestrator-memory"] {
        assert!(admit(&tx, project.id, role).is_err());
    }
    for role in ["supervisor", "orchestrator", "orchestrator-question"] {
        assert!(admit(&tx, project.id, role).is_ok());
    }
}
