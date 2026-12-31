use super::*;

#[test]
fn stateless_capacity_admission_reuses_stream_reservations_without_clamping() {
    for limit in 1..=16 {
        for active in 0..=20 {
            assert_eq!(admit_capacity(active, limit, false), active < limit);
            assert!(
                admit_capacity(active, limit, true),
                "An existing session retains its slot, including after a limit reduction"
            );
        }
    }
}

#[test]
fn stateless_automatic_and_manual_admission_share_the_serialized_writer_boundary() {
    assert_eq!(
        LOCK_CAPACITY,
        "SELECT max_sessions FROM projects WHERE id=$1 AND NOT deleted FOR NO KEY UPDATE"
    );
    let first = StreamId::new();
    let last = StreamId::new();
    let slots = || {
        [
            Ok((2, format!("{first},{}", StreamId::new()))),
            Ok((1, last.to_string())),
        ]
    };
    assert!(admission_for_slots(slots(), 4, None).unwrap());
    assert!(!admission_for_slots(slots(), 3, None).unwrap());
    assert!(!admission_for_slots(slots(), 3, Some(StreamId::new())).unwrap());
    for owner in [first, last] {
        assert!(admission_for_slots(slots(), 2, Some(owner)).unwrap());
    }
    assert!(admission_for_slots([Err(pg::Error::Conversion)], 3, None).is_err());
}

#[test]
fn stateless_synchronization_waits_never_hide_concrete_checkout_or_git_errors() {
    let mut sync = factory_protocol::project_sync::State::default();
    let (state, note) = synchronization_blocker(&sync, false);
    assert_eq!(state, TicketState::WaitingSynchronization);
    assert_eq!(state.pill_status(), "technical");
    assert!(note.contains("automatisch"));
    sync.blocked
        .insert("runner-a".into(), "Permission denied: /work/project".into());
    let (state, note) = synchronization_blocker(&sync, true);
    assert_eq!(state, TicketState::SourceUnavailable);
    assert_eq!(state.pill_status(), "error");
    assert!(note.contains("runner-a: Permission denied: /work/project"));
    sync.conflict = vec!["a".repeat(40), "b".repeat(40)];
    let (state, note) = synchronization_blocker(&sync, true);
    assert_eq!(state, TicketState::SourceGitConflict);
    assert_eq!(state.pill_status(), "error");
    assert!(note.contains(&sync.conflict[0]));
    sync.head = Some("c".repeat(40));
    sync.blocked.clear();
    assert_eq!(
        synchronization_blocker(&sync, false).0,
        TicketState::WaitingSynchronization,
        "Historical conflicts do not block a newly confirmed common head"
    );
}

#[test]
fn stateless_busy_implementers_take_precedence_over_pending_synchronization() {
    for head in [None, Some("a".repeat(40))] {
        let sync = factory_protocol::project_sync::State {
            head,
            ..Default::default()
        };
        let (state, note) = synchronization_blocker(&sync, true);
        assert_eq!(state, TicketState::WaitingCapacity);
        assert_eq!(note, TicketState::WaitingCapacity.explanation(true));
        assert_eq!(
            synchronization_blocker(&sync, false).0,
            TicketState::WaitingSynchronization
        );
    }
}

