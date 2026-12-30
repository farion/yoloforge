use super::*;

#[test]
fn stateless_preparation_waits_for_changed_inputs_not_the_age_of_a_blocker() {
    assert!(NEXT_PURGE_SQL.contains("prepared=0 AND checked_ms=0"));
    assert!(!NEXT_PURGE_SQL.contains("checked_ms<="));
    let background=include_str!("../../../../src/background.rs");
    let deadlines=background.split("\"purges\"=>tx.query_row(").nth(1).unwrap()
        .split("\"statistics\"=>").next().unwrap();
    assert!(deadlines.contains("p.prepared=0 AND p.checked_ms=0"));
    assert!(!deadlines.contains("checked_ms+"));
    let migration=concat!(include_str!("../../../../postgres/current/purge_sources.sql"),
        include_str!("../../../../postgres/current/purge_events.sql")).replace("\r\n","\n");
    assert!(migration.contains("AND p.complete=0 AND p.prepared=0"));
    assert!(migration.contains("AND NOT (NEW.checked_ms=0 AND OLD.checked_ms<>0) THEN RETURN NEW"));
    assert!(include_str!("../../../../postgres/current/purge_events.sql")
        .contains("'statistics.updated','desktop.aggregates','attachments.purge_blocked'"));
    for table in ["commands","command_agents","command_attachments","runtime_terminations","runtime_bindings",
        "tickets","directs","streams","intent_input_commands","deleted_intents","ticket_attachments",
        "input_purge_commands","supervisor_evaluations","events"] {
        assert!(migration.contains(&format!(" ON {table}\n")),"Missing preparation input: {table}");
    }
    for forbidden in ["now()","interval","DELETE FROM input_purges","SET complete=1"] {
        assert!(!migration.contains(forbidden),"Pending deletions must survive, not be skipped: {forbidden}");
    }
}

#[test]
fn stateless_archive_notifications_do_not_invalidate_project_purge_plans() {
    let sql=include_str!("../../../../postgres/current/purge_events.sql");
    let guard=sql.split("IF (attachment_input").nth(1).unwrap().split("THEN RETURN NEW; END IF;").next().unwrap();
    assert!(guard.contains("IS NOT TRUE"),"NULL provenance fields are not new deletion inputs");
    assert!(sql.contains("attachment_input:=NEW.has_attachment OR OLD.has_attachment"),
        "Removing historical attachment evidence must also fence preparation");
    assert!(sql.contains("EXISTS(SELECT 1 FROM event_input_hashes WHERE sequence=NEW.sequence)"),
        "Hash-only historical input evidence must remain protected even without an inline attachment");
    assert!(guard.contains("NEW.ticket_id=NEW.aggregate_id AND NEW.project_id IS NOT NULL"),
        "Retained and deleted historical Intent owners must remain preparation inputs");
    assert!(guard.contains("EXISTS(SELECT 1 FROM tickets WHERE id=NEW.ticket_id)"),
        "Command IDs also populate ticket_id; only actual Intent owners invalidate preparation");
    assert!(guard.contains("COALESCE(NEW.source_command_id,OLD.source_command_id) IS NOT NULL"),
        "Supervisor provenance must remain protected");
    assert!(guard.contains("e.entity_state='accepted' AND e.sequence<NEW.sequence"),
        "Repeated accepted progress must not restart preparation, but the first session acceptance must");
    assert!(!guard.contains("NEW.command_id IS NOT NULL"),"A command notification alone is not new provenance");
    assert!(sql.contains("PERFORM factory_purge_dirty(project)"));
    assert!(sql.contains("CREATE TRIGGER purge_input_events AFTER UPDATE OF"));
    assert!(!sql.contains("AFTER INSERT"),"A header INSERT has not written its historical ownership yet");
    assert!(sql.contains("IS NOT DISTINCT FROM"),"Unchanged archive metadata must not enqueue work");
    let storage=include_str!("../../../../src/store/structured_storage/events.rs");
    assert!(storage.find("INSERT INTO event_input_hashes").unwrap()<storage.find("event_replay::save_event(").unwrap(),
        "The metadata trigger must see hashes before it evaluates the completed event");
    let bridge=include_str!("../../../../src/store/bootstrap/bridge.rs").replace("\r\n","\n");
    assert!(bridge.contains("if version == 192 {\n        tx.execute_batch(include_str!(\"../../../postgres/current/purge_events.sql\"))?;"));
}

#[test]
fn stateless_preparation_rejects_an_input_change_during_its_snapshot() {
    let source=include_str!("../../../../src/store/input_purges.rs");
    let worker=source.split("fn advance_input_purges_in(").nth(1).unwrap()
        .split("pub fn input_purge_status(").next().unwrap();
    assert!(worker.find("let revision=input_revision(").unwrap()<worker.find("prepare(&tx,ticket)").unwrap());
    assert!(worker.find("input_revision(&tx,ticket)?!=revision").unwrap()<worker.find("apply_preparation(").unwrap());
    let migration=include_str!("../../../../postgres/current/purge_sources.sql");
    let dirty=migration.split("CREATE OR REPLACE FUNCTION").next().unwrap();
    assert!(dirty.contains("PERFORM factory_background_enqueue('purges',project)"),
        "Even changes to an already-dirty input must fence an in-flight plan");
}

