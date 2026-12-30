use super::*;
use std::{cell::Cell,time::Duration};

#[tokio::test]
async fn stateless_inbox_authorization_reuses_unchanged_work_and_keeps_real_inputs_live() {
    let queues=Wakeups::default();
    let runner=RunnerId::new();
    let work=queues.channel(runner);
    let auth=queues.background("auth");
    let reads=Cell::new(0);
    let authorizations=Cell::new(0);
    let cache=RevisionRead::<bool>::default();
    let receive=receive_scheduled_with_events(&work,Some(&auth),Instant::now()+Duration::from_secs(60),|_|async {
        authorizations.set(authorizations.get()+1);
        let revision=queues.revision(runner);
        let value=cache.read(revision,|| {
            reads.set(reads.get()+1);
            Ok::<_,()>(revision>0)
        })?;
        Ok::<_,()>((value,None))
    },|ready,_|*ready);
    tokio::pin!(receive);
    assert!(tokio::time::timeout(Duration::from_millis(10),&mut receive).await.is_err());
    queues.events.notify_waiters();
    assert!(tokio::time::timeout(Duration::from_millis(10),&mut receive).await.is_err());
    assert_eq!(authorizations.get(),1);
    auth.notify_waiters();
    assert!(tokio::time::timeout(Duration::from_millis(10),&mut receive).await.is_err());
    assert_eq!(authorizations.get(),2);
    assert_eq!(reads.get(),1);
    queues.wake(runner);
    assert!(tokio::time::timeout(Duration::from_millis(100),receive).await.unwrap().unwrap());
    assert_eq!(reads.get(),2);
    let route=include_str!("../../../src/work_routes/receive.rs");
    assert!(!route.contains("store.events_changed()"));
    assert!(route.find("!identity.active(&store)").unwrap()<route.find("cached.read(revision").unwrap());
}

#[test]
fn stateless_display_events_cannot_reenter_orchestration_through_the_generic_event_trigger() {
    let sql=include_str!("../../../postgres/186_work_input_scope.sql");
    let guard=sql.split("THEN RETURN NEW; END IF;").next().unwrap();
    for kind in ["statistics.updated","desktop.aggregates","project.sync","archive.subagents"] {
        assert!(guard.contains(kind),"{kind}");
    }
    assert!(sql.contains("factory_background_project(project)"));
    assert!(sql.contains("factory_background_enqueue('tokens',project)"));
    let sync=include_str!("../../../postgres/185_sync_observation_scope.sql");
    assert!(sync.contains("factory_background_project(NEW.project_id)"),"Actual head changes still enter the workflow");
}

#[test]
fn stateless_factory_execution_lanes_use_work_and_cleanup_not_the_public_event_feed() {
    let source=include_str!("../../../src/factory_sessions.rs");
    let lane=source.split("async fn run_lane(").nth(1).unwrap().split("#[derive(Debug)]").next().unwrap();
    assert!(!lane.contains("events_changed()"));
    for signal in ["factory_session_wakeup()","factory_session_cleanup_wakeup()",
        "command_changed.as_mut().enable()","cleanup_changed.as_mut().enable()"] {
        assert!(lane.contains(signal),"{signal}");
    }
    let store=include_str!("../../../src/store/factory_merger.rs");
    assert!(store.contains("self.command_wakeup(actor())"));
    assert!(store.contains("background(\"queue:session\")"));
}

#[tokio::test]
async fn stateless_queue_work_arriving_during_cached_authorization_is_not_lost() {
    let channel=Notify::new();
    let access=Notify::new();
    let initial=Cell::new(true);
    let result=receive_scheduled_with_events(&channel,Some(&access),
        Instant::now()+Duration::from_secs(60),|cause| {
            let (channel,access,initial)=(&channel,&access,&initial);
            async move {
                if initial.replace(false) {access.notify_waiters();}
                if cause==ReadCause::Access {channel.notify_waiters();}
                Ok::<_,()>((cause==ReadCause::Work,None))
            }
        },|ready,_|*ready);
    assert!(tokio::time::timeout(Duration::from_millis(100),result).await.unwrap().unwrap());
}

#[tokio::test]
async fn stateless_queue_access_changes_revalidate_without_becoming_new_work() {
    let queues=Wakeups::default();
    let channel=queues.background("queue:runtime");
    let access=queues.background("auth");
    let reads=Cell::new(0);
    let checks=Cell::new(0);
    let receive=receive_scheduled_with_events(&channel,Some(&access),
        Instant::now()+Duration::from_secs(60),|cause| {
            let (reads,checks)=(&reads,&checks);
            async move {
            checks.set(checks.get()+1);
            if cause!=ReadCause::Access {reads.set(reads.get()+1);}
            Ok::<_,()>((reads.get()>1,None))
            }
        },|ready,_|*ready);
    tokio::pin!(receive);
    assert!(tokio::time::timeout(Duration::from_millis(10),&mut receive).await.is_err());
    queues.events.notify_waiters();
    queues.background("queue:release").notify_waiters();
    assert!(tokio::time::timeout(Duration::from_millis(10),&mut receive).await.is_err());
    assert_eq!(reads.get(),1);
    access.notify_waiters();
    assert!(tokio::time::timeout(Duration::from_millis(10),&mut receive).await.is_err());
    assert_eq!(reads.get(),1);
    assert_eq!(checks.get(),2);
    channel.notify_waiters();
    assert!(tokio::time::timeout(Duration::from_millis(100),&mut receive).await.unwrap().unwrap());
    assert_eq!(reads.get(),2);
}