#[test]
fn stateless_scheduler_candidate_query_is_bounded_and_metadata_only() {
    let sql = ready_page_sql();
    for forbidden in ["json", "t.data", "prompt,", "b.content", "SELECT *"] {
        assert!(
            !sql.contains(forbidden),
            "Candidates must not read {forbidden}"
        );
    }
    assert!(sql.contains(DEPENDENCIES_READY_SQL));
    assert!(sql.contains("ORDER BY ordinary,inverse_priority,t.created_ms,t.id LIMIT $7"));
    assert!(sql.contains(">($3::boolean,$4::smallint,$5::bigint,$6::text)"));
    assert!(sql.contains("$8::boolean AND NOT EXISTS(SELECT 1 FROM stream_tickets"));
    assert!(sql.contains("t.session_prompt_request IS NOT NULL"));
    assert!(CAPACITY_SQL.contains("string_agg(id,',') AS streams FROM active GROUP BY runner_id"));
    assert!(!CAPACITY_SQL.contains("t.data"));
    for excluded in [
        "directs",
        "orchestrators",
        "supervisor_policies",
        "validation_controllers",
    ] {
        assert!(CAPACITY_SQL.contains(excluded));
    }
    assert!(CAPACITY_SQL.contains("COALESCE(a.role,'') NOT IN ($2,'orchestrator')"));
    assert!(CAPACITY_SQL.contains("a.role IN ($2,'orchestrator')"));
    assert!(CAPACITY_SQL.contains("($1::text IS NULL OR s.project_id=$1)"));
    assert!(CAPACITY_SQL.contains("($1::text IS NULL OR t.project_id=$1)"));
    let chats = chat_load_sql();
    assert!(chats.contains(super::super::desktop::CURRENT_RUNNER_WORK_SQL));
    assert!(chats.contains("c.kind='run_agent'"));
    assert!(chats.contains("progress.phase"));
    assert!(chats.contains("q.state IN ('pending','rejected')"));
}

#[test]
fn stateless_deleted_intent_streams_are_excluded_before_counting_commands() {
    let (eligible, active) = CAPACITY_SQL.split_once("), active AS (").unwrap();
    assert!(
        eligible.contains(
            "NOT EXISTS(SELECT 1 FROM stream_tickets linked WHERE linked.stream_id=s.id)"
        ),
        "Unassigned streams keep their existing capacity semantics"
    );
    assert!(
        eligible
            .contains("OR EXISTS(SELECT 1 FROM stream_tickets linked WHERE linked.stream_id=s.id"),
        "A shared stream still counts when at least one linked intent remains"
    );
    assert!(eligible.contains("NOT EXISTS(SELECT 1 FROM deleted_intents deleted WHERE deleted.ticket_id=linked.ticket_id)"),
        "A stream owned only by deleted intents cannot reserve capacity");
    assert!(
        active.contains("FROM eligible s"),
        "Every active-state branch must use the filtered streams"
    );
}

// Database-backed regression: compile-checked, not run without permission
// to start test databases. Fixtures are query-local, not persisted JSON.
#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn replaced_orchestrators_do_not_consume_implementer_capacity_but_uncertain_implementers_do() {
    let db = Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    db.execute_batch(&super::super::intent_state::lifecycle_sql())
        .unwrap();
    let fixtures="WITH streams(id,project_id,runner_id) AS (VALUES
            ('old-a','p','server'),('old-b','p','server'),('discussion','p','local'),
            ('uncertain-worker','p','local'),('mixed','p','local'),('current','p','server'),
            ('foreign','other','server'),('merging','p','local')),
        directs(stream_id) AS (SELECT NULL::text WHERE false),
        orchestrators(stream_id) AS (VALUES ('current')),
        supervisor_policies(stream_id) AS (SELECT NULL::text WHERE false),
        validation_controllers(stream_id) AS (SELECT NULL::text WHERE false),
        commands(id,stream_id,state) AS (VALUES
            ('old-a','old-a','accepted'),('old-b','old-b','accepted'),
            ('discussion','discussion','accepted'),('uncertain-worker','uncertain-worker','accepted'),
            ('mixed-control','mixed','accepted'),('mixed-worker','mixed','pending'),
            ('current','current','accepted'),('foreign','foreign','accepted'),
            ('merger','merging','accepted')),
        command_agents(command_id,role) AS (VALUES
            ('old-a','orchestrator'),('old-b','orchestrator'),('discussion',''),
            ('uncertain-worker',''),('mixed-control','orchestrator'),('mixed-worker',''),
            ('current','orchestrator'),('foreign',''),('merger',$2::text)),
        tickets(id,project_id,status) AS (VALUES ('linked','p','discussion_running')),
        stream_tickets(stream_id,ticket_id) AS (VALUES ('old-b','linked'),('merging','linked')),
        deleted_intents(ticket_id) AS (SELECT NULL::text WHERE false),
        scheduler_runs(stream_id,agent_id,prepare_id) AS
            (SELECT NULL::text,NULL::text,NULL::text WHERE false), eligible AS (";
    let fixtures = fixtures.strip_suffix("eligible AS (").unwrap();
    let sql = format!("{fixtures}{}", CAPACITY_SQL.strip_prefix("WITH ").unwrap());
    let counts = db
        .prepare(&sql)
        .unwrap()
        .query_map(params!["p", MERGER_ROLE], |row| {
            Ok((
                row.get::<_, String>("runner_id")?,
                row.get::<_, usize>("active")?,
            ))
        })
        .unwrap()
        .collect::<pg::Result<BTreeMap<_, _>>>()
        .unwrap();
    assert_eq!(counts, BTreeMap::from([("local".into(), 3)]));
    // The live incident has only the discussion; old controller commands
    // remain present and accepted, but two implementation slots are free.
    let incident = sql
        .replace(
            "('uncertain-worker','uncertain-worker','accepted')",
            "('uncertain-worker','uncertain-worker','succeeded')",
        )
        .replace(
            "('mixed-worker','mixed','pending')",
            "('mixed-worker','mixed','succeeded')",
        );
    let count = db
        .prepare(&incident)
        .unwrap()
        .query_map(params!["p", MERGER_ROLE], |row| {
            row.get::<_, usize>("active")
        })
        .unwrap()
        .collect::<pg::Result<Vec<_>>>()
        .unwrap()
        .into_iter()
        .sum::<usize>();
    assert_eq!(count, 1);
    assert_eq!(3 - count, 2);
}

