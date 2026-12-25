use super::*;
use factory_protocol::mcp::{ProjectLocalMcps, SetProjectLocalMcps};

#[test]
fn proxy_requires_accepted_command_owner_current_revision_and_live_project_grant() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let p = store
        .create_project(CreateProject {
            logo: None,
            runner_mapping: None,
            request_id: RequestId::new(),
            key: None,
            name: "Docs".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let runner = RunnerId::new();
    let command_id = CommandId::new();
    let stream = store
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: p.id,
            runner_id: runner,
            goal: "Read docs".into(),
            ticket_ids: vec![],
        })
        .unwrap();
    let meta = store
        .save_remote_mcp(
            RemoteMcp {
                reference: RemoteMcpRef {
                    id: "docs".into(),
                    name: "Docs".into(),
                    revision: Revision(0),
                },
                url: "https://docs.example.invalid/mcp".into(),
                auth: RemoteMcpAuth::None,
                has_key: false,
            },
            Revision(0),
            None,
            false,
        )
        .unwrap();
    let grant = |revision, required| {
        store
            .save_project_local_mcps(
                p.id,
                SetProjectLocalMcps {
                    request_id: RequestId::new(),
                    settings: ProjectLocalMcps {
                        revision: Revision(revision),
                        required,
                        optional: vec![],
                    },
                },
            )
            .unwrap()
    };
    grant(0, vec!["docs".into()]);
    let mut command = RunnerCommand {
        intent_key: None,
        id: command_id,
        stream_id: stream.id,
        runner_id: runner,
        ownership_epoch: stream.ownership_epoch,
        kind: CommandKind::RunAgent,
        state: CommandState::Pending,
        result: None,
        workspace_spec: None,
        agent_progress: None,
        created_unix_ms: 0,
        agent_spec: Some(AgentSpec {
            factory_handoff: false,
            user_prompt: None,
            discussion: false,
            defer_publication: false,
            manual_turn: false,
            repo_skills: None,
            factory_skills: vec![],
            local_mcps: vec![],
            remote_mcps: vec![meta.reference.clone()],
            files: vec![],
            images: vec![],
            role: String::new(),
            review_of: None,
            review_source: None,
            read_only: false,
            continuation: None,
            prompt: "Read docs".into(),
            profile: ExecutionProfile::default(),
        }),
    };
    {
        let mut db = store.0.get().unwrap();
        let tx = db.transaction().unwrap();
        super::command_storage::insert(&tx, &command).unwrap();
        tx.commit().unwrap();
    }
    assert!(store
        .remote_for_command(runner, command_id, "docs")
        .is_err());
    command.state = CommandState::Accepted;
    {
        let mut db = store.0.get().unwrap();
        let tx = db.transaction().unwrap();
        super::command_storage::save(&tx, &command).unwrap();
        tx.commit().unwrap();
    }
    assert_eq!(
        store
            .remote_for_command(runner, command_id, "docs")
            .unwrap()
            .0,
        meta
    );
    assert!(store
        .remote_for_command(RunnerId::new(), command_id, "docs")
        .is_err());
    assert!(store
        .remote_for_command(runner, command_id, "other")
        .is_err());
    grant(1, vec![]);
    assert!(store
        .remote_for_command(runner, command_id, "docs")
        .is_err());
    grant(2, vec!["docs".into()]);
    store
        .save_remote_mcp(meta, Revision(1), None, false)
        .unwrap();
    assert!(store
        .remote_for_command(runner, command_id, "docs")
        .is_err());
}

#[test]
fn deletion_erases_secret_and_does_not_reuse_remote_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let config = RemoteMcp {
        reference: RemoteMcpRef {
            id: "docs".into(),
            name: "Docs".into(),
            revision: Revision(0),
        },
        url: "https://docs.example.invalid/mcp".into(),
        auth: RemoteMcpAuth::Header {
            name: "authorization".into(),
            bearer: true,
        },
        has_key: false,
    };
    let saved = store
        .save_remote_mcp(config.clone(), Revision(0), Some(vec![1, 2]), false)
        .unwrap();
    let remove = |revision| RemoveRemoteMcp {
        request_id: RequestId::new(),
        expected_revision: revision,
    };
    assert!(matches!(
        store.remove_remote_mcp("docs", remove(Revision(0))),
        Err(StoreError::RevisionConflict(_))
    ));
    assert!(store
        .remove_remote_mcp("docs", remove(saved.reference.revision))
        .unwrap());
    assert!(store.remote_mcps().unwrap().is_empty());
    assert!(!store.has_remote_mcp_key().unwrap());
    let new = store
        .save_remote_mcp(config, Revision(0), None, false)
        .unwrap();
    assert!(new.reference.revision.0 > saved.reference.revision.0);
    assert!(store.remote_mcp_credentials("docs").unwrap().1.is_none());
}
