#[path = "../new_task.rs"]
mod new_task;
use super::*;

#[test]
fn approvals_are_sorted_revisioned_and_pinned_at_submission() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("factory.state");
    let store = Store::open_test(&path).unwrap();
    let project = store
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Example".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let set = |rev, skills: &[&str]| {
        store.set_project_skills(
            project.id,
            SetProjectSkills {
                request_id: RequestId::new(),
                expected_revision: Revision(rev),
                repo_skills: skills.iter().map(|id| (*id).into()).collect(),
                factory_skills: vec![],
            },
        )
    };
    assert_eq!(
        store.project_skills(project.id).unwrap().revision,
        Revision(0)
    );
    assert!(matches!(
        set(0, &["../unsafe"]),
        Err(StoreError::Invalid(_))
    ));
    assert!(matches!(
        set(0, &["review", "review"]),
        Err(StoreError::Invalid(_))
    ));
    assert_eq!(
        set(0, &["review", "docs"]).unwrap().repo_skills,
        ["docs", "review"]
    );
    let ticket = store
        .submit_task(SubmitTask {
            include_project_knowledge: Some(false),
            ..new_task::submission(project.id, "Work")
        })
        .unwrap();
    assert!(matches!(
        set(0, &[]),
        Err(StoreError::RevisionConflict(Revision(1)))
    ));
    set(1, &[]).unwrap();
    drop(store);
    let store = Store::open_test(&path).unwrap();
    let db = store.0.get().unwrap();
    assert_eq!(selected(&db, project.id).unwrap().repo, Some(vec![]));
    assert_eq!(
        for_ticket(&db, ticket.id, project.id).unwrap().repo,
        Some(vec!["docs".into(), "review".into()])
    );
}
