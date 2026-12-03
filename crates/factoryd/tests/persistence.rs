use factory_core::*;
use factory_protocol::*;
use factoryd::store::{Store, StoreError};
use std::sync::{Arc, Barrier};

#[test]
fn schema_61_upgrades_scheduler_indexes_and_accepts_online_hotfix() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scheduler-upgrade");
    let store = Store::open_test(&path).unwrap();
    let project = store.create_project(project()).unwrap();
    drop(store);
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    for existing_online_index in [false, true] {
        db.execute_batch("DROP VIEW archived_intents;
            DROP INDEX tickets_archive_order;
            DROP INDEX streams_archive_ticket_ids;
            ALTER TABLE tickets DROP COLUMN archive_metadata;
            DROP FUNCTION factory_archive_metadata(jsonb);
            DROP FUNCTION factory_archive_lower(text);
            DROP FUNCTION factory_archive_excerpt(text);").unwrap();
        db.execute_batch("ALTER TABLE excerpts DROP COLUMN snapshot_metadata;
            DROP FUNCTION factory_excerpt_metadata(jsonb);").unwrap();
        db.execute_batch("DROP TRIGGER archive_message_usage_update ON archive_messages;
            DROP TABLE archive_message_usage;
            DROP FUNCTION factory_update_archive_usage();
            DROP FUNCTION factory_archive_usage(jsonb);").unwrap();
        db.execute_batch("UPDATE factory_schema SET version=61").unwrap();
        if !existing_online_index {
            db.execute_batch("DROP INDEX commands_agent_stream_order; DROP INDEX supervisor_target_order").unwrap();
        }
        let store = Store::open_test(&path).unwrap();
        assert_eq!(store.snapshot().unwrap().projects, vec![project.clone()]);
        let version: u32 = db.query_row("SELECT version FROM factory_schema", [], |row| row.get(0)).unwrap();
        assert_eq!(version, factoryd::store::SCHEMA_VERSION);
        let indexes: i64 = db.query_row(
            "SELECT count(*) FROM pg_indexes WHERE schemaname=current_schema() AND indexname IN ('commands_agent_stream_order','supervisor_target_order')",
            [], |row| row.get(0),
        ).unwrap();
        assert_eq!(indexes, 2);
        drop(store);
    }
}

#[test]
fn legacy_archive_backfill_preserves_json_escaped_nuls() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive-unicode-backfill");
    drop(Store::open_test(&path).unwrap());
    let mut connection = factoryd::database::Connection::open_test(&path).unwrap();
    let db = connection.transaction().unwrap();
    db.execute_batch("SET CONSTRAINTS ALL DEFERRED;
        DROP TRIGGER archive_message_usage_update ON archive_messages;
        DROP TABLE archive_message_usage;").unwrap();
    let raw = serde_json::json!({
        "type": "assistant", "tokens": {"input": 42},
        "content": [{"text": "U\u{0000}T\u{0000}F\u{0000}"}],
    }).to_string();
    db.execute("INSERT INTO archive_messages(sequence,command_id,message_id,fingerprint,sample_revision,captured_unix_ms,data)
        VALUES(1,'pending-fk','message','hash',1,456,$1)", [&raw]).unwrap();
    db.execute_batch("DROP FUNCTION factory_archive_usage(jsonb);
        DROP FUNCTION factory_update_archive_usage();").unwrap();
    db.execute_batch(include_str!("../postgres/063_snapshot_metadata.sql")).unwrap();
    let retained: String = db.query_row("SELECT data FROM archive_messages WHERE sequence=1", [], |r| r.get(0)).unwrap();
    assert_eq!(retained, raw);
    let usage: String = db.query_row("SELECT data::text FROM archive_message_usage WHERE sequence=1", [], |r| r.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&usage).unwrap()["tokens"]["input"], 42);
    // Drop rolls back the synthetic row and the simulated migration.
}

#[test]
fn schema_68_replaces_the_full_message_jsonb_archive_trigger() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive-unicode-upgrade");
    drop(Store::open_test(&path).unwrap());
    let mut connection = factoryd::database::Connection::open_test(&path).unwrap();
    connection.execute_batch("CREATE OR REPLACE FUNCTION factory_update_archive_usage() RETURNS trigger
        LANGUAGE plpgsql AS $$ BEGIN
            INSERT INTO archive_message_usage(sequence,data)
            VALUES(NEW.sequence,factory_archive_usage(NEW.data::jsonb))
            ON CONFLICT(sequence) DO UPDATE SET data=excluded.data;
            RETURN NEW;
        END $$;
        UPDATE factory_schema SET version=68;").unwrap();
    drop(Store::open_test(&path).unwrap());
    let version: u32 = connection.query_row("SELECT version FROM factory_schema", [], |r| r.get(0)).unwrap();
    assert_eq!(version, factoryd::store::SCHEMA_VERSION);
    let db = connection.transaction().unwrap();
    db.execute_batch("SET CONSTRAINTS ALL DEFERRED").unwrap();
    let raw = serde_json::json!({
        "type": "assistant", "tokens": {"output": 7},
        "content": [{"text": "\u{0000}"}],
    }).to_string();
    db.execute("INSERT INTO archive_messages(sequence,command_id,message_id,fingerprint,sample_revision,captured_unix_ms,data)
        VALUES(1,'pending-fk','message','hash',1,456,$1)", [&raw]).unwrap();
    let retained: String = db.query_row("SELECT data FROM archive_messages WHERE sequence=1", [], |r| r.get(0)).unwrap();
    assert_eq!(retained, raw);
    let usage: String = db.query_row("SELECT data::text FROM archive_message_usage WHERE sequence=1", [], |r| r.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&usage).unwrap()["tokens"]["output"], 7);
}

#[test]
fn archive_usage_metadata_tracks_updates_rollbacks_and_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("archive-metadata");
    drop(Store::open_test(&path).unwrap());
    let mut connection = factoryd::database::Connection::open_test(&path).unwrap();
    let db = connection.transaction().unwrap();
    db.execute_batch("SET CONSTRAINTS ALL DEFERRED").unwrap();
    let raw = serde_json::json!({
        "type": "assistant", "tokens": {"input": 42, "output": 7},
        "time": {"created": 123, "completed": 456}, "cost": "untrusted",
        "model": {"providerID": r"literal\u0000", "id": "\\\u{0000}"},
        "content": [{"text": "U\u{0000}T\u{0000}F\u{0000}-16 Windows output 🦀"}],
        "irrelevant_large_body": "x".repeat(1024 * 1024),
    }).to_string();
    db.execute(
        "INSERT INTO archive_messages(sequence,command_id,message_id,fingerprint,sample_revision,captured_unix_ms,data)
         VALUES(1,'pending-fk','message','hash',1,456,$1)", [&raw],
    ).unwrap();
    let read = || -> serde_json::Value {
        let value: String = db.query_row("SELECT data::text FROM archive_message_usage WHERE sequence=1", [], |r| r.get(0)).unwrap();
        assert!(value.len() < 1024);
        serde_json::from_str(&value).unwrap()
    };
    assert_eq!(read()["tokens"]["input"], 42);
    assert_eq!(read()["cost"], "untrusted");
    assert_eq!(read()["model"]["providerID"], r"literal\u0000");
    assert_eq!(read()["model"]["id"], "\\\u{fffd}");
    let retained: String = db.query_row("SELECT data FROM archive_messages WHERE sequence=1", [], |r| r.get(0)).unwrap();
    assert_eq!(retained, raw);
    db.execute_batch("SAVEPOINT edit;
        UPDATE archive_messages SET data='{\"type\":\"user\",\"time\":{\"created\":\"invalid\"}}' WHERE sequence=1;").unwrap();
    assert_eq!(read()["type"], "user");
    assert_eq!(read()["time"]["created"], "invalid");
    db.execute_batch("ROLLBACK TO edit").unwrap();
    assert_eq!(read()["tokens"]["input"], 42);
    db.execute_batch("DELETE FROM archive_messages WHERE sequence=1").unwrap();
    db.commit().unwrap();
    let count: i64 = connection.query_row("SELECT count(*) FROM archive_message_usage", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0);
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
        status: Some(TicketState::Ready),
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
    db.execute_batch("CREATE TABLE factory_schema(version BIGINT); INSERT INTO factory_schema VALUES(99)").unwrap();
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
