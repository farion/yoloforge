use super::*;

#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn postgres_schema84_preserves_rows_and_adopts_only_one_live_registered_target() {
    let db = Connection::open_test(":memory:").unwrap();
    db.execute_batch("CREATE TABLE projects(id text PRIMARY KEY,deleted boolean NOT NULL,base_branch text NOT NULL);
        CREATE TABLE project_integrations(sequence bigint PRIMARY KEY,project_id text NOT NULL REFERENCES projects(id),
            status text NOT NULL,oid text NOT NULL,result_oid text);
        CREATE TABLE tickets(id text PRIMARY KEY,created_ms bigint,status text,routing_note text);
        CREATE TABLE runner_identities(id text PRIMARY KEY,removed boolean NOT NULL);
        CREATE TABLE devices(runner_id text,role text,revoked integer);
        CREATE TABLE project_mirrors(project_id text,runner_id text,path text,PRIMARY KEY(project_id,runner_id));
        INSERT INTO projects VALUES('single',false,'main'),('ambiguous',false,'main'),
            ('unknown-runner',false,'main'),('removed-runner',false,'main'),('deleted',true,'main');
        INSERT INTO runner_identities VALUES('live',false),('other',false),('removed',true);
        INSERT INTO devices VALUES('live','runner',0),('other','runner',0),('removed','runner',0);
        INSERT INTO project_mirrors VALUES('single','live','/original/main'),
            ('ambiguous','live','/first'),('ambiguous','other','/second'),
            ('unknown-runner','missing','/missing'),('removed-runner','removed','/retained'),
            ('deleted','live','/deleted');
        INSERT INTO project_integrations VALUES(5,'single','integrated',repeat('a',40),repeat('b',40));
        INSERT INTO tickets VALUES('original',123,'done','Ergebnis im Factory-Stand bestätigt.');").unwrap();
    db.execute_batch(include_str!(
        "../../../../postgres/current/main_targets.sql"
    ))
    .unwrap();
    let targets = db
        .prepare("SELECT project_id,runner_id,path,branch,revision FROM project_main_targets")
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, u64>(4)?,
            ))
        })
        .unwrap()
        .collect::<pg::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(
        targets,
        vec![(
            "single".into(),
            "live".into(),
            "/original/main".into(),
            "main".into(),
            1
        )]
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM project_mirrors", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        6
    );
    assert_eq!(
        db.query_row(
            "SELECT oid||':'||result_oid||':'||status FROM project_integrations WHERE sequence=5",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        format!("{}:{}:integrated", "a".repeat(40), "b".repeat(40))
    );
    assert_eq!(
        db.query_row(
            "SELECT status||':'||routing_note FROM tickets WHERE id='original'",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "done:Ergebnis im Factory-Stand bestätigt."
    );
}

#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn postgres_factory_integration_never_creates_a_personal_checkout_job() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_test(&directory.path().join("main-delivery.db")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Main receipt".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let runner = RunnerId::new();
    store.enroll_runner(runner, "Target").unwrap();
    let path = directory
        .path()
        .join("checkout")
        .to_str()
        .unwrap()
        .to_owned();
    store
        .set_main_target(
            project.id,
            wire::SetMainTarget {
                request_id: RequestId::new(),
                expected_revision: 0,
                runner,
                path: path.clone(),
            },
        )
        .unwrap();
    let head = "b".repeat(40);
    let sequence = {
        let db = store.0.get().unwrap();
        db.execute(
            "INSERT INTO project_sync(project_id,head,revision,bootstrap_ms) VALUES($1,$2,1,0)
            ON CONFLICT(project_id) DO UPDATE SET head=excluded.head",
            params![project.id.to_string(), head],
        )
        .unwrap();
        let sequence = db
            .query_row(
                "INSERT INTO project_integrations(project_id,source,oid,status,result_oid)
            VALUES($1,'test',$2,'integrated',$2) RETURNING sequence",
                params![project.id.to_string(), head],
                |r| r.get::<_, u64>(0),
            )
            .unwrap();
        db.execute(
            "INSERT INTO project_sync_ready(project_id,runner_id,oid,seen_ms) VALUES($1,$2,$3,$4)",
            params![
                project.id.to_string(),
                runner.to_string(),
                head,
                crate::unix_ms()
            ],
        )
        .unwrap();
        sequence
    };
    store.main_delivery_tick().unwrap();
    assert!(Store::next_main_delivery(runner).unwrap().is_none());
    assert!(Store::next_main_delivery(RunnerId::new())
        .unwrap()
        .is_none());
    let integration =
        super::super::project_integrations::entry(&*store.0.read().unwrap(), project.id, sequence)
            .unwrap();
    assert!(integration.factory_integrated());
    assert!(
        !integration.target_main_confirmed(),
        "Do not fabricate a personal checkout receipt"
    );
    assert!(!store.runner_is_busy(runner).unwrap());
    store
        .set_main_target(
            project.id,
            wire::SetMainTarget {
                request_id: RequestId::new(),
                expected_revision: 1,
                runner,
                path: directory.path().join("different").to_str().unwrap().into(),
            },
        )
        .unwrap();
    store.main_delivery_tick().unwrap();
    assert!(Store::next_main_delivery(runner).unwrap().is_none());
    assert!(
        super::super::project_integrations::entry(&*store.0.read().unwrap(), project.id, sequence)
            .unwrap()
            .factory_integrated(),
        "Personal checkout settings cannot invalidate a Factory merge"
    );
}