#[test]
fn stateless_purge_history_deduplicates_ownership_before_serialized_writes() {
    assert!(TICKET_HISTORY_SQL.contains("SELECT DISTINCT project_id,entity_key,command_id"));
    assert!(TICKET_HISTORY_SQL.contains("aggregate_id=$1"));
    assert!(TICKET_HISTORY_SQL.contains("ticket_id=$1"));
    assert!(TICKET_HISTORY_SQL.contains("project_id IS NOT NULL"));
    assert!(!TICKET_HISTORY_SQL.contains("sequence"));
    let migration=include_str!("../../../../postgres/170_purge_history_lookup.sql");
    assert!(migration.contains("events(aggregate_id,ticket_id,project_id,entity_key,command_id)"));
    assert!(migration.contains("WHERE ticket_id IS NOT NULL AND project_id IS NOT NULL"));
    let source=include_str!("../../../../src/store/input_purges.rs");
    let prepare=source.split("fn prepare(").nth(1).unwrap().split("let keys =").next().unwrap();
    assert!(prepare.contains("collect::<BTreeSet<_>>()"));
}

#[test]
fn stateless_request_latency_cleanup_budgets_yield_without_stranding_a_large_record() {
    use std::time::Duration;
    assert!(cleanup_step_allowed(0, usize::MAX, Duration::MAX));
    assert!(cleanup_step_allowed(1, 0, Duration::ZERO));
    assert!(!cleanup_step_allowed(1, 0, CLEANUP_TIME_BUDGET));
    assert!(!cleanup_step_allowed(1, CLEANUP_MAX_BYTES, Duration::ZERO));
    assert!(!cleanup_step_allowed(CLEANUP_MAX_STEPS, 0, Duration::ZERO));
    assert!(cleanup_step_allowed(CLEANUP_MAX_STEPS - 1, CLEANUP_MAX_BYTES - 1,
        CLEANUP_TIME_BUDGET - Duration::from_nanos(1)));
}

#[test]
fn stateless_request_latency_purge_queries_start_with_scope_and_preserve_historical_owners() {
    assert!(NEXT_SCOPED_RECEIPT_SQL.contains("FROM request_scopes WHERE scope_id=ANY($1::text[])"));
    assert!(NEXT_SCOPED_RECEIPT_SQL.contains("r.rowid>$2"));
    assert!(NEXT_SCOPED_RECEIPT_SQL.contains("ORDER BY r.rowid LIMIT 1"));
    assert!(!RETAINED_SESSION_SQL.contains("retained AS MATERIALIZED"));
    assert_eq!(RETAINED_SESSION_SQL.matches("ticket_id=aggregate_id").count(), 2);
    assert!(RETAINED_SESSION_SQL.contains("NOT EXISTS(SELECT 1 FROM deleted_intents"));
    assert!(RETAINED_SESSION_SQL.contains("t.project_id=$1"));
    for sql in [NEXT_SCOPED_RECEIPT_SQL, RETAINED_SESSION_SQL, NEXT_PURGE_SQL] {
        for forbidden in ["json", "payload", "SELECT *", "OFFSET"] {
            assert!(!sql.contains(forbidden));
        }
    }
}

#[test]
fn stateless_purge_scope_selects_only_typed_relationships_in_the_selected_scope() {
    for forbidden in ["json","data","SELECT *","prompt","summary"] {
        assert!(!EXPAND_SCOPE_SQL.contains(forbidden));
    }
    assert_eq!(EXPAND_SCOPE_SQL.matches("s.project_id=$1").count(),3);
    assert!(EXPAND_SCOPE_SQL.contains("c.id=ANY($2::text[])"));
    assert!(EXPAND_SCOPE_SQL.contains("target_command_id=ANY($2::text[])"));
}

#[test]
fn stateless_blocked_runner_deletions_keep_their_job_and_use_a_slower_recheck() {
    assert!(PENDING_RUNNER_JOBS_SQL.contains("runner_id=$1 AND complete=0 AND retryable"));
    assert!(PENDING_RUNNER_JOBS_SQL.contains("CASE WHEN blocker IS NULL THEN $2::bigint ELSE $3::bigint END"));
    assert!(PENDING_RUNNER_JOBS_SQL.contains("ORDER BY checked_ms,rowid LIMIT 10"));
    assert!(PENDING_RUNNER_JOBS_SQL.contains("LEFT JOIN input_purge_job_commands"));
    assert!(!PENDING_RUNNER_JOBS_SQL.contains("UPDATE"));
    assert!(!PENDING_RUNNER_JOBS_SQL.contains("DELETE"));
}

