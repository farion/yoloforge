//! GUI-owned checkouts. Paths are metadata; the server never accesses them.
use super::*;
use factory_protocol::project_sync as wire;

pub(super) fn observe_merger_worker(
    db: &Transaction<'_>,
    runner: RunnerId,
    ready: bool,
) -> Result<()> {
    if ready {
        db.execute(
            "INSERT INTO factory_merger_workers(runner_id) VALUES($1)
            ON CONFLICT(runner_id) DO NOTHING",
            [runner.to_string()],
        )?;
    } else {
        db.execute(
            "DELETE FROM factory_merger_workers WHERE runner_id=$1",
            [runner.to_string()],
        )?;
    }
    Ok(())
}

pub(super) fn changed(db: &Transaction<'_>, project: ProjectId) -> Result<()> {
    publish_revision(db, project, "project.sync")
}

/// Execution metadata only invalidates a sync view when that execution can
/// actually delay a pending sync submission.
pub(super) fn delay_changed(
    db: &Transaction<'_>,
    project: ProjectId,
    command: CommandId,
    metadata_changed: bool,
) -> Result<()> {
    if !metadata_changed {
        return Ok(());
    }
    let dependent = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_integrations i
        WHERE i.project_id=$1 AND i.status<>'integrated' AND i.source NOT LIKE 'intent/%'
          AND (i.merger_command=$2 OR i.merger_prepare=$2
            OR (i.status='conflict' AND i.merger_command IS NULL
              AND EXISTS(SELECT 1 FROM project_sync s WHERE s.project_id=i.project_id AND s.head=i.base_oid)
              AND EXISTS(SELECT 1 FROM project_mergers m
                JOIN commands c ON c.id=m.command_id
                WHERE m.project_id=i.project_id AND m.command_id=$2
                  AND c.state IN ('pending','accepted')))))",
        params![project.to_string(), command.to_string()],
        |r| r.get(0),
    )?;
    notify_delay_change(metadata_changed, dependent, || changed(db, project))
}

fn notify_delay_change(
    metadata_changed: bool,
    dependent: bool,
    publish: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if metadata_changed && dependent {
        publish()?;
    }
    Ok(())
}

fn publish_revision(db: &Transaction<'_>, project: ProjectId, kind: &str) -> Result<()> {
    let revision: u64 = db.query_row(PUBLISH_REVISION, [project.to_string()], decode_revision)?;
    append_event(db, kind, &project.to_string(), &revision)?;
    Ok(())
}

pub(super) fn runner_removed(db: &Transaction<'_>, runner: RunnerId) -> Result<()> {
    // Read durable associations after revocation: the active views already
    // exclude this runner. Notify each affected project once, without a Git job.
    let projects = db
        .prepare(
            "SELECT project_id FROM project_sync WHERE project_id IN (
        SELECT project_id FROM project_runner_checkouts WHERE runner_id=$1
        UNION ALL SELECT project_id FROM project_sync_sources WHERE split_part(source_key,'/',1)=$1
        UNION ALL SELECT project_id FROM project_sync_runner_state WHERE runner_key=$1
        UNION ALL SELECT project_id FROM project_sync_ready WHERE runner_id=$1)
        ORDER BY project_id",
        )?
        .query_map([runner.to_string()], |row| row.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    db.execute(
        "DELETE FROM project_sync_ready WHERE runner_id=$1",
        [runner.to_string()],
    )?;
    for project in projects {
        publish_revision(
            db,
            project.parse().map_err(|_| StoreError::Internal)?,
            "project.checkout",
        )?;
    }
    Ok(())
}

pub(super) fn decode_revision(row: &pg::Row) -> pg::Result<u64> {
    parse_revision(&row.get::<_, String>(0)?)
}

fn parse_revision(value: &str) -> pg::Result<u64> {
    value.parse().map_err(|_| pg::Error::Conversion)
}

const PUBLISH_REVISION: &str =
    "UPDATE project_sync SET revision=revision+1 WHERE project_id=$1 RETURNING revision::text";

