//! Primary, typed scheduler configuration and ordered runner relationships.
use super::*;
use std::collections::BTreeMap;


pub(super) fn save(tx: &Transaction<'_>, value: &SchedulerPolicy) -> Result<()> {
    tx.execute("INSERT INTO scheduler_policies(project_id,revision,enabled,max_parallel)
        VALUES($1,$2,$3,$4) ON CONFLICT(project_id) DO UPDATE SET
        revision=EXCLUDED.revision,enabled=EXCLUDED.enabled,max_parallel=EXCLUDED.max_parallel",
        params![value.project_id.to_string(),value.revision.0,value.enabled,value.max_parallel])?;
    tx.execute("DELETE FROM scheduler_policy_runners WHERE project_id=$1", [value.project_id.to_string()])?;
    for (position, runner) in value.runner_ids.iter().enumerate() {
        tx.execute("INSERT INTO scheduler_policy_runners(project_id,position,runner_id) VALUES($1,$2,$3)",
            params![value.project_id.to_string(),position,runner.to_string()])?;
    }
    Ok(())
}

/// The suffix is internal SQL, with all caller values bound as parameters.
/// Runner identities are loaded set-wise for only the selected configurations.
pub(super) fn query(db: &Connection, suffix: &str, values: impl pg::Params) -> Result<Vec<SchedulerPolicy>> {
    let mut statement = db.prepare(&format!("SELECT p.project_id,p.revision,p.enabled,p.max_parallel
        FROM scheduler_policies p {suffix}"))?;
    let mut policies = statement.query_map(values, |row| Ok(SchedulerPolicy {
        project_id: row.get::<_,String>("project_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        revision: Revision(row.get("revision")?),
        enabled: row.get("enabled")?,
        max_parallel: row.get("max_parallel")?,
        runner_ids: vec![],
    }))?.collect::<pg::Result<Vec<_>>>()?;
    if policies.is_empty() { return Ok(policies); }
    let positions = policies.iter().enumerate().map(|(index,policy)|
        (policy.project_id.to_string(), index)).collect::<BTreeMap<_,_>>();
    let mut statement = db.prepare("SELECT project_id,runner_id FROM scheduler_policy_runners
        WHERE project_id=ANY($1::text[]) ORDER BY project_id,position")?;
    for row in statement.query_map([positions.keys().cloned().collect::<Vec<_>>()],
        |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?)))? {
        let (project,runner) = row?;
        policies[*positions.get(&project).ok_or(StoreError::Internal)?].runner_ids
            .push(runner.parse().map_err(|_|StoreError::Internal)?);
    }
    Ok(policies)
}

pub(super) fn load(db: &Connection, project: ProjectId) -> Result<Option<SchedulerPolicy>> {
    Ok(query(db,"WHERE p.project_id=$1",[project.to_string()])?.pop())
}