#[test]
fn stateless_purge_retry_policy_stops_delivery_without_faking_deletion_or_reactivating_old_errors() {
    let migration = include_str!("../../../../postgres/181_purge_retry_policy.sql");
    assert!(migration.contains("retryable boolean NOT NULL DEFAULT true"));
    assert!(!migration.contains("UPDATE input_purge_jobs"));
    assert!(!migration.contains("DELETE FROM"));
    let source = include_str!("../../../../src/store/input_purges.rs");
    let report = source.split("pub fn report_input_purge(").nth(1).unwrap();
    assert!(report.contains("retryable=retryable AND $5"), "Stale retry reports cannot restart a stopped job");
    let status = source.split("pub fn input_purge_status(").nth(1).unwrap()
        .split("pub fn pending_input_purges(").next().unwrap();
    assert!(status.contains("ORDER BY retryable,rowid"), "Do not hide a stopped error behind queued work");
    assert!(status.contains("else if stopped"));
    assert!(status.contains("Automatische Löschversuche sind beendet."));
    let cleanup = source.split("fn finish(").nth(1).unwrap()
        .split("let mut ids").next().unwrap();
    assert!(cleanup.contains("complete=0"), "A stopped runner job must still prevent a false deletion receipt");
    assert!(!cleanup.contains("retryable"), "Do not purge server copies past an unsuccessful runner deletion");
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
    let owner = || db.query_row(RETAINED_SESSION_SQL,
        params!["project",vec!["command".to_string()],vec!["session".to_string()]],
        |r| r.get::<_,String>(0)).optional().unwrap();
    assert_eq!(owner().as_deref(),Some("KEEP"),"Historical execution still owns the session");
    db.execute_batch("UPDATE events SET command_id=NULL,requested_session_id='session'").unwrap();
    assert_eq!(owner().as_deref(),Some("KEEP"),"Historical requested session also protects originals");
    db.execute_batch("UPDATE events SET aggregate_id='unrelated'").unwrap();
    assert_eq!(owner(),None,"Do not attribute unrelated event references");
    db.execute_batch("UPDATE events SET aggregate_id='retained';
        INSERT INTO deleted_intents VALUES('retained')").unwrap();
    assert_eq!(owner(),None,"Deleted owners release references; other projects do not claim them");
    db.execute_batch("DELETE FROM deleted_intents; DELETE FROM events;
        UPDATE tickets SET execution_command='command' WHERE id='retained'").unwrap();
    assert_eq!(owner().as_deref(),Some("KEEP"),"Current execution owner remains protected");
}

// Compile-only without explicit database test permission.
#[test]
fn relational_purge_scope_expands_sessions_and_supervisor_cycles_without_project_history() {
    let mut db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    db.execute_batch("CREATE TABLE streams(id text PRIMARY KEY,project_id text NOT NULL);
        CREATE TABLE commands(id text PRIMARY KEY,stream_id text NOT NULL REFERENCES streams(id));
        CREATE TABLE command_agents(command_id text PRIMARY KEY REFERENCES commands(id),continuation_root text);
        CREATE TABLE supervisor_evaluations(command_id text PRIMARY KEY,target_command_id text NOT NULL)").unwrap();
    let project=ProjectId::new();
    db.execute("INSERT INTO streams(id,project_id) VALUES('local',$1),('foreign',$2)",
        params![project.to_string(),ProjectId::new().to_string()]).unwrap();
    db.execute_batch("INSERT INTO commands(id,stream_id) VALUES
        ('root','local'),('tail','local'),('sibling','local'),('supervisor','local'),
        ('supervisor-tail','local'),('unrelated','local'),('foreign','foreign');
        INSERT INTO command_agents(command_id,continuation_root) VALUES
        ('tail','root'),('sibling','root'),('supervisor-tail','supervisor'),('foreign','root');
        INSERT INTO supervisor_evaluations(command_id,target_command_id) VALUES
        ('supervisor','sibling'),('root','supervisor-tail')").unwrap();
    let tx=db.read_transaction().unwrap();
    let expected=["root","tail","sibling","supervisor","supervisor-tail"]
        .into_iter().map(str::to_owned).collect::<BTreeSet<_>>();
    assert_eq!(expand_scope(&tx,project,BTreeSet::from(["tail".into()])).unwrap(),expected);
    assert!(expand_scope(&tx,project,BTreeSet::new()).unwrap().is_empty());
    assert_eq!(expand_scope(&tx,project,BTreeSet::from(["unrelated".into()])).unwrap(),
        BTreeSet::from(["unrelated".into()]));
}

#[test]
fn typed_excerpt_phase_preserves_durable_cleanup_cursor_positions() {
    assert_eq!(CLEANUP_TABLES[0],("tickets","","id"));
    assert_eq!(CLEANUP_TABLES[1],("commands","","id"));
    assert_eq!(CLEANUP_TABLES[4],("archive_messages","data","command_id"));
    assert_eq!(CLEANUP_TABLES[5],("excerpts","","command_id"));
    assert_eq!(CLEANUP_TABLES[6],("session_prompt_queue","","command_id"));
    let mut cursor=CleanupCursor {phase:5,item:17,after:9876543210};
    cursor.advance_phase();
    assert_eq!((cursor.phase,cursor.item,cursor.after),(6,0,0));
}
