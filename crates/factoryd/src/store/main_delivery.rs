//! Compatibility endpoints for retired checkout-completion jobs.
//! Factory integration is authoritative; personal checkouts cannot gate it.
use super::*;
use factory_protocol::project_sync as wire;

const WORK: &str = "SELECT d.request_id,d.project_id,d.integration_sequence,d.runner_id,
    d.path,d.branch,d.target_revision,d.required_oid,s.head,d.lease_token
    FROM integration_main_deliveries d
    JOIN project_main_targets t ON t.project_id=d.project_id AND t.revision=d.target_revision
        AND t.runner_id=d.runner_id AND t.path=d.path AND t.branch=d.branch
    JOIN active_projects p ON p.id=d.project_id AND p.base_branch=d.branch
    JOIN project_integrations i ON i.sequence=d.integration_sequence AND i.project_id=d.project_id
        AND i.status='integrated' AND i.result_oid=d.required_oid
    JOIN project_sync s ON s.project_id=d.project_id
    WHERE d.runner_id=$1 AND NOT p.paused AND s.head IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=d.project_id)";

fn delivery_state(success: bool, waiting: bool) -> &'static str {
    if success {
        "confirmed"
    } else if waiting {
        "pending"
    } else {
        "blocked"
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/main_delivery/support/CONFIRMED_SQL.rs"
));

fn decode(row: &pg::Row) -> pg::Result<wire::MainDelivery> {
    let id = |index| {
        row.get::<_, String>(index)?
            .parse()
            .map_err(|_| pg::Error::Conversion)
    };
    Ok(wire::MainDelivery {
        request: id(0)?,
        project: row
            .get::<_, String>(1)?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        integration: row.get(2)?,
        target: wire::MainTarget {
            runner: row
                .get::<_, String>(3)?
                .parse()
                .map_err(|_| pg::Error::Conversion)?,
            path: row.get(4)?,
            branch: row.get(5)?,
            revision: row.get(6)?,
        },
        required: row.get(7)?,
        factory_head: row.get(8)?,
        lease: row
            .get::<_, Option<String>>(9)?
            .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
    })
}

#[cfg(test)]
#[path = "../../tests/unit/store/main_delivery/tests.rs"]
mod tests;

fn work(db: &Connection, runner: RunnerId, request: RequestId) -> Result<wire::MainDelivery> {
    db.query_row(
        &format!("{WORK} AND d.request_id=$2"),
        params![runner.to_string(), request.to_string()],
        decode,
    )
    .optional()?
    .ok_or(StoreError::WorkConflict)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/main_delivery/support/blocker.rs"
));

