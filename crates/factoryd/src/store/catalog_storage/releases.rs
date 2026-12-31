use super::*;

pub(super) fn release_status_str(status: ReleaseStatus) -> &'static str {
    match status {
        ReleaseStatus::Running => "running",
        ReleaseStatus::Succeeded => "succeeded",
        ReleaseStatus::Failed => "failed",
        ReleaseStatus::Cancelled => "cancelled",
    }
}

pub(super) fn read_release_status(raw: &str) -> pg::Result<ReleaseStatus> {
    match raw {
        "running" => Ok(ReleaseStatus::Running),
        "succeeded" => Ok(ReleaseStatus::Succeeded),
        "failed" => Ok(ReleaseStatus::Failed),
        "cancelled" => Ok(ReleaseStatus::Cancelled),
        _ => Err(pg::Error::Conversion),
    }
}

fn write_release_attributes(
    tx: &Transaction<'_>,
    release_id: RequestId,
    attrs: &ReleaseValues,
) -> Result<()> {
    for (key, value) in attrs {
        let (kind, b, i, u, f, t) = match value {
            serde_json::Value::Bool(v) => ("bool", Some(*v), None, None, None, None),
            serde_json::Value::Number(n) => {
                if let Some(v) = n.as_i64() {
                    ("int", None, Some(v), None, None, None)
                } else if let Some(v) = n.as_u64() {
                    ("uint", None, None, Some(v), None, None)
                } else if let Some(v) = n.as_f64() {
                    ("float", None, None, None, Some(v), None)
                } else {
                    return Err(StoreError::Invalid("Invalid release attribute number"));
                }
            }
            serde_json::Value::String(s) => ("text", None, None, None, None, Some(s.clone())),
            _ => return Err(StoreError::Invalid("Unsupported release attribute type")),
        };
        tx.execute(
            "INSERT INTO project_release_attributes(release_id,attr_key,value_kind,bool_value,int_value,uint_value,float_value,text_value)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            params![release_id.to_string(), key, kind, b, i, u, f, t],
        )?;
    }
    Ok(())
}

pub(super) fn load_release_attributes(
    db: &Connection,
    ids: Vec<String>,
) -> Result<BTreeMap<String, ReleaseValues>> {
    let mut map = BTreeMap::<String, ReleaseValues>::new();
    if ids.is_empty() {
        return Ok(map);
    }
    let mut stmt = db.prepare(
        "SELECT release_id,attr_key,value_kind,bool_value,int_value,uint_value::text AS uint_value,float_value,text_value
         FROM project_release_attributes WHERE release_id=ANY($1::text[]) ORDER BY release_id,attr_key",
    )?;
    for row in stmt.query_map([ids], |row| {
        let val = match row.get::<_, String>("value_kind")?.as_str() {
            "bool" => serde_json::Value::Bool(row.get("bool_value")?),
            "int" => serde_json::Value::Number(row.get::<_, i64>("int_value")?.into()),
            "uint" => serde_json::Value::Number(num(row, "uint_value")?.into()),
            "float" => serde_json::Number::from_f64(row.get("float_value")?)
                .map(serde_json::Value::Number)
                .ok_or(pg::Error::Conversion)?,
            "text" => serde_json::Value::String(row.get("text_value")?),
            _ => return Err(pg::Error::Conversion),
        };
        Ok((
            row.get::<_, String>("release_id")?,
            row.get::<_, String>("attr_key")?,
            val,
        ))
    })? {
        let (rel, key, val) = row?;
        map.entry(rel).or_default().insert(key, val);
    }
    Ok(map)
}

pub(in super::super) fn query_releases(
    db: &Connection,
    predicate: &str,
    values: impl pg::Params,
) -> Result<Vec<(Release, String, bool)>> {
    release_projection(db, predicate, values, true)
}

pub(in super::super) fn release_metadata(
    db: &Connection,
    predicate: &str,
    values: impl pg::Params,
) -> Result<Vec<Release>> {
    Ok(release_projection(db, predicate, values, false)?
        .into_iter()
        .map(|(release, _, _)| release)
        .collect())
}

pub(super) fn release_projection(
    db: &Connection,
    predicate: &str,
    values: impl pg::Params,
    detail: bool,
) -> Result<Vec<(Release, String, bool)>> {
    let tag = if detail { "NULL::text" } else { "reported_tag" };
    let log = if detail { "log" } else { "''::text AS log" };
    let mut stmt = db.prepare(&format!(
        "SELECT id,project_id,runner_id,status,started_ms::text AS started_ms,finished_ms::text AS finished_ms,script,
            checkout_commit,checkout_dirty,{log},{tag} AS tag,active<>0 AS is_active,cancelled<>0 AS is_cancelled
         FROM project_releases {predicate}"
    ))?;
    let mut items = stmt
        .query_map(values, |row| {
            let status = read_release_status(&row.get::<_, String>("status")?)?;
            let active: bool = row.get("is_active")?;
            let cancelled: bool = row.get("is_cancelled")?;
            Ok((
                Release {
                    id: id(row, "id")?,
                    project: id(row, "project_id")?,
                    runner: id(row, "runner_id")?,
                    status,
                    cancel_requested: status == ReleaseStatus::Running && active && cancelled,
                    started_unix_ms: num(row, "started_ms")?,
                    finished_unix_ms: opt_id(row, "finished_ms")?,
                    script: row.get("script")?,
                    checkout_commit: row.get("checkout_commit")?,
                    checkout_dirty: row.get("checkout_dirty")?,
                    tag: row.get("tag")?,
                    attributes: BTreeMap::new(),
                },
                row.get::<_, String>("log")?,
                cancelled,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = items
        .iter()
        .map(|(r, _, _)| r.id.to_string())
        .collect::<Vec<_>>();
    let mut attrs = load_release_attributes(db, ids)?;
    for (r, _, _) in &mut items {
        if let Some(a) = attrs.remove(&r.id.to_string()) {
            r.attributes = a;
        }
    }
    Ok(items)
}

pub(in super::super) fn insert_release(
    tx: &Transaction<'_>,
    registration: RegistrationId,
    lease_until: u64,
    run: &Release,
) -> Result<()> {
    tx.execute(
        "INSERT INTO project_releases(id,project_id,registration,runner_id,status,active,cancelled,lease_until,started_ms,script,checkout_commit,checkout_dirty,log)
         VALUES($1,$2,$3,$4,$5,1,0,$6,$7,$8,$9,$10,'')",
        params![
            run.id.to_string(),
            run.project.to_string(),
            registration.to_string(),
            run.runner.to_string(),
            release_status_str(run.status),
            lease_until,
            run.started_unix_ms,
            run.script,
            run.checkout_commit,
            run.checkout_dirty,
        ],
    )?;
    // The manifest inputs belong to admission. Progress, cancellation and
    // return-log updates never change the submitted release parameters.
    write_release_attributes(tx, run.id, &run.attributes)
}

pub(in super::super) fn update_release_row(
    tx: &Transaction<'_>,
    active: bool,
    lease_until: u64,
    run: &Release,
    log: &str,
) -> Result<()> {
    tx.execute(
        "UPDATE project_releases SET active=$1,lease_until=$2,status=$3,checkout_commit=$4,checkout_dirty=$5,log=$6,finished_ms=COALESCE(finished_ms,$8) WHERE id=$7",
        params![
            i64::from(active),
            lease_until,
            release_status_str(run.status),
            run.checkout_commit,
            run.checkout_dirty,
            log,
            run.id.to_string(),
            run.finished_unix_ms,
        ],
    )?;
    Ok(())
}
