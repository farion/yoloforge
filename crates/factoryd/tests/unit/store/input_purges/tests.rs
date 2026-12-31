use super::*;

#[test]
fn stateless_preparation_waits_for_changed_inputs_not_the_age_of_a_blocker() {
    assert!(NEXT_PURGE_SQL.contains("prepared=0 AND checked_ms=0"));
    assert!(!NEXT_PURGE_SQL.contains("checked_ms<="));
    let deadlines = crate::background::PURGE_DEADLINE;
    assert!(deadlines.contains("p.prepared=0 AND p.checked_ms=0"));
    assert!(!deadlines.contains("checked_ms+"));
    let migration = concat!(
        include_str!("../../../../postgres/current/purge_sources.sql"),
        include_str!("../../../../postgres/current/purge_events.sql")
    )
    .replace("\r\n", "\n");
    assert!(migration.contains("AND p.complete=0 AND p.prepared=0"));
    assert!(migration.contains("AND NOT (NEW.checked_ms=0 AND OLD.checked_ms<>0) THEN RETURN NEW"));
    assert!(
        include_str!("../../../../postgres/current/purge_events.sql")
            .contains("'statistics.updated','desktop.aggregates','attachments.purge_blocked'")
    );
    for table in [
        "commands",
        "command_agents",
        "command_attachments",
        "runtime_terminations",
        "runtime_bindings",
        "tickets",
        "directs",
        "streams",
        "intent_input_commands",
        "deleted_intents",
        "ticket_attachments",
        "input_purge_commands",
        "supervisor_evaluations",
        "events",
    ] {
        assert!(
            migration.contains(&format!(" ON {table}\n")),
            "Missing preparation input: {table}"
        );
    }
    for forbidden in [
        "now()",
        "interval",
        "DELETE FROM input_purges",
        "SET complete=1",
    ] {
        assert!(
            !migration.contains(forbidden),
            "Pending deletions must survive, not be skipped: {forbidden}"
        );
    }
}

#[test]
fn stateless_archive_notifications_do_not_invalidate_project_purge_plans() {
    let sql = include_str!("../../../../postgres/196_purge_inputs.sql");
    let guard = sql
        .split("CREATE TRIGGER purge_input_events")
        .nth(1)
        .unwrap()
        .split("EXECUTE FUNCTION")
        .next()
        .unwrap();
    assert!(guard.contains("NEW.has_attachment OR OLD.has_attachment"));
    assert!(sql.contains("AFTER INSERT OR DELETE ON event_input_hashes"));
    assert!(guard.contains("NEW.ticket_id=NEW.aggregate_id"));
    assert!(sql.contains("EXISTS(SELECT 1 FROM tickets WHERE id=NEW.ticket_id)"));
    assert!(guard.contains("NEW.source_command_id IS NOT NULL"));
    // The state transition itself, not every subsequent journal header,
    // fences the first accepted command and final runtime ownership changes.
    assert!(
        sql.contains("(OLD.state,OLD.stream_id,OLD.runner_id,OLD.ownership_epoch,OLD.intent_key)")
    );
    assert!(!guard.contains("entity_state"));
    assert!(!guard.contains("NEW.command_id IS NOT NULL"));
    assert!(!sql.contains("PERFORM factory_purge_dirty(project)"));
    assert!(sql.contains("CREATE TRIGGER purge_input_events AFTER UPDATE OF"));
}

