//! GUI-owned checkouts. Paths are metadata; the server never accesses them.
use super::*;
use factory_protocol::project_sync as wire;

pub(super) fn changed(db: &Transaction<'_>, project: ProjectId) -> Result<()> {
    let revision:u64=db.query_row("UPDATE project_sync SET revision=revision+1 WHERE project_id=$1 RETURNING revision::text",
        [project.to_string()],decode_revision)?;
    append_event(db,"project.sync",&project.to_string(),&revision)?;
    Ok(())
}

pub(super) fn decode_revision(row: &pg::Row) -> pg::Result<u64> {
    parse_revision(&row.get::<_,String>(0)?)
}

fn parse_revision(value: &str) -> pg::Result<u64> {
    value.parse().map_err(|_|pg::Error::Conversion)
}

impl Store {
    pub(crate) fn runner_checkouts(&self, project: Option<ProjectId>, runner: Option<RunnerId>) -> Result<Vec<wire::RunnerCheckout>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let rows=db.prepare("SELECT project_id,runner_id,name,path,commit_oid,phase,seen_ms,auto_submit_at_ms,
            (SELECT request_id FROM runner_checkout_requests q WHERE q.project_id=t.project_id AND q.runner_id=t.runner_id
                AND NOT q.completed ORDER BY sequence LIMIT 1),error
            FROM project_runner_checkouts t WHERE ($1::text IS NULL OR project_id=$1) AND ($2::text IS NULL OR runner_id=$2)
            ORDER BY project_id,runner_id")?.query_map(params![project.map(|id|id.to_string()),runner.map(|id|id.to_string())], |r| {
            let phase=match r.get::<_,String>(5)?.as_str() {
                "waiting"=>wire::TargetPhase::Waiting,"syncing"=>wire::TargetPhase::Syncing,
                "current"=>wire::TargetPhase::Current,"local_changes"=>wire::TargetPhase::LocalChanges,
                "unavailable"=>wire::TargetPhase::Unavailable,_=>return Err(pg::Error::Conversion),
            };
            Ok(wire::RunnerCheckout {
                project:r.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                runner:r.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
                report:wire::TargetReport {name:r.get(2)?,path:r.get(3)?,commit:r.get(4)?,phase,auto_submit_at_ms:r.get(7)?},
                seen_ms:r.get(6)?,request:r.get::<_,Option<String>>(8)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
                error:r.get(9)?,
            })
        })?.collect::<pg::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub(crate) fn report_runner_checkout(&self, project: ProjectId, runner: RunnerId, input: wire::RunnerCheckoutReport) -> Result<()> {
        let report=input.report;
        if report.name.is_empty() || report.name.len()>240 || report.path.is_empty() || report.path.len()>4096
            || report.name.chars().chain(report.path.chars()).any(char::is_control)
            || report.commit.as_deref().is_some_and(|oid|!valid_git_oid(oid))
            || report.auto_submit_at_ms.is_some_and(|due|due>i64::MAX as u64 || report.phase!=wire::TargetPhase::LocalChanges)
            || input.error.as_ref().is_some_and(|e|e.len()>16384) {
            return Err(StoreError::Invalid("Ungültiger Runner-Arbeitsstand"));
        }
        let phase=match report.phase {
            wire::TargetPhase::Waiting=>"waiting",wire::TargetPhase::Syncing=>"syncing",
            wire::TargetPhase::Current=>"current",wire::TargetPhase::LocalChanges=>"local_changes",
            wire::TargetPhase::Unavailable=>"unavailable",
        };
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        super::relational::load_project(&db,project)?;
        let changed=db.execute("INSERT INTO project_runner_checkouts(project_id,runner_id,name,path,commit_oid,phase,seen_ms,auto_submit_at_ms,error)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(project_id,runner_id) DO UPDATE SET
            name=excluded.name,path=excluded.path,commit_oid=excluded.commit_oid,phase=excluded.phase,
            seen_ms=excluded.seen_ms,auto_submit_at_ms=excluded.auto_submit_at_ms,error=excluded.error
            WHERE (project_runner_checkouts.name,project_runner_checkouts.path,project_runner_checkouts.commit_oid,
                project_runner_checkouts.phase,project_runner_checkouts.auto_submit_at_ms,project_runner_checkouts.error)
                IS DISTINCT FROM (excluded.name,excluded.path,excluded.commit_oid,excluded.phase,excluded.auto_submit_at_ms,excluded.error)",
            params![project.to_string(),runner.to_string(),report.name,report.path,report.commit,phase,
                crate::unix_ms(),report.auto_submit_at_ms,input.error])?;
        if changed>0 {
            super::sync_targets::changed(&db,project)?;
            db.wake_runner_on_commit(runner);
        }
        db.commit()?;
        Ok(())
    }

    /// Durable level-triggered request; a repeated click never cancels prior work.
    pub(crate) fn request_runner_checkout(&self, project: ProjectId, runner: RunnerId, request: RequestId) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        super::relational::load_project(&db,project)?;
        let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM project_runner_checkouts WHERE project_id=$1 AND runner_id=$2)",
            params![project.to_string(),runner.to_string()],|r|r.get(0))?;
        if !exists {return Err(StoreError::NotFound);}
        let count=db.execute("INSERT INTO runner_checkout_requests(request_id,project_id,runner_id) VALUES($1,$2,$3)
            ON CONFLICT(request_id) DO NOTHING",params![request.to_string(),project.to_string(),runner.to_string()])?;
        let matches:bool=db.query_row("SELECT project_id=$2 AND runner_id=$3 FROM runner_checkout_requests WHERE request_id=$1",
            params![request.to_string(),project.to_string(),runner.to_string()],|r|r.get(0))?;
        if !matches {return Err(StoreError::RequestConflict);}
        if count>0 {super::sync_targets::changed(&db,project)?;}
        db.commit()?;
        Ok(())
    }

    pub(crate) fn complete_runner_checkout(&self, project: ProjectId, runner: RunnerId, request: RequestId) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        if db.execute("UPDATE runner_checkout_requests SET completed=true
            WHERE project_id=$1 AND runner_id=$2 AND request_id=$3 AND NOT completed",
            params![project.to_string(),runner.to_string(),request.to_string()])?>0 {
            super::sync_targets::changed(&db,project)?;
        }
        db.commit()?;
        Ok(())
    }

    pub(crate) fn observe_merger_worker(&self, runner: RunnerId, ready: bool) -> Result<()> {
        let mut connection=self.0.observation().map_err(|_|StoreError::Internal)?;
        let db=connection.observation_transaction()?;
        if ready {
            db.execute("INSERT INTO factory_merger_workers(runner_id,seen_ms) VALUES($1,$2)
                ON CONFLICT(runner_id) DO UPDATE SET seen_ms=excluded.seen_ms",
                params![runner.to_string(),super::super::unix_ms()])?;
        } else {
            db.execute("DELETE FROM factory_merger_workers WHERE runner_id=$1",[runner.to_string()])?;
        }
        db.commit()?;
        Ok(())
    }
    pub(crate) fn local_sync_state(&self, project: ProjectId) -> Result<wire::CheckoutState> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        db.query_row("SELECT s.head,p.base_branch,EXISTS(SELECT 1 FROM project_sync_conflicts c WHERE c.project_id=p.id)
            FROM active_projects p JOIN project_sync s ON s.project_id=p.id WHERE p.id=$1",
            [project.to_string()],|r|Ok(wire::CheckoutState {head:r.get(0)?,branch:r.get(1)?,conflicted:r.get(2)?}))
            .optional()?.ok_or(StoreError::NotFound)
    }
    pub(crate) fn report_local_target(&self, project: ProjectId, desktop: RequestId, input: wire::TargetReport) -> Result<()> {
        if input.name.len()>240 || input.name.trim().is_empty() || input.path.len()>4096
            || input.path.is_empty() || input.name.chars().chain(input.path.chars()).any(char::is_control)
            || input.commit.as_deref().is_some_and(|oid| !valid_git_oid(oid))
            || input.auto_submit_at_ms.is_some_and(|due|
                due > i64::MAX as u64 || input.phase != wire::TargetPhase::LocalChanges) {
            return Err(StoreError::Invalid("Ungültige lokale Kopie"));
        }
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        super::relational::load_project(&db,project)?;
        let phase=match input.phase {
            wire::TargetPhase::Waiting=>"waiting", wire::TargetPhase::Syncing=>"syncing",
            wire::TargetPhase::Current=>"current", wire::TargetPhase::LocalChanges=>"local_changes",
            wire::TargetPhase::Unavailable=>"unavailable",
        };
        let now=super::super::unix_ms();
        // An identical report still changes the project summary after the desktop was offline.
        let changed:bool=db.query_row("SELECT NOT EXISTS(SELECT 1 FROM project_local_targets
            WHERE project_id=$1 AND desktop_id=$2 AND name=$3 AND path=$4 AND commit_oid IS NOT DISTINCT FROM $5 AND phase=$6 AND seen_ms >= $7
            AND auto_submit_at_ms IS NOT DISTINCT FROM $8)",
            params![project.to_string(),desktop.to_string(),input.name,input.path,input.commit,phase,
                now.saturating_sub(wire::LOCAL_TARGET_FRESHNESS_MS),input.auto_submit_at_ms],|r|r.get(0))?;
        db.execute("INSERT INTO project_local_targets(project_id,desktop_id,name,path,commit_oid,phase,seen_ms,auto_submit_at_ms)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(project_id,desktop_id) DO UPDATE SET
            name=excluded.name,path=excluded.path,commit_oid=excluded.commit_oid,
            phase=excluded.phase,seen_ms=excluded.seen_ms,auto_submit_at_ms=excluded.auto_submit_at_ms",
            params![project.to_string(),desktop.to_string(),input.name,input.path,input.commit,phase,now,input.auto_submit_at_ms])?;
        if changed {super::sync_targets::changed(&db,project)?;}
        db.commit()?;
        Ok(())
    }

    pub(crate) fn remove_local_target(&self, project: ProjectId, desktop: RequestId) -> Result<()> {
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        super::relational::load_project(&db,project)?;
        let removed=db.execute(
            "DELETE FROM project_local_targets WHERE project_id=$1 AND desktop_id=$2",
            params![project.to_string(),desktop.to_string()])?;
        if removed>0 {super::sync_targets::changed(&db,project)?;}
        db.commit()?;
        Ok(())
    }

    pub(crate) fn local_targets(&self, project: ProjectId, query: wire::TargetQuery) -> Result<wire::TargetPage> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let mut entries=db.prepare("SELECT desktop_id,name,path,commit_oid,phase,
            CASE WHEN desktop_id=ANY($3::text[]) THEN $4 ELSE seen_ms END,auto_submit_at_ms
            FROM project_local_targets WHERE project_id=$1 AND desktop_id>$2 ORDER BY desktop_id LIMIT 17")?
            .query_map(params![project.to_string(),query.after.unwrap_or_default(),
                db.connected_sync_desktops(),crate::unix_ms()],|row|Ok(wire::LocalTarget {
                auto_submit_at_ms:row.get(6)?,
                desktop: row.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                name:row.get(1)?,path:row.get(2)?,commit:row.get(3)?,
                phase:match row.get::<_,String>(4)?.as_str() {
                    "waiting"=>wire::TargetPhase::Waiting,"syncing"=>wire::TargetPhase::Syncing,
                    "current"=>wire::TargetPhase::Current,"local_changes"=>wire::TargetPhase::LocalChanges,
                    "unavailable"=>wire::TargetPhase::Unavailable,_=>return Err(pg::Error::Conversion),
                },seen_ms:row.get(5)?,operating_system:None,
            }))?.collect::<pg::Result<Vec<_>>>()?;
        let next=if entries.len()>wire::TARGET_PAGE_SIZE {entries.pop();entries.last().map(|t|t.desktop.to_string())} else {None};
        Ok(wire::TargetPage {entries,next,comparison:None})
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stateless_runner_requests_survive_offline_restarts_and_deduplicate_completed_delivery() {
        let schema=include_str!("../../postgres/166_runner_checkout_sync.sql");
        assert!(schema.contains("request_id text PRIMARY KEY"));
        assert!(schema.contains("FOREIGN KEY(project_id,runner_id)"));
        assert!(schema.contains("WHERE NOT completed"));
        for forbidden in ["json","lease_until","expires","online","integration_request"] {
            assert!(!schema.contains(forbidden));
        }
        let source=include_str!("sync_targets.rs").split("#[cfg(test)]").next().unwrap();
        assert!(source.contains("ON CONFLICT(request_id) DO NOTHING"));
        assert!(source.contains("request_id=$3 AND NOT completed"));
        assert!(source.contains("ORDER BY sequence LIMIT 1"));
        assert!(source.contains("if count>0"));
    }
    #[test]
    fn sync_revision_decodes_full_unsigned_numeric_range() {
        assert_eq!(super::parse_revision("0").unwrap(),0);
        assert_eq!(super::parse_revision("18446744073709551615").unwrap(),u64::MAX);
        for invalid in ["-1","18446744073709551616","1.5",""] {
            assert!(super::parse_revision(invalid).is_err());
        }
    }

    #[test]
    fn sync_revision_updates_return_numeric_as_text() {
        for source in [include_str!("sync_targets.rs"),include_str!("project_integrations.rs")] {
            let source=source.split("#[cfg(test)]").next().unwrap();
            assert!(source.contains("RETURNING revision::text"));
            assert!(source.contains("decode_revision"));
        }
    }

    #[test]
    fn stateless_sync_schema_keeps_targets_queues_and_claims_relational() {
        let schema=include_str!("../../postgres/081_sync_targets.sql");
        for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {
            assert!(!schema.contains(forbidden));
        }
        for required in ["PRIMARY KEY(project_id,desktop_id)","processing_token","project_mergers",
            "project_merger_prompts_pending","WHERE command_id IS NULL"] {
            assert!(schema.contains(required));
        }
    }
}