const RUNNER_CHECKOUTS: &str = "SELECT project_id,runner_id,name,path,commit_oid,phase,seen_ms,auto_submit_at_ms,
            (SELECT request_id FROM runner_checkout_requests q WHERE q.project_id=t.project_id AND q.runner_id=t.runner_id
                 AND NOT q.completed ORDER BY sequence LIMIT 1),
              CASE WHEN repair.state='pending' THEN 'Integrator-Reparatur eingereiht: ' || t.error
                   WHEN repair.state='accepted' THEN 'Integrator repariert den Runner-Git-Bestand: ' || t.error
                   ELSE t.error END,
             repair.command_id
             FROM active_runner_checkouts t LEFT JOIN LATERAL (
                  SELECT c.id AS command_id,c.state FROM runner_checkout_repair_commands attempt
                 JOIN commands c ON c.id=attempt.command_id
                 WHERE attempt.project_id=t.project_id AND attempt.runner_id=t.runner_id
                   AND c.state IN ('pending','accepted') ORDER BY c.rowid DESC LIMIT 1
             ) repair ON true
             WHERE ($1::text IS NULL OR project_id=$1) AND ($2::text IS NULL OR runner_id=$2)
            ORDER BY project_id,runner_id";

const INSERT_REQUEST: &str =
    "INSERT INTO runner_checkout_requests(request_id,project_id,runner_id) VALUES($1,$2,$3)
            ON CONFLICT(request_id) DO NOTHING";

const REQUEST_OWNER: &str =
    "SELECT project_id=$2 AND runner_id=$3 FROM runner_checkout_requests WHERE request_id=$1";

const COMPLETE_REQUEST: &str = "UPDATE runner_checkout_requests SET completed=true
            WHERE project_id=$1 AND runner_id=$2 AND request_id=$3 AND NOT completed";

const REPORT_LOCAL: &str = "WITH written AS (
            INSERT INTO project_local_targets AS t(project_id,desktop_id,name,path,commit_oid,phase,seen_ms,auto_submit_at_ms,error)
            SELECT id,$2,$3,$4,$5,$6,$7,$8,$9 FROM active_projects WHERE id=$1
            ON CONFLICT(project_id,desktop_id) DO UPDATE SET
            name=excluded.name,path=excluded.path,commit_oid=excluded.commit_oid,
            phase=excluded.phase,seen_ms=excluded.seen_ms,auto_submit_at_ms=excluded.auto_submit_at_ms,error=excluded.error
            WHERE (t.name,t.path,t.commit_oid,t.phase,t.auto_submit_at_ms,t.error)
                IS DISTINCT FROM (excluded.name,excluded.path,excluded.commit_oid,excluded.phase,excluded.auto_submit_at_ms,excluded.error)
            RETURNING 1) SELECT EXISTS(SELECT 1 FROM written),
                NOT EXISTS(SELECT 1 FROM project_local_targets
                    WHERE project_id=$1 AND desktop_id=$2 AND path=$4 AND commit_oid IS NOT DISTINCT FROM $5)
                FROM active_projects WHERE id=$1";

const LOCAL_TARGETS: &str = "SELECT desktop_id,name,path,commit_oid,phase,
            seen_ms,auto_submit_at_ms,desktop_id=ANY($3::text[]) AS connected,error
            FROM project_local_targets WHERE project_id=$1 AND desktop_id>$2 ORDER BY desktop_id LIMIT $4";

fn decode_report(row: &pg::Row) -> pg::Result<wire::TargetReport> {
    let phase = match row.get::<_, String>("phase")?.as_str() {
        "waiting" => wire::TargetPhase::Waiting,
        "syncing" => wire::TargetPhase::Syncing,
        "current" => wire::TargetPhase::Current,
        "local_changes" => wire::TargetPhase::LocalChanges,
        "unavailable" => wire::TargetPhase::Unavailable,
        _ => return Err(pg::Error::Conversion),
    };
    Ok(wire::TargetReport {
        name: row.get("name")?,
        path: row.get("path")?,
        commit: row.get("commit_oid")?,
        phase,
        auto_submit_at_ms: row.get("auto_submit_at_ms")?,
    })
}

