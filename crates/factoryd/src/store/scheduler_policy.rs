//! Primary, typed scheduler configuration and ordered runner relationships.
use super::*;

pub(super) fn save(tx: &Transaction<'_>, value: &SchedulerPolicy) -> Result<()> {
    tx.execute(
        "INSERT INTO scheduler_policies(project_id,revision,enabled,max_parallel)
        VALUES($1,$2,$3,$4) ON CONFLICT(project_id) DO UPDATE SET
        revision=EXCLUDED.revision,enabled=EXCLUDED.enabled,max_parallel=EXCLUDED.max_parallel",
        params![
            value.project_id.to_string(),
            value.revision.0,
            value.enabled,
            value.max_parallel
        ],
    )?;
    tx.execute(
        "DELETE FROM scheduler_policy_runners WHERE project_id=$1",
        [value.project_id.to_string()],
    )?;
    for (position, runner) in value.runner_ids.iter().enumerate() {
        tx.execute(
            "INSERT INTO scheduler_policy_runners(project_id,position,runner_id) VALUES($1,$2,$3)",
            params![value.project_id.to_string(), position, runner.to_string()],
        )?;
    }
    Ok(())
}

/// Only an explicit reorder replaces admission order; background configuration
/// changes must not overwrite it with an earlier policy snapshot.
pub(super) fn save_order(tx: &Transaction<'_>, value: &SchedulerPolicy) -> Result<()> {
    tx.execute(
        "DELETE FROM scheduler_policy_intents WHERE project_id=$1",
        [value.project_id.to_string()],
    )?;
    for (position, intent) in value.intent_order.iter().enumerate() {
        tx.execute(
            "INSERT INTO scheduler_policy_intents(project_id,position,ticket_id) VALUES($1,$2,$3)",
            params![value.project_id.to_string(), position, intent.to_string()],
        )?;
    }
    Ok(())
}

/// The suffix is internal SQL, with all caller values bound as parameters.
/// Read each policy and its ordered runner selection in one snapshot.
pub(super) fn query(
    db: &Connection,
    suffix: &str,
    values: impl pg::Params,
) -> Result<Vec<SchedulerPolicy>> {
    let mut statement = db.prepare(&format!(
        "SELECT p.project_id,p.revision,p.enabled,p.max_parallel,
        ARRAY(SELECT r.runner_id FROM scheduler_policy_runners r
              WHERE r.project_id=p.project_id ORDER BY r.position) AS runner_ids,
        ARRAY(SELECT q.ticket_id FROM scheduler_policy_intents q
              WHERE q.project_id=p.project_id ORDER BY q.position) AS intent_order
        FROM scheduler_policies p {suffix}"
    ))?;
    let policies = statement
        .query_map(values, |row| {
            Ok(SchedulerPolicy {
                project_id: row
                    .get::<_, String>("project_id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                revision: Revision(row.get("revision")?),
                enabled: row.get("enabled")?,
                max_parallel: row.get("max_parallel")?,
                intent_order: row
                    .get::<_, Vec<String>>("intent_order")?
                    .into_iter()
                    .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
                    .collect::<pg::Result<_>>()?,
                runner_ids: row
                    .get::<_, Vec<String>>("runner_ids")?
                    .into_iter()
                    .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
                    .collect::<pg::Result<_>>()?,
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(policies)
}

pub(super) fn load(db: &Connection, project: ProjectId) -> Result<Option<SchedulerPolicy>> {
    Ok(query(db, "WHERE p.project_id=$1", [project.to_string()])?.pop())
}
