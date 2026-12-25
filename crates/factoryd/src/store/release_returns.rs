use super::*;
use factory_protocol::releases::{ReturnCommit, ReturnFailure, ReturnJob, ReturnReceipt, Status};

const RETURNABLE: &str = "FROM project_releases r JOIN active_projects p ON p.id=r.project_id
    LEFT JOIN project_release_returns result ON result.release_id=r.id
    WHERE r.runner_id=$1 AND r.checkout_commit IS NOT NULL
      AND (r.status='succeeded' OR (r.status='failed' AND r.checkout_dirty IS NOT NULL))
       AND (result.release_id IS NULL OR result.error IS NOT NULL OR NOT result.tags_returned)";

fn pending_query()->String {
    format!("SELECT r.id,r.project_id,r.checkout_commit,r.status {RETURNABLE}
        AND COALESCE(result.retry_after_ms,0)<=$2 ORDER BY r.rowid DESC LIMIT 16")
}
fn deadline_query()->String {
    format!("SELECT min(result.retry_after_ms) {RETURNABLE} AND result.retry_after_ms>$2")
}

fn job(db: &Connection, runner: RunnerId, release: RequestId) -> Result<ReturnJob> {
    db.query_row("SELECT id,project_id,checkout_commit,status FROM project_releases
        WHERE id=$1 AND runner_id=$2 AND checkout_commit IS NOT NULL
          AND (status='succeeded' OR (status='failed' AND checkout_dirty IS NOT NULL))",
        params![release.to_string(),runner.to_string()], decode)
        .optional()?.ok_or(StoreError::NotFound)
}

fn decode(row: &pg::Row) -> pg::Result<ReturnJob> {
    Ok(ReturnJob {
        release:row.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
        project:row.get::<_,String>(1)?.parse().map_err(|_|pg::Error::Conversion)?,
        base:row.get(2)?,
        status:match row.get::<_,String>(3)?.as_str() {
            "succeeded"=>Status::Succeeded,"failed"=>Status::Failed,_=>return Err(pg::Error::Conversion),
        },
    })
}

fn accepted(db: &Connection, job: &ReturnJob, oid: &str) -> Result<Option<ReturnReceipt>> {
    let row=db.query_row("SELECT integration,error FROM project_release_returns WHERE release_id=$1",
        [job.release.to_string()],|r|Ok((r.get::<_,Option<u64>>(0)?,r.get::<_,Option<String>>(1)?))).optional()?;
    let Some((sequence,None))=row else {return Ok(None);};
    let integration=sequence.map(|id|super::project_integrations::entry(db,job.project,id)).transpose()?;
    require_same_result(integration.as_ref().map_or(job.base.as_str(),|item|item.oid.as_str()),oid)?;
    Ok(Some(ReturnReceipt {release:job.release,oid:oid.into(),integration}))
}

fn require_same_result(accepted: &str, reported: &str) -> Result<()> {
    if accepted==reported {Ok(())} else {Err(StoreError::RequestConflict)}
}

fn require_descendant(descendant: bool) -> Result<()> {
    if descendant {Ok(())}
    else {Err(StoreError::Invalid("Release-Ergebnis stammt nicht vom festgelegten Release-Ausgangscommit ab."))}
}

fn needs_integration(base: &str, result: &str) -> bool {
    base!=result
}

impl Store {
    pub(crate) fn pending_release_returns(&self, runner: RunnerId) -> Result<Vec<ReturnJob>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        db.prepare(&pending_query())?.query_map(params![runner.to_string(),crate::unix_ms()],decode)?
            .collect::<pg::Result<Vec<_>>>().map_err(Into::into)
    }

    pub(crate) fn release_return_deadline(&self,runner:RunnerId,after:u64)->Result<Option<u64>> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        Ok(db.query_row(&deadline_query(),params![runner.to_string(),after],|r|r.get(0))?)
    }

    pub(crate) fn submit_release_return(&self, runner: RunnerId, release: RequestId,
        input: ReturnCommit) -> Result<ReturnReceipt> {
        if !valid_git_oid(&input.oid) {return Err(StoreError::Invalid("Ungültiger Release-Ergebniscommit"));}
        let (work,already_accepted)={
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            let work=job(&db,runner,release)?;
            let receipt=accepted(&db,&work,&input.oid)?;
            if let Some(result)=receipt.as_ref().filter(|_|!input.tags_returned) {
                return Ok(result.clone());
            }
            if input.tags_returned && receipt.is_none() {
                return Err(StoreError::Invalid("Versionscommit muss vor dem Tag-Abgleich quittiert sein"));
            }
            (work,receipt.is_some())
        };
        if needs_integration(&work.base,&input.oid) && !already_accepted {
            let repo=self.import_integration(work.project,&input.oid)?;
            require_descendant(super::project_sync::git(&repo,
                &["merge-base","--is-ancestor",&work.base,&input.oid])?.0)?;
        }
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        // Serialize the immutable result with all replays and failure reports.
        db.query_row("SELECT id FROM project_releases WHERE id=$1 FOR UPDATE",
            [release.to_string()],|r|r.get::<_,String>(0))?;
        let work=job(&db,runner,release)?;
        if let Some(result)=accepted(&db,&work,&input.oid)? {
            if input.tags_returned {
                db.execute("UPDATE project_release_returns SET tags_returned=true,retry_after_ms=0 WHERE release_id=$1",
                    [release.to_string()])?;
            }
            db.commit()?;
            return Ok(result);
        }
        let sequence=if !needs_integration(&work.base,&input.oid) {None}
            else {Some(Self::queue_integration(&db,work.project,&format!("release/{release}"),None,&input.oid)?)};
        db.execute("INSERT INTO project_release_returns(release_id,integration) VALUES($1,$2)
            ON CONFLICT(release_id) DO UPDATE SET integration=excluded.integration,error=NULL,retry_after_ms=0",
            params![release.to_string(),sequence])?;
        let integration=sequence.map(|id|super::project_integrations::entry(&db,work.project,id)).transpose()?;
        let message=match sequence {
            Some(id)=>format!("\nRelease-Ergebnis {} zur Factory-Integration {id} eingereicht; lokale Kopien folgen nach der Integration automatisch.\n",input.oid),
            None=>format!("\nKeine neuen abgeschlossenen Release-Ergebniscommits zur Integration eingereicht; Ausgangscommit {}.\n",input.oid),
        };
        super::releases::append_return_log(&db,release,&message)?;
        if sequence.is_none() {super::sync_targets::changed(&db,work.project)?;}
        let result=ReturnReceipt {release,oid:input.oid,integration};
        db.commit()?;
        if sequence.is_some() {self.wake_scheduler();}
        Ok(result)
    }

    pub(crate) fn report_release_return_failure(&self, runner: RunnerId, release: RequestId,
        input: ReturnFailure) -> Result<()> {
        let message=input.error.chars().filter(|c|!c.is_control() || *c=='\n').take(1000).collect::<String>();
        if message.trim().is_empty() {return Err(StoreError::Invalid("Release-Rückführungsfehler fehlt"));}
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        db.query_row("SELECT id FROM project_releases WHERE id=$1 FOR UPDATE",
            [release.to_string()],|r|r.get::<_,String>(0))?;
        let work=job(&db,runner,release)?;
        let previous=db.query_row("SELECT integration,error FROM project_release_returns WHERE release_id=$1",
            [release.to_string()],|r|Ok((r.get::<_,Option<u64>>(0)?,r.get::<_,Option<String>>(1)?))).optional()?;
        if previous.as_ref().is_some_and(|(_,error)|error.is_none()) {
            let returned:bool=db.query_row("SELECT tags_returned FROM project_release_returns WHERE release_id=$1",
                [release.to_string()],|r|r.get(0))?;
            if !returned {
                db.execute("UPDATE project_release_returns SET retry_after_ms=$2 WHERE release_id=$1",
                    params![release.to_string(),crate::unix_ms().saturating_add(60_000)])?;
                super::releases::append_return_log(&db,release,
                    &format!("\nTag-Rückführung wartet: {message}. Automatischer Neuversuch folgt ohne erneutes Deployment.\n"))?;
                super::sync_targets::changed(&db,work.project)?;
                db.commit()?;
            }
            return Ok(());
        }
        db.execute("INSERT INTO project_release_returns(release_id,error,retry_after_ms) VALUES($1,$2,$3)
            ON CONFLICT(release_id) DO UPDATE SET error=excluded.error,retry_after_ms=excluded.retry_after_ms",
            params![release.to_string(),message,crate::unix_ms().saturating_add(60_000)])?;
        if previous.and_then(|(_,error)|error).as_deref()!=Some(&message) {
            super::releases::append_return_log(&db,release,
                &format!("\nRelease-Rückführung wartet: {message}. Der Runner versucht die Rückführung automatisch erneut; das Deployment wird nicht wiederholt.\n"))?;
            super::sync_targets::changed(&db,work.project)?;
        }
        db.commit()?;
        Ok(())
    }
}