#[test]
fn stateless_preparation_rejects_an_input_change_during_its_snapshot() {
    for prepared in [false, true] {
        assert!(plan_is_current(prepared, 9, Some((prepared, false, 9))));
        for stale in [
            None,
            Some((prepared, true, 9)),
            Some((!prepared, false, 9)),
            Some((prepared, false, 10)),
        ] {
            assert!(!plan_is_current(prepared, 9, stale));
        }
    }
    let migration = include_str!("../../../../postgres/current/scoped_owners.sql");
    assert!(migration.contains("e.sequence=ANY(ARRAY(SELECT h.sequence FROM event_input_hashes h WHERE h.digest=d.digest))"));
    assert!(migration.contains("SELECT unnest(ARRAY(SELECT id FROM related))"));
    assert!(migration.contains("input_version=input_version+1"));
    assert!(migration.contains("p.ticket_id IN (SELECT ticket_id FROM affected)"));
    for input in [
        "continuation_root",
        "target_command_id",
        "requested_session_id",
        "event_input_hashes",
        "intent_input_commands",
    ] {
        assert!(migration.contains(input));
    }
}

#[test]
fn stateless_purge_history_deduplicates_ownership_before_serialized_writes() {
    assert!(TICKET_HISTORY_SQL.contains("SELECT DISTINCT project_id,entity_key,command_id"));
    assert!(TICKET_HISTORY_SQL.contains("aggregate_id=$1"));
    assert!(TICKET_HISTORY_SQL.contains("ticket_id=$1"));
    assert!(TICKET_HISTORY_SQL.contains("project_id IS NOT NULL"));
    assert!(!TICKET_HISTORY_SQL.contains("sequence"));
    let migration = include_str!("../../../../postgres/170_purge_history_lookup.sql");
    assert!(migration.contains("events(aggregate_id,ticket_id,project_id,entity_key,command_id)"));
    assert!(migration.contains("WHERE ticket_id IS NOT NULL AND project_id IS NOT NULL"));
    let project_id = ProjectId::new();
    let command = CommandId::new();
    let links = |key: &str, execution_command| TicketLinks {
        project_id,
        key: Some(key.into()),
        execution_command,
    };
    let (commands, keys) = historical_scope(vec![
        links("old", Some(command)),
        links("new", Some(command)),
        links("old", None),
        links("", None),
    ]);
    assert_eq!(commands, BTreeSet::from([command.to_string()]));
    assert_eq!(keys, ["new", "old"]);
}

#[test]
fn stateless_request_latency_cleanup_budgets_yield_without_stranding_a_large_record() {
    use std::time::Duration;
    assert!(cleanup_step_allowed(0, usize::MAX, Duration::MAX));
    assert!(cleanup_step_allowed(1, 0, Duration::ZERO));
    assert!(!cleanup_step_allowed(1, 0, CLEANUP_TIME_BUDGET));
    assert!(!cleanup_step_allowed(1, CLEANUP_MAX_BYTES, Duration::ZERO));
    assert!(!cleanup_step_allowed(CLEANUP_MAX_STEPS, 0, Duration::ZERO));
    assert!(cleanup_step_allowed(
        CLEANUP_MAX_STEPS - 1,
        CLEANUP_MAX_BYTES - 1,
        CLEANUP_TIME_BUDGET - Duration::from_nanos(1)
    ));
}

#[test]
fn stateless_request_latency_purge_queries_start_with_scope_and_preserve_historical_owners() {
    assert!(NEXT_SCOPED_RECEIPT_SQL.contains("FROM request_scopes WHERE scope_id=ANY($1::text[])"));
    assert!(NEXT_SCOPED_RECEIPT_SQL.contains("r.rowid>$2"));
    assert!(NEXT_SCOPED_RECEIPT_SQL.contains("ORDER BY r.rowid LIMIT 1"));
    assert!(!RETAINED_SESSION_SQL.contains("retained AS MATERIALIZED"));
    assert_eq!(
        RETAINED_SESSION_SQL
            .matches("ticket_id=aggregate_id")
            .count(),
        2
    );
    assert!(RETAINED_SESSION_SQL.contains("NOT EXISTS(SELECT 1 FROM deleted_intents"));
    assert!(RETAINED_SESSION_SQL.contains("t.project_id=$1"));
    for sql in [
        NEXT_SCOPED_RECEIPT_SQL,
        RETAINED_SESSION_SQL,
        NEXT_PURGE_SQL,
    ] {
        for forbidden in ["json", "payload", "SELECT *", "OFFSET"] {
            assert!(!sql.contains(forbidden));
        }
    }
}