fn local_target(
    desktop: RequestId,
    report: wire::TargetReport,
    seen_ms: u64,
    connected: bool,
    error: Option<String>,
) -> wire::LocalTarget {
    wire::LocalTarget {
        desktop,
        connected: Some(connected),
        seen_ms,
        error,
        name: report.name,
        path: report.path,
        commit: report.commit,
        phase: if !connected && report.phase == wire::TargetPhase::Syncing {
            wire::TargetPhase::Unavailable
        } else {
            report.phase
        },
        auto_submit_at_ms: report.auto_submit_at_ms,
        operating_system: None,
    }
}

fn request_inserted(count: usize, same_owner: bool) -> Result<bool> {
    if !same_owner {
        return Err(StoreError::RequestConflict);
    }
    Ok(count > 0)
}

// A receipt must not wake the reporting desktop. Only Git inputs affect distances.
fn notify_local_report(
    changed: bool,
    git_changed: bool,
    publish: impl FnOnce() -> Result<()>,
    schedule_distances: impl FnOnce(),
) -> Result<()> {
    if changed {
        publish()?;
        if git_changed {
            schedule_distances();
        }
    }
    Ok(())
}

impl Store {
    pub(crate) fn checkout_sources(&self, project: ProjectId) -> Result<Vec<String>> {
        let mut connection = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = connection.read_transaction()?;
        Ok(db
            .prepare(
                "SELECT path FROM active_runner_checkouts WHERE project_id=$1
            UNION SELECT path FROM project_local_targets WHERE project_id=$1",
            )?
            .query_map([project.to_string()], |r| r.get(0))?
            .collect::<pg::Result<Vec<_>>>()?)
    }

    pub(crate) fn runner_checkouts(
        &self,
        project: Option<ProjectId>,
        runner: Option<RunnerId>,
    ) -> Result<Vec<wire::RunnerCheckout>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let rows = db
            .prepare(RUNNER_CHECKOUTS)?
            .query_map(
                params![
                    project.map(|id| id.to_string()),
                    runner.map(|id| id.to_string())
                ],
                |r| {
                    Ok(wire::RunnerCheckout {
                        project: r
                            .get::<_, String>(0)?
                            .parse()
                            .map_err(|_| pg::Error::Conversion)?,
                        runner: r
                            .get::<_, String>(1)?
                            .parse()
                            .map_err(|_| pg::Error::Conversion)?,
                        report: decode_report(r)?,
                        seen_ms: r.get(6)?,
                        request: r
                            .get::<_, Option<String>>(8)?
                            .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                            .transpose()?,
                        error: r.get(9)?,
                        repair_command: r
                            .get::<_, Option<String>>(10)?
                            .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                            .transpose()?,
                    })
                },
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub(crate) fn report_runner_checkout(
        &self,
        project: ProjectId,
        runner: RunnerId,
        input: wire::RunnerCheckoutReport,
    ) -> Result<()> {
        let report = input.report;
        if report.name.is_empty()
            || report.name.len() > 240
            || report.path.is_empty()
            || report.path.len() > 4096
            || report
                .name
                .chars()
                .chain(report.path.chars())
                .any(char::is_control)
            || report
                .commit
                .as_deref()
                .is_some_and(|oid| !valid_git_oid(oid))
            || report.auto_submit_at_ms.is_some_and(|due| {
                due > i64::MAX as u64 || report.phase != wire::TargetPhase::LocalChanges
            })
            || input.error.as_ref().is_some_and(|e| e.len() > 16384)
            || input.repair_required
                && (input.error.is_none() || report.phase != wire::TargetPhase::Unavailable)
        {
            return Err(StoreError::Invalid("Ungültiger Runner-Arbeitsstand"));
        }
        let phase = match report.phase {
            wire::TargetPhase::Waiting => "waiting",
            wire::TargetPhase::Syncing => "syncing",
            wire::TargetPhase::Current => "current",
            wire::TargetPhase::LocalChanges => "local_changes",
            wire::TargetPhase::Unavailable => "unavailable",
        };
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let changed=db.query_row("WITH written AS (
            INSERT INTO project_runner_checkouts(project_id,runner_id,name,path,commit_oid,phase,seen_ms,auto_submit_at_ms,error,repair_required,repair_generation)
            SELECT id,$2,$3,$4,$5,$6,$7,$8,$9,$10,CASE WHEN $10 THEN 1 ELSE 0 END FROM active_projects WHERE id=$1
            ON CONFLICT(project_id,runner_id) DO UPDATE SET
            name=excluded.name,path=excluded.path,commit_oid=excluded.commit_oid,phase=excluded.phase,
            seen_ms=excluded.seen_ms,auto_submit_at_ms=excluded.auto_submit_at_ms,error=excluded.error,
            repair_required=excluded.repair_required,
            repair_generation=project_runner_checkouts.repair_generation+CASE
                WHEN excluded.repair_required AND (NOT project_runner_checkouts.repair_required
                    OR (project_runner_checkouts.path,project_runner_checkouts.commit_oid,project_runner_checkouts.error)
                       IS DISTINCT FROM (excluded.path,excluded.commit_oid,excluded.error)) THEN 1 ELSE 0 END
            WHERE (project_runner_checkouts.name,project_runner_checkouts.path,project_runner_checkouts.commit_oid,
                project_runner_checkouts.phase,project_runner_checkouts.auto_submit_at_ms,project_runner_checkouts.error,project_runner_checkouts.repair_required)
                IS DISTINCT FROM (excluded.name,excluded.path,excluded.commit_oid,excluded.phase,excluded.auto_submit_at_ms,excluded.error,excluded.repair_required)
            RETURNING 1) SELECT EXISTS(SELECT 1 FROM written) FROM active_projects WHERE id=$1",
            params![project.to_string(),runner.to_string(),report.name,report.path,report.commit,phase,
                crate::unix_ms(),report.auto_submit_at_ms,input.error,input.repair_required],|r|r.get::<_,bool>(0))
            .optional()?.ok_or(StoreError::NotFound)?;
        if changed {
            super::sync_targets::changed(&db, project)?;
            if input.repair_required {
                db.query_row(
                    "SELECT factory_background_enqueue('orchestration',$1)",
                    [project.to_string()],
                    |_| Ok(()),
                )?;
            }
        }
        db.commit()?;
        Ok(())
    }