impl Store {
    pub(crate) fn main_target(&self, project: ProjectId) -> Result<Option<wire::MainTarget>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        db.query_row(
            "SELECT runner_id,path,branch,revision FROM project_main_targets WHERE project_id=$1",
            [project.to_string()],
            |r| {
                Ok(wire::MainTarget {
                    runner: r
                        .get::<_, String>(0)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    path: r.get(1)?,
                    branch: r.get(2)?,
                    revision: r.get(3)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub(crate) fn set_main_target(
        &self,
        project: ProjectId,
        input: wire::SetMainTarget,
    ) -> Result<()> {
        if input.runner == super::factory_merger::actor()
            || !super::work::absolute_runner_path(&input.path)
            || input.path.len() > 4096
            || input.path.chars().any(char::is_control)
        {
            return Err(StoreError::Invalid(
                "Absoluten Checkout-Pfad und normalen, registrierten Ziel-Runner wählen",
            ));
        }
        self.mutate(input.request_id,&format!("project.main-target/{project}"),&input,|db| {
            let project_branch:String=db.query_row("SELECT base_branch FROM active_projects WHERE id=$1",
                [project.to_string()],|r|r.get(0)).optional()?.ok_or(StoreError::NotFound)?;
            let allowed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM runner_identities r
                WHERE r.id=$1 AND NOT r.removed AND EXISTS(SELECT 1 FROM devices d
                    WHERE d.runner_id=r.id AND d.role='runner' AND d.revoked=0))",
                [input.runner.to_string()],|r|r.get(0))?;
            if !allowed {
                return Err(StoreError::Invalid("Einen bestehenden, nicht entfernten Runner mit gültigem Zugang auswählen"));
            }
            let previous=db.query_row("SELECT revision,runner_id,path,branch FROM project_main_targets WHERE project_id=$1",
                [project.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,
                    r.get::<_,String>(2)?,r.get::<_,String>(3)?))).optional()?;
            let revision=previous.as_ref().map_or(0,|previous|previous.0);
            if revision!=input.expected_revision {return Err(StoreError::WorkConflict);}
            if previous.as_ref().is_some_and(|(_,runner,path,branch)|
                runner==&input.runner.to_string() && path==&input.path && branch==&project_branch) {
                return Ok(());
            }
            if db.query_row("SELECT EXISTS(SELECT 1 FROM integration_main_deliveries
                WHERE project_id=$1 AND lease_until_ms>$2)",params![project.to_string(),crate::unix_ms()],
                |r|r.get::<_,bool>(0))? {
                return Err(StoreError::Invalid("Laufende Ziel-main-Übernahme zuerst abschließen lassen; danach das Ziel erneut speichern"));
            }
            db.execute("INSERT INTO project_main_targets(project_id,runner_id,path,branch,revision) VALUES($1,$2,$3,$4,$5)
                ON CONFLICT(project_id) DO UPDATE SET runner_id=excluded.runner_id,path=excluded.path,
                    branch=excluded.branch,revision=excluded.revision",
                params![project.to_string(),input.runner.to_string(),input.path,project_branch,
                    revision.checked_add(1).ok_or(StoreError::Internal)?])?;
            db.execute("INSERT INTO project_sync(project_id,head,revision,bootstrap_ms) VALUES($1,NULL,0,0)
                ON CONFLICT(project_id) DO NOTHING",[project.to_string()])?;
            // Personal checkout settings do not change Factory integration or
            // the completion state of any Intent.
            super::sync_targets::changed(db,project)?;
            Ok(())
        })?;
        self.wake_scheduler();
        Ok(())
    }

    pub fn main_delivery_tick(&self) -> Result<()> {
        // Kept for older callers. Factory completion no longer creates Runner
        // jobs that write into personal checkouts.
        Ok(())
    }

    pub(crate) fn next_main_delivery(_runner: RunnerId) -> Result<Option<wire::MainDelivery>> {
        // Return no work even to an old Runner: local copies are synchronized
        // through their own protocol, never as an Intent completion condition.
        Ok(None)
    }

    pub(crate) fn finish_main_delivery(
        &self,
        runner: RunnerId,
        request: RequestId,
        input: wire::MainDeliveryReceipt,
    ) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let job = work(&db, runner, request)?;
        if input.lease.is_none()
            || input.lease != job.lease
            || input.path != job.target.path
            || input.branch != job.target.branch
            || input.required != job.required
            || input.target_revision != job.target.revision
            || input.head.as_deref().is_some_and(|oid| !valid_git_oid(oid))
            || input
                .error
                .as_ref()
                .is_some_and(|e| e.len() > 2048 || e.trim().is_empty())
        {
            return Err(StoreError::WorkConflict);
        }
        if input.wait.is_some() && (input.clean || input.checked_out || input.error.is_none()) {
            return Err(StoreError::Invalid(
                "Eine automatische Wartephase ist keine Abschlussbestätigung",
            ));
        }
        let (state,blocker,head,factory):(String,Option<String>,Option<String>,Option<String>)=db.query_row(
            "SELECT state,blocker,main_oid,factory_oid FROM integration_main_deliveries WHERE request_id=$1",
            [request.to_string()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        if state == "confirmed" {
            if input.head != head
                || Some(&input.factory_head) != factory.as_ref()
                || !input.clean
                || !input.checked_out
                || input.error.is_some()
            {
                return Err(StoreError::WorkConflict);
            }
            return Ok(());
        }
        if input.factory_head != job.factory_head {
            db.execute(
                "UPDATE integration_main_deliveries SET lease_until_ms=0,retry_after_ms=0
                WHERE request_id=$1",
                [request.to_string()],
            )?;
            db.commit()?;
            self.wake_scheduler();
            return Err(StoreError::WorkConflict);
        }
        let success = job.accepts(runner, &input);
        if !success && input.error.is_none() {
            return Err(StoreError::Invalid("Bestätigung erfordert sauberen, ausgecheckten Zielbranch mit dem aktuellen Factory-Commit"));
        }
        let next = delivery_state(success, input.wait.is_some());
        db.execute(
            "UPDATE integration_main_deliveries SET state=$1,blocker=$2,main_oid=$3,factory_oid=$4,
            observed_ms=$5,retry_after_ms=$6,lease_until_ms=0 WHERE request_id=$7",
            params![
                next,
                input.error,
                input.head,
                input.factory_head,
                crate::unix_ms(),
                crate::unix_ms().saturating_add(10_000),
                request.to_string()
            ],
        )?;
        super::intent_state::integration_transition(&db, job.project, job.integration)?;
        if state != next || blocker != input.error {
            if input.wait.is_none() {
                super::git_journal::milestone(
                    &db,
                    job.project,
                    job.integration,
                    if success {
                        wire::MergerIntegrationStep::TargetConfirmed
                    } else {
                        wire::MergerIntegrationStep::TargetBlocked
                    },
                    if success {
                        input.head.as_deref().ok_or(StoreError::Internal)?
                    } else {
                        &job.required
                    },
                    Some((&job.target.branch, &job.target.path)),
                    input.error.as_deref(),
                )?;
            }
            super::sync_targets::changed(&db, job.project)?;
        }
        db.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    pub(crate) fn offer_main_delivery(
        _runner: RunnerId,
        _request: RequestId,
        _lease: RequestId,
        _oid: &str,
    ) -> Result<wire::Integration> {
        // An old in-flight job must not implicitly submit personal commits.
        Err(StoreError::Invalid(
            "Lokale Änderungen nur über Einreichen zur Factory übertragen",
        ))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/main_delivery/database_tests.rs"]
mod database_tests;
