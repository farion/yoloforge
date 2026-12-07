use factory_core::*;
use factory_protocol::*;
use factoryd::store::{Store, StoreError};
use std::sync::{Arc, Barrier};

#[test]
fn schema_61_to_71_upgrades_all_legacy_json_records_losslessly_to_zero_json() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scheduler-upgrade");
    for existing_online_index in [false, true] {
        let subpath = path.with_extension(if existing_online_index { "online" } else { "fresh" });
        let db = factoryd::database::Connection::open_test(&subpath).unwrap();
        db.execute_batch(include_str!("../postgres/001_initial.sql")).unwrap();
        db.execute_batch(include_str!("../postgres/061_read_indexes.sql")).unwrap();
        if existing_online_index {
            db.execute_batch(include_str!("../postgres/062_scheduler_indexes.sql")).unwrap();
            db.execute_batch("UPDATE factory_schema SET version=61").unwrap();
        }
        let pid = ProjectId::new();
        let p = Project {
            id: pid, revision: Revision(1), key: "FAC".into(), name: "Factory".into(),
            repository: "git@github.com:example/factory.git".into(), base_branch: "main".into(),
            created_unix_ms: 1, profile: ExecutionProfile::default(), deleted: false,
            max_sessions: 2, paused: false, logo: None, runner_mapping: None,
            setup: Some(ProjectSetup {
                runner_id:RunnerId::new(),repository_source:"/repo".into(),repository_path:"/repo".into(),
                service_registration:"".into(),
                // Schema 61's JSONB checks reject NUL before migration can run.
                // Exact NUL scalars in the new writer are covered in setup.rs.
                harness:Some(serde_json::json!({"instructions":["AGENTS.md","原始路径","AGENTS.md"],"mcp":{"servers":{}}})),
            }),
            runner_bindings: Default::default(), mirrors: Default::default(),
        };
        db.execute("INSERT INTO projects(id,data) VALUES($1,$2)",
            factoryd::database::params![pid.to_string(), serde_json::to_string(&p).unwrap()]).unwrap();
        let store = Store::open_test(&subpath).unwrap();
        assert_eq!(store.snapshot().unwrap().projects, vec![p]);
        let version: u32 = db.query_row("SELECT version FROM factory_schema", [], |row| row.get(0)).unwrap();
        assert_eq!(version, factoryd::store::SCHEMA_VERSION);
        let json_cols: i64 = db.query_row(
            "SELECT count(*) FROM information_schema.columns WHERE table_schema=current_schema() AND data_type IN ('json','jsonb')",
            [], |row| row.get(0),
        ).unwrap();
        assert_eq!(json_cols, 0);
    }
}

