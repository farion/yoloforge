use super::*;
use tokio_postgres::error::SqlState;

pub(super) fn sql_is_bug(code: &SqlState) -> bool {
    // Syntax/type/schema errors and PostgreSQL's internal-error class require
    // a software/schema fix, unlike connection loss, locks or invalid input.
    *code != SqlState::INSUFFICIENT_PRIVILEGE
        && (code.code().starts_with("42") || code.code().starts_with("XX"))
}

impl StoreError {
    fn bug_detail(&self) -> Option<String> {
        match self {
            Self::DatabaseBug { code, message } => Some(format!(
                "Bug erkannt: PostgreSQL {code}: {message}. \
                 Die Factory kann die Integrationsprüfung nicht starten. \
                 Der Softwarefehler muss behoben werden; die Wiederaufnahme erfolgt automatisch."
            )),
            _ => None,
        }
    }
}

impl Store {
    pub(super) fn report_validation_queue_bug(&self, error: &StoreError) {
        let Some(detail) = error.bug_detail() else {
            return;
        };
        // The failed business transaction has already rolled back. Publish the
        // failure through the existing ticket/event mechanism, not that abort.
        let report = || -> Result<()> {
            let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
            let tx = connection.transaction()?;
            // A broken shared allocation query blocks the whole queue, not
            // just its first Intent. Keep execution budgets and runs intact.
            let affected = tx
                .prepare(
                    "SELECT i.project_id,i.sequence FROM project_validation_runs v
                     JOIN project_integration_check_runs owned ON owned.id=v.id
                     JOIN project_integrations i ON i.sequence=owned.owner_integration
                     JOIN active_projects p ON p.id=i.project_id
                     WHERE v.state='queued' AND i.status='proposed'
                     AND i.source LIKE 'intent/%' AND NOT p.paused
                     ORDER BY v.sequence,i.sequence FOR UPDATE OF v SKIP LOCKED",
                )?
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, u64>(1)?))
                })?
                .collect::<pg::Result<Vec<_>>>()?;
            for (project, integration) in affected {
                intent_state::integration_bug(
                    &tx,
                    project.parse().map_err(|_| StoreError::Internal)?,
                    integration,
                    &detail,
                )?;
            }
            tx.commit()?;
            Ok(())
        };
        if let Err(report_error) = report() {
            eprintln!("Could not publish integration bug: {report_error:?}; original: {error:?}");
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/failures_tests.rs"]
mod tests;
