//! Read-only Chat status from integration and real local-checkout receipts.
use super::*;
use factory_protocol::directs::{ChatCheckoutReport, ChatCheckoutStatus, Direct};
use std::collections::BTreeMap;

// The integration indexes use the database collation, whereas stream IDs
// use C. Separate the two indexed probes to avoid scanning project history.
fn integrated(project: &str) -> String {
    format!("EXISTS(SELECT 1 FROM project_integrations i
        WHERE i.project_id={project} COLLATE \"default\" AND i.oid=cs.oid AND i.status='integrated'
        UNION ALL SELECT 1 FROM project_integrations i
        WHERE i.project_id={project} COLLATE \"default\" AND i.result_oid=cs.oid AND i.status='integrated')")
}

pub(super) fn record_deliveries(db: &Transaction<'_>, project: ProjectId) -> Result<()> {
    let confirmed = integrated("s.project_id");
    db.execute(
        &format!(
            "INSERT INTO chat_checkout_deliveries(command_id,desktop_id,path)
        SELECT cs.command_id,t.desktop_id,t.path FROM chat_checkout_sync cs
        JOIN commands c ON c.id=cs.command_id JOIN streams s ON s.id=c.stream_id
        JOIN project_sync ps ON ps.project_id=s.project_id
        JOIN project_local_targets t ON t.project_id=s.project_id
        WHERE s.project_id=$1 AND {confirmed}
            AND t.phase='current' AND t.error IS NULL AND t.commit_oid=ps.head
        ON CONFLICT DO NOTHING"
        ),
        [project.to_string()],
    )?;
    Ok(())
}

impl Store {
    pub(crate) fn chat_delivery_pending(
        &self,
        project: ProjectId,
        desktop: RequestId,
    ) -> Result<bool> {
        let mut connection = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = connection.read_transaction()?;
        let confirmed = integrated("s.project_id");
        Ok(db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM chat_checkout_sync cs
            JOIN commands c ON c.id=cs.command_id JOIN streams s ON s.id=c.stream_id
            JOIN project_local_targets t ON t.project_id=s.project_id AND t.desktop_id=$2
            WHERE s.project_id=$1 AND {confirmed}
            AND NOT EXISTS(SELECT 1 FROM chat_checkout_deliveries receipt WHERE receipt.command_id=cs.command_id
                 AND receipt.desktop_id=t.desktop_id AND receipt.path=t.path))"),
            params![project.to_string(),desktop.to_string()],|r|r.get(0))?)
    }

    pub(crate) fn report_chat_checkout(
        &self,
        project: ProjectId,
        runner: RunnerId,
        input: ChatCheckoutReport,
    ) -> Result<()> {
        if input.commands.is_empty()
            || input.commands.len() > 1024
            || input.oid.as_deref().is_some_and(|oid| !valid_git_oid(oid))
            || input
                .error
                .as_ref()
                .is_some_and(|e| e.trim().is_empty() || e.len() > 16384)
        {
            return Err(StoreError::Invalid("Ungültige Chat-Synchronisierung"));
        }
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let mut changed = false;
        for id in input.commands {
            let command = super::command_storage::load(&db, id)?;
            let belongs: bool = db.query_row(
                "SELECT project_id=$2 FROM streams WHERE id=$1",
                params![command.stream_id.to_string(), project.to_string()],
                |r| r.get(0),
            )?;
            if command.runner_id != runner
                || !belongs
                || !factory_protocol::directs::is_chat(&command)
            {
                return Err(StoreError::WorkConflict);
            }
            changed |= db.execute("INSERT INTO chat_checkout_sync(command_id,oid,error) VALUES($1,$2,$3)
                ON CONFLICT(command_id) DO UPDATE SET oid=COALESCE(chat_checkout_sync.oid,excluded.oid),error=excluded.error
                WHERE (COALESCE(chat_checkout_sync.oid,excluded.oid),excluded.error)
                    IS DISTINCT FROM (chat_checkout_sync.oid,chat_checkout_sync.error)",
                params![id.to_string(),input.oid,input.error])?>0;
        }
        record_deliveries(&db, project)?;
        if changed {
            super::sync_targets::changed(&db, project)?;
        }
        db.commit()?;
        Ok(())
    }
}

pub(super) fn project_status(db: &Connection, directs: &mut [Direct]) -> Result<()> {
    let ids = directs.iter().map(|d| d.id.to_string()).collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(());
    }
    let confirmed = integrated("d.project_id");
    let rows=db.prepare(&format!("SELECT d.id,{confirmed},
        (SELECT count(*) FROM project_local_targets t WHERE t.project_id=d.project_id),
        (SELECT count(*) FROM project_local_targets t WHERE t.project_id=d.project_id
            AND EXISTS(SELECT 1 FROM chat_checkout_deliveries receipt
                WHERE receipt.command_id=cs.command_id AND receipt.desktop_id=t.desktop_id AND receipt.path=t.path)),
        COALESCE(cs.error,rc.error,(SELECT t.name || ': ' || t.error FROM project_local_targets t
            WHERE t.project_id=d.project_id AND t.error IS NOT NULL ORDER BY t.desktop_id LIMIT 1)),
        (SELECT i.sequence FROM project_integrations i WHERE i.project_id=d.project_id COLLATE \"default\"
            AND i.oid=cs.oid AND i.status<>'integrated' AND i.processing_failed ORDER BY i.sequence DESC LIMIT 1)
        FROM directs d JOIN LATERAL (
            SELECT cs.* ,c.runner_id FROM chat_checkout_sync cs JOIN commands c ON c.id=cs.command_id
            WHERE c.stream_id=d.stream_id ORDER BY c.rowid DESC LIMIT 1
        ) cs ON true
        LEFT JOIN project_runner_checkouts rc ON rc.project_id=d.project_id AND rc.runner_id=cs.runner_id
        WHERE d.id=ANY($1::text[])"))?.query_map([ids],|r|Ok((r.get::<_,String>(0)?,
            (r.get::<_,bool>(1)?,r.get::<_,u64>(2)?,r.get::<_,u64>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<u64>>(5)?))))?
        .collect::<pg::Result<BTreeMap<_,_>>>()?;
    for direct in directs {
        if let Some((integrated, targets, delivered, error, failed)) =
            rows.get(&direct.id.to_string())
        {
            let mut error = error.clone();
            if !*integrated && error.is_none() {
                if let Some(failed) = failed {
                    error =
                        super::git_journal::integration_failure(db, direct.project_id, *failed, 0)?;
                }
            }
            direct.checkout_sync = Some(ChatCheckoutStatus::from_receipts(
                *integrated,
                *targets,
                *delivered,
                error,
            ));
        }
    }
    Ok(())
}