#[test]
fn stateless_release_return_recovers_completed_history_without_replaying_deployment() {
    let pending=pending_query();
    assert!(pending.contains("r.runner_id=$1"));
    assert!(pending.contains("r.status='succeeded'"));
    assert!(pending.contains("r.status='failed' AND r.checkout_dirty IS NOT NULL"));
    assert!(pending.contains("result.release_id IS NULL OR result.error IS NOT NULL OR NOT result.tags_returned"));
    assert!(pending.contains("result.retry_after_ms"));
    assert!(!pending.contains("registration"));
    assert!(!pending.contains("started_ms>"));
    assert!(!pending.contains("active=1"));
    assert!(pending.contains(RETURNABLE) && deadline_query().contains(RETURNABLE));
    assert!(deadline_query().contains("min(result.retry_after_ms)"));
    assert!(deadline_query().contains("result.retry_after_ms>$2"));
    assert!(require_descendant(true).is_ok());
    assert!(require_descendant(false).is_err());
    let oid="a".repeat(40);
    assert!(!needs_integration(&oid,&oid),"Unchanged release checkouts must not enqueue validation or integration");
    assert!(needs_integration(&oid,&"b".repeat(40)),"The generated version commit must enter the regular integration pipeline");
    assert!(require_same_result(&oid,&oid).is_ok(),"A lost response must replay the same receipt");
    assert!(matches!(require_same_result(&oid,&"b".repeat(40)),Err(StoreError::RequestConflict)),
        "A release cannot be rebound to a second result after admission");
    let schema=include_str!("../../postgres/149_release_returns.sql");
    assert!(schema.contains("PRIMARY KEY REFERENCES project_releases"));
    assert!(schema.contains("UNIQUE REFERENCES project_integrations"));
    for duplicate in ["oid text","status text","project_id text"] {assert!(!schema.contains(duplicate));}
}
