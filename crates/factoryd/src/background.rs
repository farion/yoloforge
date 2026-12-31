//! Trigger-backed PostgreSQL outboxes with LISTEN/NOTIFY wakeups. No idle poll.
use crate::{
    database::params,
    store::{Store, StoreError},
    ProjectId,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

pub const KINDS: [&str; 9] = [
    "orchestration",
    "scheduler",
    "supervisor",
    "statistics",
    "decisions",
    "tokens",
    "purges",
    "desktop",
    "capacity",
];

/// Only typed project identities and internal column names enter this predicate.
/// Cross-project capacity checks remain global; project jobs do not.
pub(crate) fn project_scope(project: Option<ProjectId>, column: &str) -> String {
    project.map_or_else(|| "TRUE".into(), |project| format!("{column}='{project}'"))
}

#[derive(Clone, Debug)]
pub struct Work {
    pub project: ProjectId,
    snapshot: String,
}

pub async fn wait_for_change(
    changed: impl std::future::Future<Output = ()>,
    deadline: Option<u64>,
) {
    if let Some(deadline) = deadline {
        tokio::select! {
            _=changed=>{},
            _=tokio::time::sleep(Duration::from_millis(deadline.saturating_sub(crate::unix_ms())))=>{},
        }
    } else {
        changed.await;
    }
}

impl Store {
    // Axum drains open responses before returning. Release idle subscriptions
    // at signal time, while writes and already dispatched work can still finish.
    pub fn shutdown_subscriptions(&self) {
        let wakeups = &self.0.work_wakeups;
        wakeups.shutdown.cancel();
        wakeups.background("auth").notify_waiters();
        wakeups.background("mcp-probe").notify_waiters();
        wakeups.interrupts.wake_all();
        self.signal_sync_event();
        self.wake_background_all();
    }

    pub fn wake_background_all(&self) {
        self.0.work_wakeups.background_all();
        self.0.work_wakeups.wake_all();
        self.scheduler_wakeup().notify_one();
        self.events_changed().notify_waiters();
    }

    fn ready_background(&self, kind: &str) -> Result<(Vec<Work>, Option<u64>), StoreError> {
        let db = self.0.background(kind)?;
        let now = crate::unix_ms();
        // A single statement supplies both the producer fence and the next
        // deadline. Due projects sort before every future project.
        let rows = db
            .prepare(
                "SELECT project_id,pg_current_snapshot()::text,min(ready_ms) FROM background_work
            WHERE kind=$1 GROUP BY project_id ORDER BY min(ready_ms),project_id LIMIT 32",
            )?
            .query_map([kind], |row| {
                Ok((
                    Work {
                        project: row
                            .get::<_, String>(0)?
                            .parse()
                            .map_err(|_| crate::database::Error::Conversion)?,
                        snapshot: row.get(1)?,
                    },
                    row.get::<_, u64>(2)?,
                ))
            })?
            .collect::<crate::database::Result<Vec<_>>>()?;
        Ok(due_work(rows, now))
    }

    pub async fn next_background(
        &self,
        kind: &'static str,
        stopping: &AtomicBool,
    ) -> Option<Vec<Work>> {
        assert!(KINDS.contains(&kind));
        let channel = self.0.work_wakeups.background(kind);
        loop {
            if stopping.load(Ordering::Acquire) {
                return None;
            }
            let changed = channel.notified();
            let store = self.clone();
            match tokio::task::spawn_blocking(move || store.ready_background(kind)).await {
                Ok(Ok((work, _))) if !work.is_empty() => return Some(work),
                Ok(Ok((_, deadline))) => {
                    wait_for_change(changed, deadline).await;
                }
                error => {
                    eprintln!(
                        "Background queue {kind} unavailable: {error:?}; reconnect retry follows"
                    );
                    tokio::select! {_=changed=>{},_=tokio::time::sleep(Duration::from_secs(1))=>{}}
                }
            }
        }
    }

    pub fn finish_background(
        &self,
        kind: &str,
        work: &[Work],
        retry: bool,
    ) -> Result<(), StoreError> {
        let mut db = self.0.background(kind)?;
        let tx = db.transaction()?;
        let now = crate::unix_ms();
        for item in work {
            // A sequence high-water mark could swallow an older transaction
            // that committed late. The top-level xid is safe across savepoints.
            if tx.execute(
                "DELETE FROM background_work WHERE kind=$1 AND project_id=$2
                AND pg_visible_in_snapshot(producer,$3::text::pg_snapshot)",
                params![kind, item.project.to_string(), item.snapshot],
            )? == 0
            {
                continue;
            }
            let deadline = next_deadline(retry, now, || {
                Ok(match kind {
                    "orchestration"=>tx.query_row("SELECT min(due) FROM (
                        SELECT lease_until::bigint AS due FROM project_releases WHERE project_id=$1 AND active<>0
                        UNION ALL SELECT d.next_ms FROM delivery_retries d JOIN tickets t ON t.id=d.ticket_id
                            WHERE t.project_id=$1 AND d.step='main-confirmation' AND d.next_ms>$2
                        UNION ALL SELECT greatest(retry_after_ms,processing_until_ms)::bigint FROM project_integrations
                            WHERE project_id=$1 AND (status IN ('queued','proposed')
                                OR (status='conflict' AND merger_command IS NULL))
                                AND greatest(retry_after_ms,processing_until_ms)>$2
                        UNION ALL SELECT v.lease_until+1 FROM project_validation_runs v
                            JOIN project_integrations i ON i.sequence=v.integration
                            WHERE i.project_id=$1 AND v.state='running'
                         UNION ALL SELECT q.requested_ms FROM project_engineer_requests q
                             WHERE q.project_id=$1 AND q.command_id IS NULL AND q.requested_ms>$2
                         ) deadlines",params![item.project.to_string(),now],|r|r.get::<_,Option<u64>>(0))?,
                    "supervisor"=>tx.query_row("SELECT min(next_ms::bigint) FROM supervisor_policies
                        WHERE project_id=$1 AND enabled AND remaining_evaluations>0 AND next_ms>$2",
                        params![item.project.to_string(),now],|r|r.get::<_,Option<u64>>(0))?,
                    "scheduler"=>tx.query_row("SELECT min(due) FROM (
                         SELECT q.retry_after_ms AS due FROM direct_queue_retries q
                            JOIN directs d ON d.current_command_id=q.command_id
                            WHERE d.project_id=$1 AND q.retry_after_ms>$2
                         UNION ALL SELECT t.repair_retry_ms FROM active_runner_checkouts t
                             WHERE t.project_id=$1 AND t.repair_required
                               AND NOT EXISTS(SELECT 1 FROM runner_checkout_repair_commands repair
                                 JOIN commands c ON c.id=repair.command_id
                                 WHERE repair.project_id=t.project_id AND repair.runner_id=t.runner_id
                                   AND c.state IN ('pending','accepted'))
                        UNION ALL SELECT e.created_unix_ms+120000 FROM questions q
                            JOIN events e ON e.kind='question.created' AND e.aggregate_id=q.id
                            JOIN commands c ON c.id=q.command_id JOIN streams s ON s.id=c.stream_id
                            WHERE s.project_id=$1 AND q.state='pending'
                              AND q.orchestration_note=$3 AND e.created_unix_ms+120000>$2
                        UNION ALL SELECT d.next_ms FROM delivery_retries d JOIN tickets t ON t.id=d.ticket_id
                            WHERE t.project_id=$1 AND d.step<>'main-confirmation' AND d.next_ms>$2
                        UNION ALL SELECT t.updated_ms+60000 FROM tickets t JOIN commands c ON c.id=t.execution_command
                            JOIN live_automatic_runners r ON r.runner_id=c.runner_id
                            WHERE t.project_id=$1 AND t.status='recovery_queued' AND c.kind='prepare_workspace'
                              AND c.state='failed' AND t.updated_ms+60000>$2 AND r.seen_ms+$4>=$2
                        UNION ALL SELECT r.seen_ms+$4+1 FROM live_automatic_runners r
                            WHERE r.seen_ms+$4+1>$2 AND (
                                EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                                    LEFT JOIN command_agents a ON a.command_id=c.id
                                    WHERE c.runner_id=r.runner_id AND s.project_id=$1
                                      AND (c.state='pending' OR (c.state='accepted' AND a.read_only
                                        AND NOT a.discussion AND NOT a.manual_turn AND a.review_of IS NULL
                                        AND a.role IN ('orchestrator','orchestrator-question','orchestrator-memory','supervisor','memorizer'))))
                                OR EXISTS(SELECT 1 FROM tickets t JOIN active_projects p ON p.id=t.project_id
                                    WHERE t.project_id=$1 AND NOT p.paused AND NOT t.draft
                                        AND factory_intent_lifecycle(t.status) IN ('backlog','ready')))
                        ) deadlines",params![item.project.to_string(),now,crate::QUESTION_AUTOMATION_PENDING,factory_core::RUNNER_LEASE_MS],|r|r.get::<_,Option<u64>>(0))?,
                    "purges"=>tx.query_row(PURGE_DEADLINE,params![item.project.to_string(),now],|r|r.get::<_,Option<u64>>(0))?,
                    "statistics"=> {
                        let pending:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM statistics_work)
                            OR EXISTS(SELECT 1 FROM statistics_projection WHERE NOT backfill_complete)
                            OR EXISTS(SELECT 1 FROM statistics_native_events e,statistics_projection p WHERE e.id>p.native_after)
                            OR EXISTS(SELECT 1 FROM statistics_native_replay)
                            OR EXISTS(SELECT 1 FROM statistics_notifications)
                            OR EXISTS(SELECT 1 FROM statistics_file_work)
                            OR EXISTS(SELECT 1 FROM factory_event_feed e,statistics_event_cursor c WHERE e.sequence>c.sequence
                                AND e.kind IN ('command.created','command.updated','validation.pending','validation.approved',
                                    'validation.rework_queued','validation.retry_queued'))",[],|r|r.get(0))?;
                        pending.then_some(0)
                    },
                    "decisions"=>tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_decision_work)",[],|r|r.get::<_,bool>(0))?.then_some(0),
                    "tokens"=>tx.query_row("SELECT EXISTS(SELECT 1 FROM token_projection_work w
                        JOIN commands c ON c.id=w.command_id JOIN streams s ON s.id=c.stream_id WHERE s.project_id=$1)",
                        [item.project.to_string()],|r|r.get::<_,bool>(0))?.then_some(0),
                    "desktop"=>tx.query_row("SELECT min(r.seen_ms+$3+1) FROM live_automatic_runners r
                        WHERE r.seen_ms+$3+1>$2 AND EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id
                            LEFT JOIN command_progress progress ON progress.command_id=c.id
                            WHERE c.runner_id=r.runner_id AND s.project_id=$1
                              AND (c.state='pending' OR (c.state='accepted' AND progress.phase IN ('starting','running','finalizing','waiting_input')))
                              AND NOT EXISTS(SELECT 1 FROM controls control WHERE control.stream_id=c.stream_id AND control.state<>'released'))",
                        params![item.project.to_string(),now,factory_core::RUNNER_LEASE_MS],|r|r.get::<_,Option<u64>>(0))?,
                    _=>None,
                })
            })?;
            if let Some(deadline) = deadline {
                tx.query_row(
                    "SELECT factory_background_enqueue($1,$2,$3)",
                    params![kind, item.project.to_string(), deadline],
                    |_| Ok(()),
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn process_background(&self, kind: &str, work: &[Work]) -> Result<(), StoreError> {
        match kind {
            "capacity" => self.refresh_capacity_projects(
                &work.iter().map(|item| item.project).collect::<Vec<_>>(),
            )?,
            "orchestration" => {
                let mut errors = Vec::new();
                for item in work {
                    let failures = crate::orchestration::run(|stage| match stage {
                        crate::orchestration::Stage::Releases => {
                            self.expire_project_releases(item.project)
                        }
                        crate::orchestration::Stage::Integrations => {
                            self.integration_project_tick(item.project)
                        }
                        crate::orchestration::Stage::MainDelivery => Ok(()),
                        crate::orchestration::Stage::Merger => {
                            self.merger_project_tick(item.project)
                        }
                        crate::orchestration::Stage::Supervisor
                        | crate::orchestration::Stage::Scheduler => Ok(()),
                    });
                    errors.extend(failures);
                }
                if !errors.is_empty() {
                    return Err(StoreError::ValueInput(errors.join("; ")));
                }
            }
            "scheduler" => {
                for item in work {
                    self.reconcile_project_runner(item.project)?;
                    self.scheduler_project_tick(item.project)?;
                }
            }
            "supervisor" => {
                for item in work {
                    self.supervisor_project_tick(crate::unix_ms(), item.project)?;
                }
            }
            "statistics" => {
                self.refresh_statistics_step()?;
                self.publish_statistics_updates()?;
            }
            "decisions" => {
                self.refresh_direct_decisions()?;
            }
            "tokens" => {
                for item in work {
                    self.refresh_token_totals(item.project)?;
                }
            }
            "purges" => {
                for item in work {
                    self.advance_project_input_purges(item.project)?;
                }
            }
            _ => return Err(StoreError::Invalid("Unsupported background consumer")),
        }
        Ok(())
    }
}

fn next_deadline(
    retry: bool,
    now: u64,
    pending: impl FnOnce() -> Result<Option<u64>, StoreError>,
) -> Result<Option<u64>, StoreError> {
    if retry {
        Ok(Some(now + 1000))
    } else {
        pending()
    }
}

fn due_work(rows: Vec<(Work, u64)>, now: u64) -> (Vec<Work>, Option<u64>) {
    let mut due = Vec::new();
    for (item, at) in rows {
        if at > now {
            return (due, Some(at));
        }
        due.push(item);
    }
    (due, None)
}

#[cfg(test)]
#[path = "../tests/unit/background/tests.rs"]
mod tests;

// Keep global projection cursors single-consumer. Project workflows can make
// progress independently and one failure only retains that project's input.
pub(crate) fn parallelism(kind: &str) -> usize {
    match kind {
        "scheduler" | "orchestration" | "supervisor" => 2,
        _ => 1,
    }
}

fn work_groups(kind: &str, work: Vec<Work>) -> Vec<Vec<Work>> {
    match kind {
        "scheduler" | "orchestration" | "supervisor" | "purges" | "tokens" => {
            work.into_iter().map(|item| vec![item]).collect()
        }
        _ => vec![work],
    }
}

pub async fn run(store: Store, kind: &'static str, stopping: Arc<AtomicBool>) {
    use futures_util::{stream, StreamExt};
    while let Some(work) = store.next_background(kind, &stopping).await {
        let groups = work_groups(kind, work);
        stream::iter(groups)
            .for_each_concurrent(parallelism(kind), |work| {
                let store = store.clone();
                async move { process_group(store, kind, work).await }
            })
            .await;
    }
}

async fn process_group(store: Store, kind: &'static str, work: Vec<Work>) {
    let result = tokio::task::spawn_blocking(move || {
        let result = store.process_background(kind, &work);
        if let Err(error) = &result {
            eprintln!("Background work {kind} failed: {error:?}; retained for automatic retry");
        }
        store.finish_background(kind, &work, result.is_err())
    })
    .await;
    match result {
        Ok(Ok(())) => {}
        failure => {
            eprintln!("Background worker {kind} failed: {failure:?}; durable outbox retained");
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

pub(crate) const PURGE_DEADLINE:&str = "SELECT min(due) FROM (
                        SELECT 0::bigint AS due FROM input_purges p JOIN tickets t ON t.id=p.ticket_id
                            WHERE t.project_id=$1 AND p.complete=0 AND p.prepared=0 AND p.checked_ms=0
                        UNION ALL SELECT $2::bigint FROM input_purges p JOIN tickets t ON t.id=p.ticket_id
                            WHERE t.project_id=$1 AND p.complete=0 AND p.prepared=1
                            AND NOT EXISTS(SELECT 1 FROM input_purge_jobs j WHERE j.ticket_id=p.ticket_id AND j.complete=0)
                        ) deadlines";
