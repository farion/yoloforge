//! Primary supervisor settings, not evaluation journals or a JSON projection.
use super::*;

const COLUMNS: &str = "p.project_id,p.stream_id,p.revision::text AS revision,p.enabled,
    p.remaining_evaluations,p.interval_seconds,p.next_ms::text AS next_ms";
pub(super) const ACTIONABLE: &str = "WHERE
    (p.enabled AND p.remaining_evaluations>0 AND p.next_ms<=$1::numeric)
    OR EXISTS(SELECT 1 FROM supervisor_evaluations e WHERE e.project_id=p.project_id AND e.resolved=0)
    ORDER BY p.rowid NULLS FIRST,p.project_id";

fn row(row: &pg::Row) -> pg::Result<SupervisorPolicy> {
    Ok(SupervisorPolicy {
        project_id: row
            .get::<_, String>("project_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        stream_id: row
            .get::<_, String>("stream_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        revision: Revision(
            row.get::<_, String>("revision")?
                .parse()
                .map_err(|_| pg::Error::Conversion)?,
        ),
        enabled: row.get("enabled")?,
        remaining_evaluations: row.get("remaining_evaluations")?,
        interval_seconds: row.get("interval_seconds")?,
        next_unix_ms: row
            .get::<_, String>("next_ms")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
    })
}

pub(super) fn query(
    db: &Connection,
    suffix: &str,
    values: impl pg::Params,
) -> Result<Vec<SupervisorPolicy>> {
    let mut statement = db.prepare(&format!(
        "SELECT {COLUMNS} FROM supervisor_policies p {suffix}"
    ))?;
    Ok(statement
        .query_map(values, row)?
        .collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn load(db: &Connection, id: ProjectId) -> Result<Option<SupervisorPolicy>> {
    Ok(query(db, "WHERE p.project_id=$1", [id.to_string()])?.pop())
}

fn values(value: &SupervisorPolicy) -> Vec<pg::Value> {
    params![
        value.project_id.to_string(),
        value.stream_id.to_string(),
        value.revision.0,
        value.enabled,
        value.remaining_evaluations,
        value.interval_seconds,
        value.next_unix_ms
    ]
}

pub(super) fn save(tx: &Transaction<'_>, value: &SupervisorPolicy) -> Result<()> {
    let changed=tx.execute("INSERT INTO supervisor_policies(project_id,stream_id,revision,enabled,
        remaining_evaluations,interval_seconds,next_ms) VALUES($1,$2,$3,$4,$5,$6,$7)
        ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision,enabled=EXCLUDED.enabled,
        remaining_evaluations=EXCLUDED.remaining_evaluations,interval_seconds=EXCLUDED.interval_seconds,
        next_ms=EXCLUDED.next_ms WHERE supervisor_policies.stream_id=EXCLUDED.stream_id",values(value))?;
    if changed != 1 {
        return Err(StoreError::WorkConflict);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/supervisor_policy/tests.rs"]
mod tests;