#[test]
fn stateless_sync_and_validation_logs_do_not_invalidate_auth_or_maintenance_queues() {
    let sql=include_str!("../../../postgres/184_scoped_notifications.sql");
    assert!(sql.contains("IF NEW.kind LIKE 'device.%' THEN"));
    let event=sql.split("FUNCTION factory_event_notify()").nth(1).unwrap().split("END $$;").next().unwrap();
    assert!(event.find("':auth'").unwrap()<event.find("pg_notify('factory_events',TG_TABLE_SCHEMA);").unwrap(),
        "Revocation invalidates credentials before waking readers");
    assert!(!sql.contains("NEW.kind='project.sync'"));
    assert!(!sql.contains("ARRAY['runtime','session','direct','draft','publication','snapshot','input-purge','release','statistics']"));
    assert!(sql.contains("OLD.state IS DISTINCT FROM NEW.state"));
    assert!(sql.contains("OLD.native_after IS DISTINCT FROM NEW.native_after"));
    let validation=sql.split("FUNCTION factory_background_validation()").nth(1).unwrap()
        .split("END $$;").next().unwrap();
    assert!(validation.contains("OLD.state,OLD.exit_code,OLD.engineer_command,OLD.repair_command"));
    assert!(!validation.contains("OLD.log_utf8"));
    assert!(!validation.contains("OLD.lease_until"));
    let queue=include_str!("../../../src/runner_queue.rs");
    assert!(!queue.contains("app.store.events_changed()"));
    assert!(queue.contains("background(&format!(\"queue:{kind}\"))"));
    assert!(queue.find("!identity.active(&store)").unwrap()<queue.find("ReadCause::Access").unwrap());
    assert!(queue.contains("*cached.lock().unwrap()=Some(value.clone())"));
}

#[test]
fn stateless_running_validation_output_is_not_a_sync_or_workflow_transition() {
    let source=include_str!("../../../src/store/project_checks.rs").replace("\r\n","\n");
    let update=source.split("pub(crate) fn update_project_check(").nth(1).unwrap()
        .split("fn renew_project_check(").next().unwrap();
    assert!(update.contains("if state==\"running\" {connection.observation_transaction()?}"));
    assert!(update.contains("if state!=\"running\" {\n            super::intent_state::integration_transition"));
    assert!(update.contains("if state!=\"running\" {self.wake_scheduler();}"));
    let projection=include_str!("../../../src/store/project_sync_storage.rs");
    let activity = projection.split_once("FROM project_local_targets").unwrap().1
        .split_once("wire::LocalTargetActivity").unwrap().0.split_whitespace().collect::<String>();
    assert!(activity.contains("WHEREdesktop_id=ANY($2::text[])"));
    assert!(activity.contains("JOINautomatic_runner_contactsrONr.runner_id=t.runner_idWHEREr.seen_ms>=$3)"));
    assert!(activity.contains("query_map(params![keys,db.connected_sync_desktops(),now.saturating_sub(factory_core::RUNNER_LEASE_MS)]"),
        "The third parameter must be the Runner lease cutoff, independent of desktop presence");
    assert!(!projection.contains("r.presence_online"),"A broken stream must not hide a live checkout");
}

#[test]
fn stateless_checkout_progress_and_unchanged_receipts_do_not_readmit_commands() {
    let source=include_str!("../../../src/store/sync_targets.rs");
    let report=source.split("pub(crate) fn report_runner_checkout(").nth(1).unwrap()
        .split("pub(crate) fn request_runner_checkout(").next().unwrap();
    assert!(!report.contains("wake_runner_on_commit"));
    let source=include_str!("../../../src/store/project_sync.rs");
    let report=source.split("pub(crate) fn sync_report(").nth(1).unwrap()
        .split("pub(crate) fn resolve_sync(").next().unwrap();
    assert!(report.contains("r.oid IS DISTINCT FROM excluded.oid OR r.seen_ms=0"));
    assert!(!report.contains("project_sync_storage::save"));
    assert!(report.contains("repair_request IS NOT NULL AND blocked_reason IS NOT NULL"));
    assert!(!report.contains("now.saturating_sub(RUNNER_LEASE_MS)"));
    assert!(report.contains("if !was_ready {"));
    let sql=include_str!("../../../postgres/185_sync_observation_scope.sql");
    assert!(sql.contains("(OLD.head,OLD.bootstrap_ms) IS NOT DISTINCT FROM (NEW.head,NEW.bootstrap_ms)"));
    assert!(sql.contains("factory_background_enqueue('desktop',NEW.project_id)"));
}

#[test]
fn stateless_worktree_batches_share_one_snapshot_policy_and_keep_single_request_compatibility() {
    let source=include_str!("../../../src/store/termination.rs");
    let check=source.split("pub fn worktree_cleanups_allowed(").nth(1).unwrap()
        .split("pub fn input_cleanup_allowed(").next().unwrap();
    assert!(check.contains("unnest($1::text[],$2::text[],$3::text[]) WITH ORDINALITY"));
    assert!(check.contains("ORDER BY candidate.position"));
    assert!(check.contains("candidates.len()>256"));
    assert!(check.contains("Lifecycle {wrong_project:"));
    assert!(source.contains("self.worktree_cleanups_allowed(runner,std::slice::from_ref(candidate))"));
    let runner=include_str!("../../../../factory-runner/src/worktree_cleanup.rs");
    assert!(runner.contains("for batch in candidates.chunks(256)"));
    assert!(runner.find("journal.claim(Some(worktree.candidate.stream)").unwrap()
        <runner.find("client.worktree_cleanup_allowed(args.id").unwrap(),
        "A batched discovery hint never replaces final authorization while owning the local stream claim");
}