    /// Durable level-triggered request; a repeated click never cancels prior work.
    pub(crate) fn request_runner_checkout(
        &self,
        project: ProjectId,
        runner: RunnerId,
        request: RequestId,
    ) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        super::relational::load_project(&db, project)?;
        let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM active_runner_checkouts WHERE project_id=$1 AND runner_id=$2)",
            params![project.to_string(),runner.to_string()],|r|r.get(0))?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        let count = db.execute(
            INSERT_REQUEST,
            params![request.to_string(), project.to_string(), runner.to_string()],
        )?;
        let matches: bool = db.query_row(
            REQUEST_OWNER,
            params![request.to_string(), project.to_string(), runner.to_string()],
            |r| r.get(0),
        )?;
        if request_inserted(count, matches)? {
            super::sync_targets::changed(&db, project)?;
            db.wake_sync_on_commit();
        }
        db.commit()?;
        Ok(())
    }

    pub(crate) fn complete_runner_checkout(
        &self,
        project: ProjectId,
        runner: RunnerId,
        request: RequestId,
    ) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        if db.execute(
            COMPLETE_REQUEST,
            params![project.to_string(), runner.to_string(), request.to_string()],
        )? > 0
        {
            super::sync_targets::changed(&db, project)?;
            db.wake_sync_on_commit();
        }
        db.commit()?;
        Ok(())
    }

    pub(crate) fn local_sync_state(&self, project: ProjectId) -> Result<wire::CheckoutState> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        db.query_row("SELECT s.head,p.base_branch,EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=p.id)
            FROM active_projects p JOIN project_sync s ON s.project_id=p.id WHERE p.id=$1",
            [project.to_string()],|r|Ok(wire::CheckoutState {head:r.get(0)?,branch:r.get(1)?,conflicted:r.get(2)?}))
            .optional()?.ok_or(StoreError::NotFound)
    }
    pub(crate) fn report_local_target(
        &self,
        project: ProjectId,
        desktop: RequestId,
        input: impl Into<wire::LocalTargetReport>,
    ) -> Result<()> {
        let wire::LocalTargetReport {
            report: input,
            error,
        } = input.into();
        if error.as_ref().is_some_and(|e| {
            e.trim().is_empty() || e.len() > 16384 || input.phase != wire::TargetPhase::Unavailable
        }) {
            return Err(StoreError::Invalid("Ungültiger Sync-Fehler"));
        }
        if input.name.len() > 240
            || input.name.trim().is_empty()
            || input.path.len() > 4096
            || input.path.is_empty()
            || input
                .name
                .chars()
                .chain(input.path.chars())
                .any(char::is_control)
            || input
                .commit
                .as_deref()
                .is_some_and(|oid| !valid_git_oid(oid))
            || input.auto_submit_at_ms.is_some_and(|due| {
                due > i64::MAX as u64 || input.phase != wire::TargetPhase::LocalChanges
            })
        {
            return Err(StoreError::Invalid("Ungültige lokale Kopie"));
        }
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let phase = match input.phase {
            wire::TargetPhase::Waiting => "waiting",
            wire::TargetPhase::Syncing => "syncing",
            wire::TargetPhase::Current => "current",
            wire::TargetPhase::LocalChanges => "local_changes",
            wire::TargetPhase::Unavailable => "unavailable",
        };
        let now = super::super::unix_ms();
        // Transport presence is maintained by SyncWork. Aging an unchanged Git
        // report must never manufacture another synchronization input event.
        let (changed, git_changed) = db
            .query_row(
                REPORT_LOCAL,
                params![
                    project.to_string(),
                    desktop.to_string(),
                    input.name,
                    input.path,
                    input.commit,
                    phase,
                    now,
                    input.auto_submit_at_ms,
                    error
                ],
                |r| Ok((r.get::<_, bool>(0)?, r.get::<_, bool>(1)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        if phase == "current" && error.is_none() {
            super::chat_checkout_sync::record_deliveries(&db, project)?;
        }
        notify_local_report(
            changed,
            git_changed,
            || publish_revision(&db, project, "project.checkout"),
            || db.sync_project_on_commit(project),
        )?;
        db.commit()?;
        Ok(())
    }

    pub(crate) fn remove_local_target(&self, project: ProjectId, desktop: RequestId) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        super::relational::load_project(&db, project)?;
        let removed = db.execute(
            "DELETE FROM project_local_targets WHERE project_id=$1 AND desktop_id=$2",
            params![project.to_string(), desktop.to_string()],
        )?;
        if removed > 0 {
            super::sync_targets::changed(&db, project)?;
        }
        db.commit()?;
        Ok(())
    }

    pub(crate) fn local_targets(
        &self,
        project: ProjectId,
        query: wire::TargetQuery,
    ) -> Result<wire::TargetPage> {
        let mut entries = self.local_target_entries(project, query.after, Some(17))?;
        let next = if entries.len() > wire::TARGET_PAGE_SIZE {
            entries.pop();
            entries.last().map(|t| t.desktop.to_string())
        } else {
            None
        };
        Ok(wire::TargetPage {
            entries,
            next,
            comparison: None,
        })
    }

    pub(crate) fn all_local_targets(&self, project: ProjectId) -> Result<wire::TargetPage> {
        Ok(wire::TargetPage {
            entries: self.local_target_entries(project, None, None)?,
            next: None,
            comparison: None,
        })
    }

    fn local_target_entries(
        &self,
        project: ProjectId,
        after: Option<String>,
        limit: Option<i64>,
    ) -> Result<Vec<wire::LocalTarget>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let entries = db
            .prepare(LOCAL_TARGETS)?
            .query_map(
                params![
                    project.to_string(),
                    after.unwrap_or_default(),
                    db.connected_sync_desktops(),
                    limit
                ],
                |row| {
                    Ok(local_target(
                        row.get::<_, String>("desktop_id")?
                            .parse()
                            .map_err(|_| pg::Error::Conversion)?,
                        decode_report(row)?,
                        row.get("seen_ms")?,
                        row.get("connected")?,
                        row.get("error")?,
                    ))
                },
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(entries)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/sync_targets/tests.rs"]
mod tests;