#[test]
fn relational_scheduler_capacity_preserves_previous_decision_matrix() {
    let db = Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    db.execute_batch(&super::super::intent_state::lifecycle_sql())
        .unwrap();
    let fixtures="WITH cases AS (SELECT n FROM generate_series(0,511) n),
        streams AS (SELECT 's'||n AS id,CASE WHEN n&128=0 THEN 'p' ELSE 'foreign' END AS project_id,
            n::text AS runner_id FROM cases),
        directs AS (SELECT 's'||n AS stream_id FROM cases WHERE n&64<>0),
        orchestrators AS (SELECT 's'||n AS stream_id FROM cases WHERE n&32<>0 AND n%3=0),
        supervisor_policies AS (SELECT 's'||n AS stream_id FROM cases WHERE n&32<>0 AND n%3=1),
        validation_controllers AS (SELECT 's'||n AS stream_id FROM cases WHERE n&32<>0 AND n%3=2),
        tickets AS (SELECT 't'||n AS id,CASE WHEN n&128=0 THEN 'p' ELSE 'foreign' END AS project_id,
            CASE WHEN n&16=0 THEN 'in_progress' WHEN n&256=0 THEN 'done' ELSE 'cancelled' END AS status FROM cases),
        deleted_intents(ticket_id) AS (SELECT NULL::text WHERE false),
        stream_tickets AS (SELECT 's'||n AS stream_id,'t'||n AS ticket_id FROM cases WHERE n&8<>0
            UNION ALL SELECT 's'||n,'t'||n FROM cases WHERE n&8<>0),
        commands AS (
            SELECT 'busy'||n AS id,'s'||n AS stream_id,'pending' AS state FROM cases WHERE n&1<>0
            UNION ALL SELECT 'merger'||n,'s'||n,'accepted'
                FROM cases WHERE n&2<>0
            UNION ALL SELECT 'finished'||n,'s'||n,CASE WHEN n&256=0 THEN 'failed' ELSE 'succeeded' END
                FROM cases WHERE n&4<>0),
        command_agents AS (SELECT 'merger'||n AS command_id,$2::text AS role FROM cases WHERE n&2<>0),
        scheduler_runs AS (SELECT 's'||n AS stream_id,'finished'||n AS agent_id,NULL::text AS prepare_id
            FROM cases WHERE n&4<>0), eligible AS (";
    let fixtures = fixtures.strip_suffix("eligible AS (").unwrap();
    let sql = format!("{fixtures}{}", CAPACITY_SQL.strip_prefix("WITH ").unwrap());
    let mut statement = db.prepare(&sql).unwrap();
    let actual = statement
        .query_map(params!["p", MERGER_ROLE], |row| {
            Ok((
                row.get::<_, String>("runner_id")?.parse::<u16>().unwrap(),
                row.get::<_, usize>("active")?,
            ))
        })
        .unwrap()
        .collect::<pg::Result<BTreeMap<_, _>>>()
        .unwrap();
    for n in 0u16..512 {
        let busy = n & 1 != 0;
        let merging = n & 2 != 0;
        let finished = n & 4 != 0;
        let assigned = n & 8 != 0 && n & 16 == 0;
        let excluded = n & (32 | 64 | 128) != 0;
        let expected = !excluded && (busy || (!finished && !merging && assigned));
        assert_eq!(
            actual.get(&n).copied().unwrap_or(0),
            usize::from(expected),
            "case {n}"
        );
    }
}

#[test]
fn relational_scheduler_pages_preserve_priority_dependencies_and_fixed_session_checks() {
    let db = Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    db.execute_batch(&super::super::intent_state::lifecycle_sql())
        .unwrap();
    let id = |n: usize| {
        format!("00000000-0000-0000-0000-{n:012}")
            .parse::<TicketId>()
            .unwrap()
    };
    let priority = [id(1), id(13), id(22), id(41)]
        .into_iter()
        .collect::<BTreeSet<_>>();
    let fixtures="WITH tickets AS (
        SELECT '00000000-0000-0000-0000-'||lpad(n::text,12,'0') AS id,'p'::text AS project_id,
            (n%4)::smallint AS priority,n%11=0 AS draft,
            CASE WHEN n%2=0 THEN 'dispatch_waiting' ELSE 'ready' END AS status,(n/3)::bigint AS created_ms,
            NULL::text AS execution_command,
            CASE WHEN n%13=0 THEN 'root' END AS requested_session,
            CASE WHEN n%13=0 THEN 'request' END AS session_prompt_request FROM generate_series(1,80) n
        UNION ALL SELECT 'done','p',0,false,'target_main_confirmed',0,NULL,NULL,NULL
        UNION ALL SELECT 'cancelled','p',0,false,'cancelled',0,NULL,NULL,NULL),
        ticket_dependencies AS (
            SELECT '00000000-0000-0000-0000-'||lpad(n::text,12,'0') AS ticket_id,
                CASE WHEN n%10=0 THEN 'done' ELSE 'cancelled' END AS dependency_id
            FROM generate_series(1,80) n WHERE n%5=0),
        stream_tickets AS (
            SELECT '00000000-0000-0000-0000-'||lpad(n::text,12,'0') AS ticket_id
            FROM generate_series(1,80) n WHERE n%17=0) ";
    let sql = format!("{fixtures}{}", ready_page_sql());
    let mut statement = db.prepare(&sql).unwrap();
    for slots in [0, 1, 7, 32] {
        let mut cursor: Option<ReadyIntent> = None;
        let mut actual = Vec::new();
        loop {
            let page = statement
                .query_map(
                    params![
                        "p",
                        priority.iter().map(ToString::to_string).collect::<Vec<_>>(),
                        cursor.as_ref().map(|c| c.ordinary),
                        cursor.as_ref().map(|c| c.inverse_priority),
                        cursor.as_ref().map(|c| c.created_ms),
                        cursor.as_ref().map(|c| c.id.to_string()),
                        slots.clamp(1, WORK_PAGE_SIZE),
                        slots > 0
                    ],
                    ready_intent_row,
                )
                .unwrap()
                .collect::<pg::Result<Vec<_>>>()
                .unwrap();
            assert!(page.len() <= slots.clamp(1, WORK_PAGE_SIZE));
            let Some(last) = page.last() else {
                break;
            };
            cursor = Some(last.clone());
            actual.extend(page.into_iter().map(|row| row.id));
        }
        let mut expected = (1..=80)
            .filter(|n| {
                n % 11 != 0
                    && (n % 5 != 0 || n % 10 == 0)
                    && ((slots > 0 && n % 17 != 0) || n % 13 == 0)
            })
            .collect::<Vec<_>>();
        expected.sort_by_key(|n| {
            (
                !priority.contains(&id(*n)),
                -((*n % 4) as i32),
                n / 3,
                id(*n),
            )
        });
        assert_eq!(
            actual,
            expected.into_iter().map(id).collect::<Vec<_>>(),
            "slots={slots}"
        );
    }
}
