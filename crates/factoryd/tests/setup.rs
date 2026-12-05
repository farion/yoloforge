use factory_core::*;
use factory_protocol::*;
use factoryd::store::Store;

#[test]
fn schema_73_harness_upgrade_retains_empty_marker_and_pinned_command() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("harness-upgrade");
    let setup=ProjectSetup {
        runner_id:RunnerId::new(),repository_source:"/repo".into(),repository_path:"/repo".into(),
        service_registration:"".into(),harness:Some(serde_json::json!({})),
    };
    let mut db=factoryd::database::Connection::open_test(&path).unwrap();
    let (project,command)=factoryd::store::migration_fixture::legacy_project_command(&mut db,73,Some(setup.clone()));
    let store=Store::open_test(&path).unwrap();
    let snapshot=store.snapshot().unwrap();
    assert_eq!(snapshot.projects,vec![project.clone()]);
    assert_eq!(snapshot.commands.iter().find(|c|c.id==command.id).unwrap(),&command);
    assert_eq!(snapshot.projects[0].setup,Some(setup.clone()));
    assert_eq!(snapshot.commands.iter().find(|c|c.id==command.id)
        .unwrap().workspace_spec.as_ref().unwrap().setup,Some(setup));
    assert_eq!(db.query_row("SELECT version FROM factory_schema",[],|r|r.get::<_,u32>(0)).unwrap(),
        factoryd::store::SCHEMA_VERSION);
    drop(store);
    let reopened=Store::open_test(&path).unwrap().snapshot().unwrap();
    assert_eq!(reopened.projects,vec![project]);
    assert_eq!(reopened.commands.iter().find(|c|c.id==command.id).unwrap(),&command);
}

#[test]
fn project_setup_is_atomic_replayable_and_pins_host_and_harness() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let b = SetupProject {
        key: Some("wiz".into()),
        request_id: RequestId::new(),
        project_id: None,
        expected_revision: Revision(0),
        name: "Wizard".into(),
        repository: "/repo".into(),
        base_branch: "main".into(),
        profile: ExecutionProfile {
            provider_id: "openai".into(),
            model_id: "test".into(),
            ..Default::default()
        },
        setup: ProjectSetup {
            repository_source: "/repo".into(),
            runner_id: RunnerId::new(),
            repository_path: "/repo".into(),
            service_registration: "".into(),
            harness: Some(serde_json::json!({"mcp":{"servers":{}},"instructions":["AGENTS.md","原始\u{0}路径","AGENTS.md"]})),
        },
    };
    // Unknown server variants must not be hidden in a generic document.
    let mut unsupported = b.clone();
    unsupported.request_id = RequestId::new();
    unsupported.setup.harness = Some(serde_json::json!({"mcp":{"servers":{"unknown":{"native":true}}}}));
    assert!(matches!(s.setup_project(unsupported),Err(factoryd::store::StoreError::Invalid(
        "Unsupported harness field or MCP server; add a typed harness adapter before saving or migrating"))));
    assert!(s.snapshot().unwrap().projects.is_empty());
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute_batch("CREATE FUNCTION setup_failure_fn() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'test'; END $$; CREATE TRIGGER setup_failure BEFORE INSERT ON commands FOR EACH ROW EXECUTE FUNCTION setup_failure_fn();").unwrap();
    assert!(s.setup_project(b.clone()).is_err());
    assert!(s.snapshot().unwrap().projects.is_empty());
    db.execute_batch("DROP TRIGGER setup_failure ON commands").unwrap();
    let first = s.setup_project(b.clone()).unwrap();
    assert_eq!(first.project.max_sessions, 2);
    assert_eq!(first.project.key,"WIZ");
    assert_eq!(
        first
            .command
            .workspace_spec
            .as_ref()
            .unwrap()
            .setup
            .as_ref(),
        Some(&b.setup)
    );
    assert!(s
        .require_setup_support(b.setup.runner_id, first.command.id, 1, false)
        .is_err());
    drop(s);
    let s = Store::open_test(&path).unwrap();
    let replay = s.setup_project(b.clone()).unwrap();
    assert_eq!(first.project.id, replay.project.id);
    assert_eq!(first.command.id, replay.command.id);
    assert_eq!(replay.command.workspace_spec.as_ref().unwrap().setup.as_ref().unwrap().harness,b.setup.harness);
    assert_eq!(replay.project.setup.as_ref().unwrap().harness,b.setup.harness);
    let mut update = b.clone();
    update.request_id = RequestId::new();
    update.project_id = Some(first.project.id);
    update.expected_revision = first.project.revision;
    update.setup.harness = Some(serde_json::json!({"instructions":["OTHER.md"]}));
    update.setup.runner_id = RunnerId::new();
    update.setup.repository_path = "/remote/repo".into();
    let changed = s.setup_project(update.clone()).unwrap();
    assert_eq!(changed.project.runner_bindings.len(), 2);
    assert_eq!(
        changed.project.runner_bindings[&b.setup.runner_id].repository_path,
        "/repo"
    );
    update.request_id = RequestId::new();
    assert!(s.setup_project(update).is_err());
    let snapshot = s.snapshot().unwrap();
    assert_eq!(
        snapshot
            .commands
            .iter()
            .find(|c| c.id == first.command.id)
            .unwrap()
            .workspace_spec
            .as_ref()
            .unwrap()
            .setup
            .as_ref(),
        Some(&b.setup)
    );
    assert_eq!(snapshot.projects.len(), 1);
    assert_eq!(snapshot.streams.len(), 2);
    let c = first.command;
    s.acknowledge(
        c.runner_id,
        c.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(
        c.runner_id,
        c.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: 1,
            result: CommandOutput::Workspace {
                workspace: Workspace {
                    path: "/work".into(),
                    branch: first.stream.branch,
                    base_commit: "a".repeat(40),
                },
            },
        },
    )
    .unwrap();
    let owner = s
        .snapshot()
        .unwrap()
        .streams
        .into_iter()
        .find(|s| s.id == c.stream_id)
        .unwrap();
    let next = s
        .enqueue(
            c.stream_id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: owner.revision,
                kind: CommandKind::RunAgent,
                prompt: Some("test".into()),
            },
        )
        .unwrap();
    assert_eq!(next.workspace_spec.unwrap().setup, Some(b.setup.clone()));
    for harness in [None,Some(serde_json::json!({})),Some(serde_json::json!({"instructions":[]})),
        Some(serde_json::json!({"mcp":{}})),Some(serde_json::json!({"mcp":{"servers":{}}}))] {
        let mut body=b.clone();
        body.key=None;
        body.request_id=RequestId::new();
        body.setup.harness=harness.clone();
        let result=s.setup_project(body).unwrap();
        let snapshot=s.snapshot().unwrap();
        assert_eq!(snapshot.projects.iter().find(|p|p.id==result.project.id)
            .unwrap().setup.as_ref().unwrap().harness,harness);
        assert_eq!(snapshot.commands.iter().find(|c|c.id==result.command.id)
            .unwrap().workspace_spec.as_ref().unwrap().setup.as_ref().unwrap().harness,harness);
    }
}
