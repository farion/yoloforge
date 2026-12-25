use super::*;

#[test]
fn imports_are_immutable_and_project_approval_pins_an_exact_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let p = store
        .create_project(CreateProject {
            logo: None,
            request_id: RequestId::new(),
            key: None,
            runner_mapping: None,
            name: "Example".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let body = |version, text: &str| ImportFactorySkill {
        request_id: RequestId::new(),
        id: "review".into(),
        name: "Review".into(),
        description: "Review changes".into(),
        current_version: version,
        files: [
            ("SKILL.md".into(), text.to_owned()),
            ("references/review.md".into(), "Details".into()),
        ]
        .into(),
    };
    let v1 = store.import_factory_skill(body(0, "Version one")).unwrap();
    assert_eq!(v1.reference.version, 1);
    assert!(matches!(
        store.import_factory_skill(body(0, "Do not overwrite")),
        Err(StoreError::RevisionConflict(_))
    ));
    let mut traversal = body(1, "Invalid");
    traversal.files.insert("../escape".into(), "Invalid".into());
    assert!(matches!(
        store.import_factory_skill(traversal),
        Err(StoreError::Invalid(_))
    ));
    let grant = |revision, skill| {
        store
            .set_project_skills(
                p.id,
                SetProjectSkills {
                    request_id: RequestId::new(),
                    expected_revision: Revision(revision),
                    repo_skills: vec![],
                    factory_skills: vec![skill],
                },
            )
            .unwrap()
    };
    grant(0, v1.reference.clone());
    let ticket = store
        .submit_task(SubmitTask {
            runner_selection: None,
            include_project_knowledge: Some(false),
            grill_me: None,
            edit_token: None,
            draft: false,
            files: vec![],
            task: SaveTask {
                request_id: RequestId::new(),
                id: None,
                expected_revision: Revision(0),
                project_id: p.id,
                prompt: "Review".into(),
                images: vec![],
                requested_session: None,
            },
        })
        .unwrap();
    let v2 = store.import_factory_skill(body(1, "Version two")).unwrap();
    assert_eq!(v2.reference.version, 2);
    assert_eq!(
        store.project_skills(p.id).unwrap().factory_skills,
        [v1.reference.clone()]
    );
    grant(1, v2.reference.clone());
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.factory_skill_catalog().unwrap(), [v2, v1.clone()]);
    let db = store.0.get().unwrap();
    assert_eq!(
        super::super::skills::for_ticket(&db, ticket.id, p.id)
            .unwrap()
            .factory,
        [v1.reference]
    );
}