#[test]
fn schema_70_archive_messages_with_native_nuls_migrate_losslessly_without_json_columns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive-unicode-upgrade");
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    for sql in [
        include_str!("../postgres/001_initial.sql"),
        include_str!("../postgres/061_read_indexes.sql"),
        include_str!("../postgres/062_scheduler_indexes.sql"),
        include_str!("../postgres/063_snapshot_metadata.sql"),
        include_str!("../postgres/064_snapshot_reads.sql"),
        include_str!("../postgres/065_idle_memory_index.sql"),
        include_str!("../postgres/066_input_purges.sql"),
        include_str!("../postgres/067_intent_titles.sql"),
        include_str!("../postgres/068_intent_archive.sql"),
        include_str!("../postgres/069_archive_unicode.sql"),
        include_str!("../postgres/070_hot_path_metadata.sql"),
    ] {
        db.execute_batch(sql).unwrap();
    }
    let pid = ProjectId::new();
    let sid = StreamId::new();
    let cid = CommandId::new();
    let rid = RunnerId::new();
    let p = Project {
        id: pid, revision: Revision(1), key: "FAC".into(), name: "Factory".into(),
        repository: "factory:managed".into(), base_branch: "main".into(),
        created_unix_ms: 1, profile: ExecutionProfile::default(), deleted: false,
        max_sessions: 2, paused: false, logo: None, runner_mapping: None, setup: None,
        runner_bindings: Default::default(), mirrors: Default::default(),
    };
    let s = Workstream {
        id: sid, project_id: pid, revision: Revision(1), goal: "Test".into(),
        runner_id: rid, ownership_epoch: 1, branch: "factory/test".into(),
        status: StreamState::Running, created_unix_ms: 1, checkpoint: None, ticket_ids: vec![],
    };
    let c = RunnerCommand {
        id: cid, stream_id: sid, runner_id: rid, intent_key: None, ownership_epoch: 1,
        kind: CommandKind::RunAgent, state: CommandState::Accepted, result: None,
        workspace_spec: None, agent_spec: None, agent_progress: None, created_unix_ms: 1,
    };
    let msg = serde_json::json!({
        "id": "msg_nul",
        "type": "assistant",
        "tokens": {"input": 42, "output": 7, "reasoning": 0, "cache": {"read": 0, "write": 0}},
        "time": {"created": 123, "completed": 456},
        "model": {"providerID": r"literal\u0000", "id": "\\\u{0000}"},
        "content": [{"text": "U\u{0000}T\u{0000}F\u{0000}-16 Windows output 🦀"}],
    });
    db.execute("INSERT INTO projects(id,data) VALUES($1,$2)",
        factoryd::database::params![pid.to_string(), serde_json::to_string(&p).unwrap()]).unwrap();
    db.execute("INSERT INTO streams(id,project_id,data) VALUES($1,$2,$3)",
        factoryd::database::params![sid.to_string(), pid.to_string(), serde_json::to_string(&s).unwrap()]).unwrap();
    db.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,$2,$3,'accepted',$4)",
        factoryd::database::params![cid.to_string(), sid.to_string(), rid.to_string(), serde_json::to_string(&c).unwrap()]).unwrap();
    db.execute("INSERT INTO archive_messages(sequence,command_id,message_id,fingerprint,sample_revision,captured_unix_ms,data)
        VALUES(1,$1,'msg_nul','hash',1,456,$2)",
        factoryd::database::params![cid.to_string(), msg.to_string()]).unwrap();
    let status = ArchiveStatus { session_id: c.session_id(), revision: 1, captured_unix_ms: 456, final_scan_complete: true };
    db.execute("INSERT INTO archive_status(command_id,fingerprint,data) VALUES($1,'fp',$2)",
        factoryd::database::params![cid.to_string(), serde_json::to_string(&status).unwrap()]).unwrap();
    drop(db);

    let store = Store::open_test(&path).unwrap();
    let page = store.archive(cid, 0, None).unwrap();
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].message, msg);
    let usage = store.project_usage(pid).unwrap();
    assert_eq!(usage.groups.len(), 1);
    assert_eq!(usage.groups[0].tokens.input, 42);
    assert_eq!(usage.groups[0].tokens.output, 7);
    assert_eq!(usage.groups[0].model_id.as_deref(), Some("\\\u{0000}"));
}

fn project() -> CreateProject {
    CreateProject {
        logo: None,
        runner_mapping: None,
        key: None,
        request_id: RequestId::new(),
        name: "Factory".into(),
        repository: "git@github.com:example/factory.git".into(),
        base_branch: "main".into(),
    }
}

#[test]
fn schema_72_native_model_identifiers_migrate_as_exact_utf8_scalars() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model-identifiers");
    let mut db = factoryd::database::Connection::open_test(&path).unwrap();
    let (p,command)=factoryd::store::migration_fixture::legacy_project_command(&mut db,72,None);
    let provider = "provider-ä";
    let model = "模型\\u0000";
    let original=serde_json::json!({"id":"original","type":"assistant",
        "model":{"providerID":provider,"id":model},"content":[{"text":"Original model identity"}]});
    factoryd::store::migration_fixture::archive_message(&mut db,command.id,&original);
    assert_eq!(db.query_row("SELECT data_type FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name='archive_messages' AND column_name='provider_id'",
        [],|r|r.get::<_,String>(0)).unwrap(),"text");
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.snapshot().unwrap().projects,vec![p]);
    assert!(native_value_exact_eq(&store.archive(command.id,0,None).unwrap().entries[0].message,&original));
    drop(store);
    let store=Store::open_test(&path).unwrap();
    assert!(native_value_exact_eq(&store.archive(command.id,0,None).unwrap().entries[0].message,&original));
}
fn ticket(project_id: ProjectId) -> CreateTicket {
    CreateTicket {
        request_id: RequestId::new(),
        project_id,
        title: "Persist work".into(),
        description: "Keep state\nafter restart".into(),
        acceptance_criteria: "No duplicate".into(),
        priority: 2,
    }
}
fn update(title: &str) -> UpdateTicket {
    UpdateTicket {
        request_id: RequestId::new(),
        expected_revision: Revision(1),
        title: Some(title.into()),
        description: None,
        acceptance_criteria: None,
        priority: None,
        status: None,
    }
}