#[test]
fn stateless_purge_scope_selects_only_typed_relationships_in_the_selected_scope() {
    for forbidden in ["json", "data", "SELECT *", "prompt", "summary"] {
        assert!(!EXPAND_SCOPE_SQL.contains(forbidden));
    }
    assert_eq!(EXPAND_SCOPE_SQL.matches("s.project_id=$1").count(), 3);
    assert!(EXPAND_SCOPE_SQL.contains("c.id=ANY($2::text[])"));
    assert!(EXPAND_SCOPE_SQL.contains("target_command_id=ANY($2::text[])"));
}

#[test]
fn stateless_blocked_runner_deletions_keep_their_job_and_use_a_slower_recheck() {
    assert!(PENDING_RUNNER_JOBS_SQL.contains("runner_id=$1 AND complete=0 AND retryable"));
    assert!(PENDING_RUNNER_JOBS_SQL
        .contains("CASE WHEN blocker IS NULL THEN $2::bigint ELSE $3::bigint END"));
    assert!(PENDING_RUNNER_JOBS_SQL.contains("ORDER BY checked_ms,rowid LIMIT 10"));
    assert!(PENDING_RUNNER_JOBS_SQL.contains("LEFT JOIN input_purge_job_commands"));
    assert!(!PENDING_RUNNER_JOBS_SQL.contains("UPDATE"));
    assert!(!PENDING_RUNNER_JOBS_SQL.contains("DELETE"));
}

#[test]
fn stateless_purge_retry_policy_stops_delivery_without_faking_deletion_or_reactivating_old_errors()
{
    let migration = include_str!("../../../../postgres/181_purge_retry_policy.sql");
    assert!(migration.contains("retryable boolean NOT NULL DEFAULT true"));
    assert!(!migration.contains("UPDATE input_purge_jobs"));
    assert!(!migration.contains("DELETE FROM"));
    let ticket = TicketId::new();
    let status =
        |complete, pending| purge_status(ticket, complete, true, Some("old".into()), None, pending);
    let stopped = status(false, Some((Some("Disk offline".into()), false)));
    assert!(!stopped.complete);
    assert_eq!(stopped.blocker.as_deref(), Some("Disk offline"));
    assert!(stopped
        .solution
        .unwrap()
        .contains("Automatische Löschversuche sind beendet."));
    let waiting = status(false, Some((None, true)));
    assert_eq!(waiting.blocker.as_deref(), Some("old"));
    let cleaning = status(false, None);
    assert!(!cleaning.complete);
    assert!(cleaning.blocker.unwrap().contains("Anhangbereinigung"));
    let done = status(true, None);
    assert!(done.complete && done.blocker.is_none() && done.solution.is_none());
}

