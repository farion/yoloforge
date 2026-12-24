//! Trigger-backed PostgreSQL outboxes with LISTEN/NOTIFY wakeups. No idle poll.
use crate::{store::{Store,StoreError},database::params,ProjectId};
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
use std::time::Duration;

pub const KINDS:[&str;6]=["orchestration","statistics","decisions","tokens","purges","desktop"];

/// Only typed project identities and internal column names enter this predicate.
/// Cross-project capacity checks remain global; project jobs do not.
pub(crate) fn project_scope(project:Option<ProjectId>,column:&str)->String {
    project.map_or_else(||"TRUE".into(),|project|format!("{column}='{project}'"))
}

#[derive(Clone,Debug)]
pub struct Work {
    pub project:ProjectId,
    revision:u64,
}

pub async fn wait_for_change(changed:impl std::future::Future<Output=()>,deadline:Option<u64>) {
    if let Some(deadline)=deadline {
        tokio::select! {
            _=changed=>{},
            _=tokio::time::sleep(Duration::from_millis(deadline.saturating_sub(crate::unix_ms())))=>{},
        }
    } else {changed.await;}
}

impl Store {
    pub fn wake_background_all(&self) {
        self.0.work_wakeups.background_all();
        self.scheduler_wakeup().notify_one();
        self.events_changed().notify_waiters();
    }

    fn ready_background(&self,kind:&str)->Result<(Vec<Work>,Option<u64>),StoreError> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let now=crate::unix_ms();
        let work=db.prepare("SELECT project_id,revision FROM background_work
            WHERE kind=$1 AND ready_ms<=$2 ORDER BY ready_ms,project_id LIMIT 32")?
            .query_map(params![kind,now],|row|Ok(Work {
                project:row.get::<_,String>(0)?.parse().map_err(|_|crate::database::Error::Conversion)?,
                revision:row.get(1)?,
            }))?.collect::<crate::database::Result<Vec<_>>>()?;
        let deadline=if work.is_empty() {
            db.query_row("SELECT min(ready_ms) FROM background_work WHERE kind=$1",[kind],|r|r.get(0))?
        } else {None};
        Ok((work,deadline))
    }

    pub async fn next_background(&self,kind:&'static str,stopping:&AtomicBool)->Option<Vec<Work>> {
        assert!(KINDS.contains(&kind));
        let channel=self.0.work_wakeups.background(kind);
        loop {
            if stopping.load(Ordering::Acquire) {return None;}
            let changed=channel.notified();
            let store=self.clone();
            match tokio::task::spawn_blocking(move ||store.ready_background(kind)).await {
                Ok(Ok((work,_))) if !work.is_empty()=>return Some(work),
                Ok(Ok((_,deadline)))=>{
                    wait_for_change(changed,deadline).await;
                },
                error=>{
                    eprintln!("Background queue {kind} unavailable: {error:?}; reconnect retry follows");
                    tokio::select! {_=changed=>{},_=tokio::time::sleep(Duration::from_secs(1))=>{}}
                },
            }
        }
    }