#[test]
fn project_metadata_is_durable_validated_and_cannot_retarget_existing_streams() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metadata.db");
    let store = Store::open_test(&path).unwrap();
    let p = store.create_project(project()).unwrap();
    assert_eq!(p.max_sessions, 2);
    let body = UpdateProject {
        logo: None,
        runner_mapping: None,
        key: None,
        request_id: RequestId::new(),
        expected_revision: p.revision,
        name: Some("Renamed".into()),
        repository: Some("/new/repo".into()),
        base_branch: Some("develop".into()),
    };
    let edited = store.update_project(p.id, body.clone()).unwrap();
    assert_eq!(edited.revision, Revision(2));
    assert_eq!(edited.profile, p.profile);
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.update_project(p.id, body.clone()).unwrap(), edited);
    let stream = store
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: p.id,
            goal: "pinned".into(),
            runner_id: RunnerId::new(),
            ticket_ids: vec![],
        })
        .unwrap();
    let before = store.snapshot().unwrap().cursor;
    for (repository, base_branch) in [(Some("/other".into()), None), (None, Some("other".into()))] {
        assert!(matches!(
            store.update_project(
                p.id,
                UpdateProject {
                    logo: None,
                    runner_mapping: None,
                    key: None,
                    request_id: RequestId::new(),
                    expected_revision: edited.revision,
                    name: None,
                    repository,
                    base_branch
                }
            ),
            Err(StoreError::WorkConflict)
        ));
    }
    assert_eq!(store.snapshot().unwrap().cursor, before);
    let renamed = store
        .update_project(
            p.id,
            UpdateProject {
                logo: None,
                runner_mapping: None,
                key: None,
                request_id: RequestId::new(),
                expected_revision: edited.revision,
                name: Some("Still renameable".into()),
                repository: None,
                base_branch: None,
            },
        )
        .unwrap();
    assert_eq!(renamed.repository, "/new/repo");
    assert_eq!(store.snapshot().unwrap().streams[0], stream);
    assert_eq!(
        store.update_project(p.id, body).unwrap(),
        edited,
        "old request replays its original response even after streams exist"
    );
    let other = store.create_project(project()).unwrap();
    let cursor = store.snapshot().unwrap().cursor;
    for repository in [
        "https://user:password@example.org/repo",
        "https://example.org/repo?token=secret",
        "",
    ] {
        assert!(matches!(
            store.update_project(
                other.id,
                UpdateProject {
                    logo: None,
                    runner_mapping: None,
                    key: None,
                    request_id: RequestId::new(),
                    expected_revision: other.revision,
                    name: None,
                    repository: Some(repository.into()),
                    base_branch: None
                }
            ),
            Err(StoreError::Invalid(_))
        ));
    }
    assert_eq!(store.snapshot().unwrap().cursor, cursor);
}

#[test]
fn a_local_project_gets_a_runner_only_when_automatic_setup_is_needed() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("automatic.db")).unwrap();
    let mut create = project();
    create.repository = "/path/to/local/project".into();
    create.base_branch = "develop".into();
    let project = store.create_project(create).unwrap();
    assert!(project.setup.is_none());
    assert!(project.runner_bindings.is_empty());
    let runner = RunnerId::new();
    store.autostart_runner(runner).unwrap();
    assert!(store.scheduler_policy(project.id).unwrap().is_none());
    store.create_ticket(ticket(project.id)).unwrap();
    store.autostart_runner(runner).unwrap();
    let snapshot = store.snapshot().unwrap();
    let configured = &snapshot.projects[0];
    let setup = configured.setup.as_ref().unwrap();
    assert_eq!(setup.runner_id, runner);
    assert_eq!(setup.repository_source, project.repository);
    assert_eq!(configured.base_branch, "develop");
    assert!(snapshot.streams.is_empty());
}