#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn postgres_factory_integration_repairs_legacy_checkout_gated_completion() {
    check_intent_completion(true);
}

#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn postgres_factory_integration_completes_without_any_checkout_receipt() {
    check_intent_completion(false);
}

fn check_intent_completion(repair_legacy: bool) {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open_test(&directory.path().join("intent-main.db")).unwrap();
    let project = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Done gate".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let runner = RunnerId::new();
    store.enroll_runner(runner, "Target").unwrap();
    store
        .set_main_target(
            project.id,
            wire::SetMainTarget {
                request_id: RequestId::new(),
                expected_revision: 0,
                runner,
                path: directory.path().join("checkout").to_str().unwrap().into(),
            },
        )
        .unwrap();
    let mut ticket = store
        .submit_task(SubmitTask {
            runner_selection: None,
            include_project_knowledge: Some(false),
            grill_me: None,
            task: SaveTask {
                request_id: RequestId::new(),
                id: None,
                expected_revision: Revision(0),
                project_id: project.id,
                requested_session: None,
                prompt: "Implement this change".into(),
                images: vec![],
            },
            draft: false,
            edit_token: None,
            files: vec![],
        })
        .unwrap();
    let owner = store
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: project.id,
            runner_id: runner,
            goal: "Reviewed implementation".into(),
            ticket_ids: vec![ticket.id],
        })
        .unwrap();
    let source_id = CommandId::new();
    let approval_id = CommandId::new();
    let command = |id, role: &str, prompt: String, summary: &str| {
        let progress = AgentProgress {
            session_id: agent_session_id(id),
            message_id: agent_message_id(id),
            phase: AgentPhase::Succeeded,
            summary: summary.into(),
        };
        RunnerCommand {id,intent_key:None,stream_id:owner.id,runner_id:runner,ownership_epoch:owner.ownership_epoch,
            kind:CommandKind::RunAgent,state:CommandState::Succeeded,workspace_spec:None,
            agent_progress:Some(progress.clone()),result:Some(CommandOutput::Agent {agent:progress}),
            created_unix_ms:crate::unix_ms(),agent_spec:Some(serde_json::from_value(serde_json::json!({
                "role":role,"prompt":prompt,"profile":{"toolchain":"","start_command":"","test_command":"",
                    "provider_id":"test","model_id":"test"}
            })).unwrap())}
    };
    let source = command(
        source_id,
        "",
        "implementation".into(),
        PUBLICATION_PREPARED_PREFIX,
    );
    let approval = command(
        approval_id,
        MERGER_ROLE,
        format!("{DIRECT_MERGE_PREFIX}{source_id}"),
        PUBLICATION_CONFIRMED_PREFIX,
    );
    let head = "b".repeat(40);
    {
        let mut connection = store.0.get().unwrap();
        let db = connection.transaction().unwrap();
        super::super::command_storage::insert(&db, &source).unwrap();
        super::super::command_storage::insert(&db, &approval).unwrap();
        event(
            &db,
            "publication.manually_approved",
            ticket.id.to_string(),
            &serde_json::json!({
                "command_id":approval_id,"source_command_id":source_id,
                "device_id":null,"request_id":RequestId::new(),
            }),
        )
        .unwrap();
        ticket.execution_command = Some(approval_id);
        ticket.status = TicketState::InProgress;
        super::super::scheduler::save_ticket(&db, &mut ticket).unwrap();
        db.execute(
            "UPDATE project_sync SET head=$1 WHERE project_id=$2",
            params![head, project.id.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO project_integrations(project_id,source,command_id,oid,status,result_oid)
            VALUES($1,'intent',$2,$3,'integrated',$3)",
            params![project.id.to_string(), source_id.to_string(), head],
        )
        .unwrap();
        super::super::tasks::set_publication_state(
            &db,
            &owner,
            approval_id,
            TicketState::Done,
            "The Factory integration is authoritative",
        )
        .unwrap();
        assert_eq!(
            super::super::relational::load_visible_ticket(&db, ticket.id)
                .unwrap()
                .status,
            TicketState::TargetMainConfirmed
        );
        assert!(
            !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM events
            WHERE aggregate_id=$1 AND kind='intent.attention_required')",
                [ticket.id.to_string()],
                |r| r.get::<_, bool>(0)
            )
            .unwrap(),
            "A personal checkout must never raise an Intent problem"
        );
        // Schema86's one-time migration retains the old false completion
        // under this explicit, still-open reconciliation state.
        if repair_legacy {
            db.execute("UPDATE tickets SET status='legacy_factory_confirmed',routing_note='Ergebnis im Factory-Stand bestätigt.' WHERE id=$1",
                [ticket.id.to_string()]).unwrap();
            let sequence = db
                .query_row(
                    "SELECT sequence FROM project_integrations WHERE command_id=$1",
                    [source_id.to_string()],
                    |r| r.get::<_, u64>(0),
                )
                .unwrap();
            super::super::intent_state::integration_transition(&db, project.id, sequence).unwrap();
        }
        assert!(!db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM archived_intents WHERE id=$1)",
                [ticket.id.to_string()],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
        db.commit().unwrap();
    }
    store.main_delivery_tick().unwrap();
    store.merger_tick().unwrap();
    if !repair_legacy {
        let db = store.0.read().unwrap();
        assert!(!db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM events
            WHERE aggregate_id=$1 AND kind='intent.attention_required')",
                [ticket.id.to_string()],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
    }
    let read = || {
        let db = store.0.read().unwrap();
        super::super::relational::load_visible_ticket(&db, ticket.id).unwrap()
    };
    assert_eq!(read().status, TicketState::TargetMainConfirmed);
    let page = store
        .integrations(
            project.id,
            wire::IntegrationQuery {
                pending_only: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        page.entries.is_empty(),
        "A personal checkout cannot keep Factory integration pending"
    );
    {
        let db = store.0.read().unwrap();
        assert_eq!(
            super::super::project_sync::state(&db, project.id)
                .unwrap()
                .unwrap()
                .integration
                .waiting,
            0
        );
    }
    assert!(Store::next_main_delivery(runner).unwrap().is_none());
    store
        .0
        .get()
        .unwrap()
        .execute(
            "UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1",
            [ticket.id.to_string()],
        )
        .unwrap();
    store.merger_tick().unwrap();
    let completed = read();
    assert_eq!(completed.status, TicketState::TargetMainConfirmed);
    assert_eq!(completed.routing_note, INTEGRATION_CONFIRMED_NOTE);
    assert!(store
        .integrations(
            project.id,
            wire::IntegrationQuery {
                pending_only: true,
                ..Default::default()
            }
        )
        .unwrap()
        .entries
        .is_empty());
    let db = store.0.read().unwrap();
    assert!(!db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM archived_intents WHERE id=$1)",
            [ticket.id.to_string()],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    assert_eq!(
        super::super::project_sync::state(&db, project.id)
            .unwrap()
            .unwrap()
            .integration
            .waiting,
        0
    );
}
