use super::*;

#[test]
fn empty_direct_can_be_archived_without_creating_work_and_then_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            key: None,
            logo: None,
            name: "Empty Direct".into(),
            repository: "/tmp/direct-project".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let direct = store
        .create_direct(CreateDirect {
            request_id: RequestId::new(),
            project_id: project.id,
        })
        .unwrap();
    assert!(store
        .finish_direct(
            direct.id,
            FinishDirect {
                request_id: RequestId::new(),
                action: DirectFinishAction::Discard,
                source: None
            }
        )
        .is_err());
    let archive = SetDirectArchived {
        request_id: RequestId::new(),
        archived: true,
    };
    assert_eq!(
        store
            .set_direct_archived(direct.id, archive.clone())
            .unwrap()
            .state,
        DirectState::Archived
    );
    assert_eq!(
        store.set_direct_archived(direct.id, archive).unwrap().state,
        DirectState::Archived
    );
    let snapshot = store.snapshot().unwrap();
    assert!(snapshot.commands.is_empty() && snapshot.tickets.is_empty());
    assert_eq!(snapshot.directs[0].id, direct.id);
    assert_eq!(snapshot.directs[0].state, DirectState::Archived);
    assert!(store
        .prompt_direct(
            direct.id,
            PromptDirect {
                request_id: RequestId::new(),
                prompt: "Continue".into(),
                selection: None,
                images: vec![],
                files: vec![],
            }
        )
        .is_err());
    let delete = DeleteDirect {
        request_id: RequestId::new(),
        only_if_empty: false,
    };
    assert_eq!(
        store.delete_direct(direct.id, delete.clone()).unwrap().id,
        direct.id
    );
    assert_eq!(
        store.delete_direct(direct.id, delete).unwrap().id,
        direct.id
    );
    assert!(store.snapshot().unwrap().directs.is_empty());
    assert!(store.list_directs(project.id).unwrap().is_empty());
    assert!(matches!(
        store.set_direct_archived(
            direct.id,
            SetDirectArchived {
                request_id: RequestId::new(),
                archived: false,
            }
        ),
        Err(factoryd::store::StoreError::NotFound)
    ));
}