#[test]
fn project_runner_selection_persists_and_can_return_to_automatic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mapping.db");
    let store = Store::open_test(&path).unwrap();
    let manual = RunnerId::new();
    let automatic = RunnerId::new();
    let mut body = project();
    body.repository = "/local/repo".into();
    body.runner_mapping = Some(ProjectRunnerMapping::Runner(manual));
    let project = store.create_project(body).unwrap();
    store.create_ticket(ticket(project.id)).unwrap();
    store.autostart_runner(automatic).unwrap();
    assert!(store.scheduler_policy(project.id).unwrap().is_none());
    store.autostart_runner(manual).unwrap();
    assert_eq!(store.scheduler_policy(project.id).unwrap().unwrap().runner_ids, [manual]);
    drop(store);

    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.snapshot().unwrap().projects[0].runner_mapping, Some(ProjectRunnerMapping::Runner(manual)));
    let change = UpdateProject {
        logo: None,
        runner_mapping: Some(ProjectRunnerMapping::Automatic),
        key: None,
        request_id: RequestId::new(),
        expected_revision: project.revision,
        name: None,
        repository: None,
        base_branch: None,
    };
    let edited = store.update_project(project.id, change.clone()).unwrap();
    assert_eq!(edited.runner_mapping, Some(ProjectRunnerMapping::Automatic));
    assert!(store.scheduler_policy(project.id).unwrap().unwrap().runner_ids.is_empty());
    store.scheduler_tick().unwrap();
    store.autostart_runner(automatic).unwrap();
    let policy = store.scheduler_policy(project.id).unwrap().unwrap();
    assert_eq!(policy.runner_ids, [automatic]);
    let snapshot = store.snapshot().unwrap();
    let configured = &snapshot.projects[0];
    assert_eq!(configured.setup.as_ref().unwrap().runner_id, automatic);
    assert!(configured.runner_bindings.contains_key(&manual));
    assert!(snapshot.streams.is_empty());
    assert_eq!(store.update_project(project.id, change).unwrap(), edited);
}

#[test]
fn profile_and_metadata_share_one_project_revision() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("race.db");
    let first = Store::open_test(&path).unwrap();
    let second = Store::open_test(&path).unwrap();
    let p = first.create_project(project()).unwrap();
    let gate = Arc::new(Barrier::new(2));
    let other = gate.clone();
    let id = p.id;
    let writer = std::thread::spawn(move || {
        other.wait();
        first.update_project(
            id,
            UpdateProject {
                logo: None,
                runner_mapping: None,
                key: None,
                request_id: RequestId::new(),
                expected_revision: Revision(1),
                name: Some("new name".into()),
                repository: None,
                base_branch: None,
            },
        )
    });
    gate.wait();
    let profile = second.update_profile(
        id,
        UpdateProfile {
            request_id: RequestId::new(),
            expected_revision: Revision(1),
            profile: ExecutionProfile {
                provider_id: "test".into(),
                model_id: "test".into(),
                ..Default::default()
            },
        },
    );
    let metadata = writer.join().unwrap();
    assert_ne!(metadata.is_ok(), profile.is_ok());
    assert!(matches!(
        metadata.as_ref().err().or(profile.as_ref().err()),
        Some(StoreError::RevisionConflict(Revision(2)))
    ));
    assert_eq!(second.snapshot().unwrap().projects[0].revision, Revision(2));
}

