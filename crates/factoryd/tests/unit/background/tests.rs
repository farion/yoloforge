use super::*;
use tokio::sync::Notify;

#[test]
fn stateless_background_deadlines_keep_due_snapshot_and_earliest_future() {
    let project=ProjectId::new();
    let item=|at|(Work {project,snapshot:format!("snapshot-{at}")},at);
    assert_eq!(due_work(vec![],10).1,None);
    let (due,deadline)=due_work(vec![item(11),item(12)],10);
    assert!(due.is_empty());
    assert_eq!(deadline,Some(11));
    let (due,deadline)=due_work(vec![item(10),item(12)],10);
    assert_eq!(due.len(),1);
    assert_eq!(due[0].snapshot,"snapshot-10");
    assert_eq!(deadline,Some(12));
}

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
fn stateless_background_acknowledgement_is_snapshot_fenced_and_restart_safe() {
    let source=include_str!("../../../src/background.rs").split("#[cfg(test)]").next().unwrap();
    assert!(source.contains("pg_current_snapshot()::text"));
    assert!(source.contains("pg_visible_in_snapshot(producer,$3::text::pg_snapshot)"));
    let migration=include_str!("../../../postgres/196_targeted_work.sql");
    assert!(migration.contains("PRIMARY KEY(kind,project_id,producer)"));
    assert!(migration.contains("WHERE background_work.ready_ms>excluded.ready_ms"));
    assert!(!migration.contains("AFTER DELETE ON background_work"));
    assert!(include_str!("../../../postgres/current/background.sql").contains("pg_notify('factory_background'"));
    let listener=include_str!("../../../src/database/background_notifications.rs");
    assert!(listener.find("LISTEN factory_background").unwrap()<listener.find("if *bootstrap").unwrap());
    assert!(listener.contains("wakeups.background_all()"));
    assert!(listener.contains("SELECT kind,id FROM active_projects CROSS JOIN"));
}

#[test]
fn stateless_background_projection_outputs_do_not_feed_workflow_inputs() {
    let migration=include_str!("../../../postgres/196_targeted_work.sql");
    let event=migration.split("FUNCTION factory_background_event()").nth(1).unwrap()
        .split("END $$;").next().unwrap();
    let (allowed,dispatch)=event.split_once("THEN RETURN NEW; END IF;").unwrap();
    assert!(allowed.contains("NEW.kind NOT IN"));
    for kind in ["statistics.updated","desktop.aggregates","archive.updated","command.updated",
        "stream.updated","direct.prompted","archive.subagents"] {
        assert!(!allowed.contains(&format!("'{kind}'")));
    }
    assert!(allowed.contains("'direct.attention'"));
    assert!(dispatch.contains("factory_background_enqueue('desktop',project)"));
    assert!(migration.contains("OLD IS NOT DISTINCT FROM NEW"));
    for trigger in ["background_command_progress","direct_decision_progress_dirty","token_projection_dirty",
        "statistics_archive_dirty","direct_decision_archive_dirty","background_archive_completion"] {
        assert!(migration.contains(&format!("DROP TRIGGER IF EXISTS {trigger} ON")));
    }
    let archive=include_str!("../../../src/store/archive.rs").replace("\r\n","\n");
    assert!(archive.contains("if content_changed {\n            super::conversation_order::publications"));
}

#[test]
fn stateless_late_commits_publish_history_under_their_own_delivery_position() {
    let migration=include_str!("../../../postgres/196_targeted_work.sql");
    assert!(migration.contains("AFTER INSERT ON events DEFERRABLE INITIALLY DEFERRED"));
    assert!(migration.contains("UPDATE events SET delivery=position WHERE sequence=NEW.sequence"));
    assert!(migration.contains("COALESCE(delivery,sequence) AS sequence,sequence AS history_id"));
    let archive=include_str!("../../../src/store/archive_stream.rs");
    let headers=include_str!("../../../src/store/desktop.rs").split_once("fn stream_headers(").unwrap().1;
    assert!(archive.contains("Self::stream_headers(&tx,after,limit.min(4))"));
    assert!(headers.contains("project_id,history_id FROM factory_event_feed"));
    assert!(headers.contains("rev.event_sequence=e.history_id"));
    assert!(headers.contains("a.command_id=e.aggregate_id AND a.revision=rev.record_root_value"));
    assert!(archive.contains("statuses.remove(&event.sequence)"));
    assert!(!archive.contains("archive_state_storage::status("));
    assert!(headers.contains("THEN e.history_id END"));
    assert!(headers.contains("references.insert(event.sequence,value)"));
    assert!(archive.contains("references.get(&event.sequence)"));
    let history=include_str!("../../../src/store/structured_storage/events.rs");
    assert!(history.contains("payloads.remove(&history)"));
    for installer in [include_str!("../../../src/store/bootstrap/bridge.rs"),
        include_str!("../../../src/store/bootstrap/current.rs")] {
        assert!(installer.contains("196_targeted_work.sql"));
        assert!(installer.contains("196_purge_inputs.sql"));
    }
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
    assert!(statistics.contains("let mut db=self.0.background(\"statistics\")?;"),
        "Publication waits in reserved background capacity rather than retrying an empty projection");
    assert!(!statistics.contains("else {return Err(StoreError::WorkConflict);}"));
    let background=include_str!("../../../src/background.rs");
    assert!(background.contains("let deadline=if retry {Some(now+1000)}"));
    assert!(background.contains("store.finish_background(kind,&work,result.is_err())"),
        "Real acquisition/database failures retain the existing durable retry");
}