    pub fn finish_background(&self,kind:&str,work:&[Work],retry:bool)->Result<(),StoreError> {
        let mut db=self.0.get().map_err(|_|StoreError::Internal)?;
        let tx=db.transaction()?;
        let now=crate::unix_ms();
        for item in work {
            // A trigger arriving during processing changes the revision, so its
            // work cannot be acknowledged by this older observation.
            if tx.execute("DELETE FROM background_work WHERE kind=$1 AND project_id=$2 AND revision=$3",
                params![kind,item.project.to_string(),item.revision])?==0 {continue;}
            let deadline=if retry {Some(now+1000)} else {
                match kind {
                    "orchestration"=>tx.query_row("SELECT min(due) FROM (
                        SELECT lease_until::bigint AS due FROM project_releases WHERE project_id=$1 AND active<>0
                        UNION ALL SELECT greatest(retry_after_ms,processing_until_ms)::bigint FROM project_integrations
                            WHERE project_id=$1 AND status IN ('queued','proposed') AND greatest(retry_after_ms,processing_until_ms)>$2
                        UNION ALL SELECT next_ms::bigint FROM supervisor_policies
                            WHERE project_id=$1 AND enabled AND remaining_evaluations>0 AND next_ms>$2
                        UNION ALL SELECT v.lease_until FROM project_validation_runs v
                            JOIN project_integrations i ON i.sequence=v.integration
                            WHERE i.project_id=$1 AND v.state='running'
                        UNION ALL SELECT q.requested_ms FROM project_engineer_requests q
                            WHERE q.project_id=$1 AND q.command_id IS NULL AND q.requested_ms>$2
                        UNION ALL SELECT e.created_unix_ms+120000 FROM questions q
                            JOIN events e ON e.kind='question.created' AND e.aggregate_id=q.id
                            JOIN commands c ON c.id=q.command_id JOIN streams s ON s.id=c.stream_id
                            WHERE s.project_id=$1 AND q.state='pending'
                              AND q.orchestration_note=$3 AND e.created_unix_ms+120000>$2
                        UNION ALL SELECT d.next_ms FROM delivery_retries d JOIN tickets t ON t.id=d.ticket_id
                            WHERE t.project_id=$1 AND d.next_ms>$2
                        UNION ALL SELECT t.updated_ms+60000 FROM tickets t JOIN commands c ON c.id=t.execution_command
                            JOIN live_automatic_runners r ON r.runner_id=c.runner_id
                            WHERE t.project_id=$1 AND t.status='recovery_queued' AND c.kind='prepare_workspace'
                              AND c.state='failed' AND t.updated_ms+60000>$2 AND r.seen_ms+30000>=$2
                        UNION ALL SELECT r.seen_ms+30001 FROM live_automatic_runners r
                            WHERE r.seen_ms+30001>$2 AND (
                                EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                                    LEFT JOIN command_agents a ON a.command_id=c.id
                                    WHERE c.runner_id=r.runner_id AND s.project_id=$1
                                      AND (c.state='pending' OR (c.state='accepted' AND a.read_only
                                        AND NOT a.discussion AND NOT a.manual_turn AND a.review_of IS NULL
                                        AND a.role IN ('orchestrator','orchestrator-question','orchestrator-memory','supervisor','memorizer'))))
                                OR EXISTS(SELECT 1 FROM tickets t JOIN active_projects p ON p.id=t.project_id
                                    WHERE t.project_id=$1 AND NOT p.paused AND NOT t.draft
                                        AND factory_intent_lifecycle(t.status) IN ('backlog','ready')))
                        ) deadlines",params![item.project.to_string(),now,crate::QUESTION_AUTOMATION_PENDING],|r|r.get::<_,Option<u64>>(0))?,
                    "purges"=>tx.query_row("SELECT min(due) FROM (
                        SELECT p.checked_ms+60000 AS due FROM input_purges p JOIN tickets t ON t.id=p.ticket_id
                            WHERE t.project_id=$1 AND p.complete=0 AND p.prepared=0
                        UNION ALL SELECT $2::bigint FROM input_purges p JOIN tickets t ON t.id=p.ticket_id
                            WHERE t.project_id=$1 AND p.complete=0 AND p.prepared=1
                            AND NOT EXISTS(SELECT 1 FROM input_purge_jobs j WHERE j.ticket_id=p.ticket_id AND j.complete=0)
                        ) deadlines",params![item.project.to_string(),now+1000],|r|r.get::<_,Option<u64>>(0))?,
                    "statistics"=> {
                        let pending:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM statistics_work)
                            OR EXISTS(SELECT 1 FROM statistics_projection WHERE NOT backfill_complete)
                            OR EXISTS(SELECT 1 FROM statistics_native_events e,statistics_projection p WHERE e.id>p.native_after)
                            OR EXISTS(SELECT 1 FROM statistics_native_replay)
                            OR EXISTS(SELECT 1 FROM statistics_notifications)
                            OR EXISTS(SELECT 1 FROM statistics_file_work)
                            OR EXISTS(SELECT 1 FROM events e,statistics_event_cursor c WHERE e.sequence>c.sequence
                                AND e.kind IN ('command.created','command.updated','validation.pending','validation.approved',
                                    'validation.rework_queued','validation.retry_queued'))",[],|r|r.get(0))?;
                        pending.then_some(0)
                    },
                    "decisions"=>tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_decision_work)",[],|r|r.get::<_,bool>(0))?.then_some(0),
                    "tokens"=>tx.query_row("SELECT EXISTS(SELECT 1 FROM token_projection_work)",[],|r|r.get::<_,bool>(0))?.then_some(0),
                    "desktop"=>tx.query_row("SELECT min(r.seen_ms+30001) FROM live_automatic_runners r
                        WHERE r.seen_ms+30001>$2 AND EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                            LEFT JOIN command_progress progress ON progress.command_id=c.id
                            WHERE c.runner_id=r.runner_id AND s.project_id=$1
                              AND (c.state='pending' OR (c.state='accepted' AND progress.phase IN ('starting','running','finalizing','waiting_input')))
                              AND NOT EXISTS(SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id AND control.state<>'released'))",
                        params![item.project.to_string(),now],|r|r.get::<_,Option<u64>>(0))?,
                    _=>None,
                }
            };
            if let Some(deadline)=deadline {
                tx.query_row("SELECT factory_background_enqueue($1,$2,$3)",
                    params![kind,item.project.to_string(),deadline],|_|Ok(()))?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn process_background(&self,kind:&str,work:&[Work])->Result<(),StoreError> {
        match kind {
            "orchestration"=> {
                let mut errors=Vec::new();
                for item in work {
                    let failures=crate::orchestration::run(|stage|match stage {
                        crate::orchestration::Stage::Releases=>self.expire_project_releases(item.project),
                        crate::orchestration::Stage::Integrations=>self.integration_project_tick(item.project),
                        crate::orchestration::Stage::MainDelivery=>Ok(()),
                        crate::orchestration::Stage::Merger=>self.merger_project_tick(item.project),
                        crate::orchestration::Stage::Supervisor=>self.supervisor_project_tick(crate::unix_ms(),item.project),
                        crate::orchestration::Stage::Scheduler=>self.scheduler_project_tick(item.project),
                    });
                    errors.extend(failures);
                }
                if !errors.is_empty() {return Err(StoreError::ValueInput(errors.join("; ")));}
            },
            "statistics"=>{self.refresh_statistics_step()?;self.publish_statistics_updates()?;},
            "decisions"=>{self.refresh_direct_decisions()?;},
            "tokens"=>{self.refresh_token_totals()?;},
            "purges"=>{for item in work {self.advance_project_input_purges(item.project)?;}},
            _=>return Err(StoreError::Invalid("Unsupported background consumer")),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Notify;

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
        let source=include_str!("background.rs").split("#[cfg(test)]").next().unwrap();
        assert!(source.contains("project_id=$2 AND revision=$3"));
        let migration=include_str!("../postgres/175_background_work.sql");
        assert!(migration.contains("revision=excluded.revision"));
        assert!(migration.contains("LEAST(background_work.ready_ms,excluded.ready_ms)"));
        assert!(!migration.contains("AFTER DELETE ON background_work"));
        assert!(migration.contains("pg_notify('factory_background'"));
        let listener=include_str!("database/background_notifications.rs");
        assert!(listener.find("LISTEN factory_background").unwrap()<listener.find("if bootstrap").unwrap());
        assert!(listener.contains("wakeups.background_all()"));
    }

    #[test]
    fn stateless_background_projection_outputs_do_not_feed_workflow_inputs() {
        let migration=include_str!("../postgres/175_background_work.sql");
        let event=migration.split("CREATE FUNCTION factory_background_event").nth(1).unwrap();
        assert!(event.find("'statistics.updated','desktop.aggregates'").unwrap()
            <event.find("factory_background_project(project)").unwrap());
        assert!(migration.contains("OLD IS NOT DISTINCT FROM NEW"));
        for table in ["statistics_work","direct_decision_work","token_projection_work","statistics_native_sessions"] {
            assert!(migration.contains(&format!("ON {table}\n")));
        }
        let archive=include_str!("store/archive.rs");
        assert!(archive.contains("if content_changed {\n            super::conversation_order::publications"));
    }

    #[test]
    fn stateless_background_migration_separates_durable_and_runtime_relations() {
        let migration=include_str!("../postgres/175_background_work.sql");
        let runtime=include_str!("../postgres/runtime.sql");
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
        let ingress=include_str!("store/structured_storage.rs");
        assert!(ingress.contains("history_kind,has_attachment,project_id,command_id)"));
    }

    #[test]
    fn stateless_summary_only_statistics_have_a_changed_source_event_and_busy_publication_retries() {
        let native=include_str!("store/statistics_native.rs").split("#[cfg(test)]").next().unwrap();
        assert!(native.contains("if summaries_changed {"));
        assert!(native.contains("if updated>0 {"));
        let statistics=include_str!("store/statistics.rs").split("pub fn publish_statistics_updates").nth(1).unwrap()
            .split("pub fn statistics(").next().unwrap();
        assert!(statistics.contains("else {return Err(StoreError::WorkConflict);}"),
            "A busy writer must retain a retry deadline, never spin an immediate empty projection");
    }
}

pub async fn run(store:Store,kind:&'static str,stopping:Arc<AtomicBool>) {
    while let Some(work)=store.next_background(kind,&stopping).await {
        let store=store.clone();
        let result=tokio::task::spawn_blocking(move || {
            let result=store.process_background(kind,&work);
            if let Err(error)=&result {eprintln!("Background work {kind} failed: {error:?}; retained for automatic retry");}
            store.finish_background(kind,&work,result.is_err())
        }).await;
        match result {
            Ok(Ok(()))=>{},
            failure=>{
                eprintln!("Background worker {kind} failed: {failure:?}; durable outbox retained");
                tokio::time::sleep(Duration::from_secs(1)).await;
            },
        }
    }
}