#[test]
fn durable_replay_and_cursor_survive_reopening_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("factory.db");
    let store = Store::open_test(&path).unwrap();
    let create = project();
    let p = store.create_project(create.clone()).unwrap();
    let create_ticket = ticket(p.id);
    let t = store.create_ticket(create_ticket.clone()).unwrap();
    let change = update("Ready for work");
    let edited = store.update_ticket(t.id, change.clone()).unwrap();
    assert_eq!(edited.description, t.description);
    let snap = store.snapshot().unwrap();
    assert_eq!(snap.cursor, 3);
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.create_project(create.clone()).unwrap(), p);
    assert_eq!(store.create_ticket(create_ticket.clone()).unwrap(), t);
    // Old expected_revision remains valid for an identical replay of an already committed request.
    assert_eq!(store.update_ticket(t.id, change.clone()).unwrap(), edited);
    let mut conflicting = change;
    conflicting.title = Some("different".into());
    assert!(matches!(
        store.update_ticket(t.id, conflicting),
        Err(StoreError::RequestConflict)
    ));
    assert!(matches!(
        store.update_ticket(t.id, update("stale")),
        Err(StoreError::RevisionConflict(Revision(2)))
    ));
    let snap = store.snapshot().unwrap();
    assert_eq!(snap.cursor, 3);
    assert_eq!(snap.tickets, vec![edited]);
    assert_eq!(snap.projects, vec![p]);
    let page = store.events(0, 2).unwrap();
    assert_eq!(page.events.len(), 2);
    assert_eq!(page.next_cursor, 2);
    assert_eq!(store.events(page.next_cursor, 100).unwrap().events.len(), 1);
    assert!(store.events(snap.cursor, 100).unwrap().events.is_empty());
}

#[test]
fn independent_connections_serialize_simultaneous_edits_and_same_request_retries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("factory.db");
    let first = Store::open_test(&path).unwrap();
    let second = Store::open_test(&path).unwrap();
    let request = project();
    let retry = request.clone();
    let gate = Arc::new(Barrier::new(2));
    let a_gate = gate.clone();
    let a = first.clone();
    let task = std::thread::spawn(move || {
        a_gate.wait();
        a.create_project(request).unwrap()
    });
    gate.wait();
    let p = second.create_project(retry).unwrap();
    assert_eq!(task.join().unwrap(), p);
    let t = first.create_ticket(ticket(p.id)).unwrap();
    let gate = Arc::new(Barrier::new(2));
    let a_gate = gate.clone();
    let task = std::thread::spawn(move || {
        a_gate.wait();
        first.update_ticket(t.id, update("A"))
    });
    gate.wait();
    let b = second.update_ticket(t.id, update("B"));
    let a = task.join().unwrap();
    assert!(matches!(
        (&a, &b),
        (Ok(_), Err(StoreError::RevisionConflict(_)))
            | (Err(StoreError::RevisionConflict(_)), Ok(_))
    ));
    assert_eq!(second.snapshot().unwrap().cursor, 3);
}

#[test]
fn failed_event_write_rolls_back_entity_and_request_journal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("factory.db");
    let store = Store::open_test(&path).unwrap();
    let connection = factoryd::database::Connection::open_test(&path).unwrap();
    connection.execute_batch("CREATE FUNCTION fail_event_fn() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected failure'; END $$; CREATE TRIGGER fail_event BEFORE INSERT ON events FOR EACH ROW EXECUTE FUNCTION fail_event_fn();").unwrap();
    let request = project();
    assert!(matches!(
        store.create_project(request.clone()),
        Err(StoreError::Internal)
    ));
    assert!(store.snapshot().unwrap().projects.is_empty());
    let count: u64 = connection
        .query_row("SELECT COUNT(*) FROM requests", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    connection.execute_batch("DROP TRIGGER fail_event ON events").unwrap();
    store.create_project(request).unwrap();
    assert_eq!(store.snapshot().unwrap().cursor, 1);
}

#[test]
fn rejects_newer_schema_missing_project_and_embedded_http_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("future.db");
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute_batch(&format!("CREATE TABLE factory_schema(version BIGINT); INSERT INTO factory_schema VALUES({})",
        factoryd::store::SCHEMA_VERSION + 1)).unwrap();
    assert!(Store::open_test(&path).is_err());
    let store = Store::open_test(&dir.path().join("valid.db")).unwrap();
    assert!(matches!(
        store.create_ticket(ticket(ProjectId::new())),
        Err(StoreError::NotFound)
    ));
    let mut body = project();
    body.repository = "https://user:secret@example.org/repo.git".into();
    assert!(matches!(
        store.create_project(body),
        Err(StoreError::Invalid(_))
    ));
    assert_eq!(store.snapshot().unwrap().cursor, 0);
}