// Compile-only without explicit database test permission.
#[test]
fn scoped_shared_session_query_keeps_historical_owners_and_project_boundaries() {
    let db = Connection::open_test(":memory:").unwrap();
    db.execute_batch("CREATE TABLE tickets(id text PRIMARY KEY,project_id text,key text,
            execution_command text,requested_session text);
        CREATE TABLE deleted_intents(ticket_id text PRIMARY KEY);
        CREATE TABLE events(command_id text,ticket_id text,aggregate_id text,requested_session_id text);
        INSERT INTO tickets VALUES('retained','project','KEEP',NULL,NULL),
            ('foreign','elsewhere','FOREIGN','command','session');
        INSERT INTO events VALUES('command','retained','retained',NULL)").unwrap();
    let owner = || {
        db.query_row(
            RETAINED_SESSION_SQL,
            params![
                "project",
                vec!["command".to_string()],
                vec!["session".to_string()]
            ],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .unwrap()
    };
    assert_eq!(
        owner().as_deref(),
        Some("KEEP"),
        "Historical execution still owns the session"
    );
    db.execute_batch("UPDATE events SET command_id=NULL,requested_session_id='session'")
        .unwrap();
    assert_eq!(
        owner().as_deref(),
        Some("KEEP"),
        "Historical requested session also protects originals"
    );
    db.execute_batch("UPDATE events SET aggregate_id='unrelated'")
        .unwrap();
    assert_eq!(owner(), None, "Do not attribute unrelated event references");
    db.execute_batch(
        "UPDATE events SET aggregate_id='retained';
        INSERT INTO deleted_intents VALUES('retained')",
    )
    .unwrap();
    assert_eq!(
        owner(),
        None,
        "Deleted owners release references; other projects do not claim them"
    );
    db.execute_batch(
        "DELETE FROM deleted_intents; DELETE FROM events;
        UPDATE tickets SET execution_command='command' WHERE id='retained'",
    )
    .unwrap();
    assert_eq!(
        owner().as_deref(),
        Some("KEEP"),
        "Current execution owner remains protected"
    );
}

// Compile-only without explicit database test permission.
#[test]
fn relational_purge_scope_expands_sessions_and_supervisor_cycles_without_project_history() {
    let mut db = Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    db.execute_batch("CREATE TABLE streams(id text PRIMARY KEY,project_id text NOT NULL);
        CREATE TABLE commands(id text PRIMARY KEY,stream_id text NOT NULL REFERENCES streams(id));
        CREATE TABLE command_agents(command_id text PRIMARY KEY REFERENCES commands(id),continuation_root text);
        CREATE TABLE supervisor_evaluations(command_id text PRIMARY KEY,target_command_id text NOT NULL)").unwrap();
    let project = ProjectId::new();
    db.execute(
        "INSERT INTO streams(id,project_id) VALUES('local',$1),('foreign',$2)",
        params![project.to_string(), ProjectId::new().to_string()],
    )
    .unwrap();
    db.execute_batch(
        "INSERT INTO commands(id,stream_id) VALUES
        ('root','local'),('tail','local'),('sibling','local'),('supervisor','local'),
        ('supervisor-tail','local'),('unrelated','local'),('foreign','foreign');
        INSERT INTO command_agents(command_id,continuation_root) VALUES
        ('tail','root'),('sibling','root'),('supervisor-tail','supervisor'),('foreign','root');
        INSERT INTO supervisor_evaluations(command_id,target_command_id) VALUES
        ('supervisor','sibling'),('root','supervisor-tail')",
    )
    .unwrap();
    let tx = db.read_transaction().unwrap();
    let expected = ["root", "tail", "sibling", "supervisor", "supervisor-tail"]
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    assert_eq!(
        expand_scope(&tx, project, BTreeSet::from(["tail".into()])).unwrap(),
        expected
    );
    assert!(expand_scope(&tx, project, BTreeSet::new())
        .unwrap()
        .is_empty());
    assert_eq!(
        expand_scope(&tx, project, BTreeSet::from(["unrelated".into()])).unwrap(),
        BTreeSet::from(["unrelated".into()])
    );
}

#[test]
fn typed_excerpt_phase_preserves_durable_cleanup_cursor_positions() {
    assert_eq!(CLEANUP_TABLES[0], ("tickets", "", "id"));
    assert_eq!(CLEANUP_TABLES[1], ("commands", "", "id"));
    assert_eq!(
        CLEANUP_TABLES[4],
        ("archive_messages", "data", "command_id")
    );
    assert_eq!(CLEANUP_TABLES[5], ("excerpts", "", "command_id"));
    assert_eq!(
        CLEANUP_TABLES[6],
        ("session_prompt_queue", "", "command_id")
    );
    let mut cursor = CleanupCursor {
        phase: 5,
        item: 17,
        after: 9876543210,
    };
    cursor.advance_phase();
    assert_eq!((cursor.phase, cursor.item, cursor.after), (6, 0, 0));
}
