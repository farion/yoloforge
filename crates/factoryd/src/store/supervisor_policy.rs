//! Primary supervisor settings, not evaluation journals or a JSON projection.
use super::*;

const COLUMNS: &str = "p.project_id,p.stream_id,p.revision::text AS revision,p.enabled,
    p.remaining_evaluations,p.interval_seconds,p.next_ms::text AS next_ms";
pub(super) const ACTIONABLE: &str = "WHERE
    (p.enabled AND p.remaining_evaluations>0 AND p.next_ms<=$1::numeric)
    OR EXISTS(SELECT 1 FROM supervisor_evaluations e WHERE e.project_id=p.project_id AND e.resolved=0)
    ORDER BY p.rowid NULLS FIRST,p.project_id";

fn legacy(raw: &str) -> anyhow::Result<SupervisorPolicy> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    let fields=value.as_object().ok_or_else(||anyhow::anyhow!("Expected a supervisor policy object"))?;
    anyhow::ensure!(fields.keys().all(|key|["project_id","stream_id","revision","enabled",
        "remaining_evaluations","interval_seconds","next_unix_ms"].contains(&key.as_str())),
        "Legacy supervisor policy contains unmodeled attributes; migration would lose data");
    Ok(serde_json::from_value(value)?)
}

fn row(row: &pg::Row) -> pg::Result<SupervisorPolicy> {
    Ok(SupervisorPolicy {
        project_id:row.get::<_,String>("project_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        stream_id:row.get::<_,String>("stream_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        revision:Revision(row.get::<_,String>("revision")?.parse().map_err(|_|pg::Error::Conversion)?),
        enabled:row.get("enabled")?,remaining_evaluations:row.get("remaining_evaluations")?,
        interval_seconds:row.get("interval_seconds")?,
        next_unix_ms:row.get::<_,String>("next_ms")?.parse().map_err(|_|pg::Error::Conversion)?,
    })
}

pub(super) fn query(db: &Connection,suffix: &str,values: impl pg::Params) -> Result<Vec<SupervisorPolicy>> {
    let mut statement=db.prepare(&format!("SELECT {COLUMNS} FROM supervisor_policies p {suffix}"))?;
    Ok(statement.query_map(values,row)?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn load(db: &Connection,id: ProjectId) -> Result<Option<SupervisorPolicy>> {
    Ok(query(db,"WHERE p.project_id=$1",[id.to_string()])?.pop())
}

fn values(value: &SupervisorPolicy) -> Vec<pg::Value> {
    params![value.project_id.to_string(),value.stream_id.to_string(),value.revision.0,value.enabled,
        value.remaining_evaluations,value.interval_seconds,value.next_unix_ms]
}

pub(super) fn save(tx: &Transaction<'_>,value: &SupervisorPolicy) -> Result<()> {
    let changed=tx.execute("INSERT INTO supervisor_policies(project_id,stream_id,revision,enabled,
        remaining_evaluations,interval_seconds,next_ms) VALUES($1,$2,$3,$4,$5,$6,$7)
        ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision,enabled=EXCLUDED.enabled,
        remaining_evaluations=EXCLUDED.remaining_evaluations,interval_seconds=EXCLUDED.interval_seconds,
        next_ms=EXCLUDED.next_ms WHERE supervisor_policies.stream_id=EXCLUDED.stream_id",values(value))?;
    if changed!=1 {return Err(StoreError::WorkConflict);}
    Ok(())
}

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_supervisor.sql"))?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,project_id,stream_id,data FROM supervisor_policies
            WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?,
            row.get::<_,String>(2)?,row.get::<_,String>(3)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {break;}
        for (rowid,project,stream,raw) in rows {
            let value=legacy(&raw).map_err(|error|
                anyhow::anyhow!("Supervisor policy migration blocked at row {rowid}: {error}"))?;
            anyhow::ensure!(value.project_id.to_string()==project && value.stream_id.to_string()==stream,
                "Supervisor policy migration blocked: identity mismatch at row {rowid}");
            save(tx,&value).map_err(|error|anyhow::anyhow!("Supervisor policy migration write failed: {error:?}"))?;
            anyhow::ensure!(load(tx,value.project_id).map_err(|e|anyhow::anyhow!("{e:?}"))?==Some(value),
                "Supervisor policy migration blocked: relational round-trip differs at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE supervisor_policies ALTER COLUMN revision SET NOT NULL,
        ALTER COLUMN enabled SET NOT NULL,ALTER COLUMN remaining_evaluations SET NOT NULL,
        ALTER COLUMN interval_seconds SET NOT NULL,ALTER COLUMN next_ms SET NOT NULL,DROP COLUMN data")?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/supervisor_policy/tests.rs"]
mod tests;
