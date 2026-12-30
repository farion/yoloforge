use super::*;
use tokio::sync::Notify;

#[test]
fn stateless_capacity_inputs_are_explicit_and_never_status_or_time_based() {
    let migration=include_str!("../../../postgres/current/capacity.sql").replace("\r\n","\n");
    assert!(KINDS.contains(&"capacity"));
    for table in ["commands","command_agents","projects","streams","tickets","stream_tickets",
        "scheduler_runs","directs","orchestrators","supervisor_policies","validation_controllers","deleted_intents"] {
        assert!(migration.contains(&format!(" ON {table}\n")),"Missing capacity source {table}");
    }
    for excluded in ["project_releases","project_sync","events","project_local_targets","live_automatic_runners"] {
        assert!(!migration.contains(&format!(" ON {excluded}\n")),"Status/transport source {excluded} must not recalculate occupied slots");
    }
    assert!(migration.contains("(OLD.state,OLD.stream_id) IS NOT DISTINCT FROM (NEW.state,NEW.stream_id)"));
    assert!(migration.contains("(OLD.max_sessions,OLD.deleted) IS NOT DISTINCT FROM"));
    assert!(!migration.contains("now()"));
    assert!(!migration.contains("interval"));
}

#[tokio::test]
async fn stateless_empty_background_queue_waits_without_a_poll_timeout() {
    let channel=Notify::new();
    let idle=wait_for_change(channel.notified(),None);
    assert!(tokio::time::timeout(Duration::from_millis(20),idle).await.is_err());
    channel.notify_one();
    tokio::time::timeout(Duration::from_millis(20),wait_for_change(channel.notified(),None)).await.unwrap();
}

#[tokio::test]
async fn stateless_background_deadlines_and_changes_both_resume_work() {
    let channel=Notify::new();
    wait_for_change(channel.notified(),Some(crate::unix_ms().saturating_sub(1))).await;
    // A notification arriving between the durable read and awaiting is retained.
    let changed=channel.notified();
    channel.notify_one();
    tokio::time::timeout(Duration::from_millis(20),
        wait_for_change(changed,Some(crate::unix_ms()+60_000))).await.unwrap();
}

#[test]
fn stateless_background_acknowledgement_is_revision_fenced_and_restart_safe() {
    let source=include_str!("../../../src/background.rs").split("#[cfg(test)]").next().unwrap();
    assert!(source.contains("project_id=$2 AND revision=$3"));
    let migration=include_str!("../../../postgres/175_background_work.sql").replace("\r\n","\n");
    assert!(migration.contains("revision=excluded.revision"));
    assert!(migration.contains("LEAST(background_work.ready_ms,excluded.ready_ms)"));
    assert!(!migration.contains("AFTER DELETE ON background_work"));
    assert!(migration.contains("pg_notify('factory_background'"));
    let listener=include_str!("../../../src/database/background_notifications.rs");
    assert!(listener.find("LISTEN factory_background").unwrap()<listener.find("if *bootstrap").unwrap());
    assert!(listener.contains("wakeups.background_all()"));
}

#[test]
fn stateless_background_projection_outputs_do_not_feed_workflow_inputs() {
    let migration=include_str!("../../../postgres/175_background_work.sql").replace("\r\n","\n");
    let event=migration.split("CREATE FUNCTION factory_background_event").nth(1).unwrap();
    assert!(event.find("'statistics.updated','desktop.aggregates'").unwrap()
        <event.find("factory_background_project(project)").unwrap());
    assert!(migration.contains("OLD IS NOT DISTINCT FROM NEW"));
    for table in ["statistics_work","direct_decision_work","token_projection_work","statistics_native_sessions"] {
        assert!(migration.contains(&format!("ON {table}\n")));
    }
    let archive=include_str!("../../../src/store/archive.rs").replace("\r\n","\n");
    assert!(archive.contains("if content_changed {\n            super::conversation_order::publications"));
}

#[test]
fn stateless_background_migration_separates_durable_and_runtime_relations() {
    let migration=include_str!("../../../postgres/175_background_work.sql").replace("\r\n","\n");
    let runtime=include_str!("../../../postgres/runtime.sql");
    for definition in runtime.split("CREATE UNLOGGED TABLE").skip(1) {
        let table=definition.split('(').next().unwrap().trim();
        assert!(!migration.contains(&format!("ON {table}\n")),
            "Runtime relation {table} is created only after the durable migration commits");
    }
    assert!(runtime.contains("AFTER DELETE ON project_sync_ready"));
    let command=migration.split("CREATE FUNCTION factory_background_command(id text)").nth(1).unwrap()
        .split("CREATE FUNCTION").next().unwrap();
    assert!(command.contains("WHERE c.id=$1"),
        "The command argument must not conflict with joined id columns");
    let ingress=include_str!("../../../src/store/structured_storage/events.rs");
    assert!(ingress.contains("history_kind,has_attachment,project_id,command_id)"));
}

#[test]
fn stateless_summary_only_statistics_have_a_changed_source_event_and_publication_waits_for_capacity() {
    let native=include_str!("../../../src/store/statistics_native.rs").split("#[cfg(test)]").next().unwrap();
    assert!(native.contains("if summaries_changed {"));
    assert!(native.contains("if updated>0 {"));
    let statistics=include_str!("../../../src/store/statistics.rs").split("pub fn publish_statistics_updates").nth(1).unwrap()
        .split("pub fn statistics(").next().unwrap();
    assert!(statistics.contains("let mut db=self.0.background_write()?;"),
        "Publication waits in reserved background capacity rather than retrying an empty projection");
    assert!(!statistics.contains("else {return Err(StoreError::WorkConflict);}"));
    let background=include_str!("../../../src/background.rs");
    assert!(background.contains("let deadline=if retry {Some(now+1000)}"));
    assert!(background.contains("store.finish_background(kind,&work,result.is_err())"),
        "Real acquisition/database failures retain the existing durable retry");
}
