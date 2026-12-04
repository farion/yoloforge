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
mod tests {
    use super::*;

    fn example() -> SupervisorPolicy {
        SupervisorPolicy {project_id:ProjectId::new(),stream_id:StreamId::new(),revision:Revision(u64::MAX),
            enabled:true,remaining_evaluations:u32::MAX,interval_seconds:u32::MAX,next_unix_ms:u64::MAX}
    }

    #[test]
    fn stateless_supervisor_policy_keeps_exact_limits_and_rejects_unmodeled_fields() {
        let value=example();
        assert_eq!(legacy(&serde_json::to_string(&value).unwrap()).unwrap(),value);
        let mut raw=serde_json::to_value(value).unwrap();
        raw["unmodeled"]=serde_json::json!({"retain":"original"});
        assert!(legacy(&raw.to_string()).is_err());
        for forbidden in ["json","data","*"] {assert!(!COLUMNS.contains(forbidden));}
    }

    #[test]
    fn stateless_supervisor_tick_keeps_pending_work_even_when_policy_is_disabled_or_not_due() {
        assert!(ACTIONABLE.contains("(p.enabled AND p.remaining_evaluations>0 AND p.next_ms<=$1::numeric)"));
        assert!(ACTIONABLE.contains("OR EXISTS(SELECT 1 FROM supervisor_evaluations"));
        assert!(ACTIONABLE.contains("e.project_id=p.project_id AND e.resolved=0"));
        assert!(!ACTIONABLE.contains("json"));
        assert!(!ACTIONABLE.contains("e.data"));
    }

    fn legacy_database() -> Connection {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE supervisor_policies (
            rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,project_id text PRIMARY KEY,stream_id text UNIQUE NOT NULL,
            data text NOT NULL CONSTRAINT supervisor_policies_data_check CHECK(data IS JSON))").unwrap();
        db
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_supervisor_policy_preserves_identity_full_range_and_immutable_stream_binding() {
        let mut db=legacy_database();
        let value=example();
        db.execute("INSERT INTO supervisor_policies(rowid,project_id,stream_id,data) VALUES(41,$1,$2,$3)",
            params![value.project_id.to_string(),value.stream_id.to_string(),serde_json::to_string(&value).unwrap()]).unwrap();
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(load(&db,value.project_id).unwrap(),Some(value.clone()));
        assert_eq!(load(&db,ProjectId::new()).unwrap(),None);
        let rowid:u64=db.query_row("SELECT rowid FROM supervisor_policies WHERE project_id=$1",
            [value.project_id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(rowid,41);
        let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
            WHERE table_schema=current_schema() AND table_name='supervisor_policies' AND column_name='data'",[],|r|r.get(0)).unwrap();
        assert_eq!(legacy_columns,0);
        let mut moved=value.clone();
        moved.stream_id=StreamId::new();
        let tx=db.transaction().unwrap();
        assert!(matches!(save(&tx,&moved),Err(StoreError::WorkConflict)));
        assert_eq!(load(&tx,value.project_id).unwrap(),Some(value.clone()));
        let mut changed=value.clone();
        changed.enabled=false;
        changed.remaining_evaluations=0;
        save(&tx,&changed).unwrap();
        assert_eq!(load(&tx,value.project_id).unwrap(),Some(changed));
        tx.commit().unwrap();
    }

    #[test]
    fn relational_supervisor_selection_matches_due_and_pending_decision_matrix() {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        let sql=format!("WITH cases AS (SELECT n FROM generate_series(0,31) n),
            supervisor_policies AS (SELECT n AS rowid,
                '00000000-0000-0000-0000-'||lpad(n::text,12,'0') AS project_id,
                '10000000-0000-0000-0000-'||lpad(n::text,12,'0') AS stream_id,1::numeric AS revision,
                n&1<>0 AS enabled,CASE WHEN n&2<>0 THEN 1 ELSE 0 END AS remaining_evaluations,
                300 AS interval_seconds,CASE WHEN n&4<>0 THEN 10 ELSE 1000 END::numeric AS next_ms FROM cases),
            supervisor_evaluations AS (SELECT '00000000-0000-0000-0000-'||lpad(n::text,12,'0') AS project_id,
                CASE WHEN n&16<>0 THEN 1 ELSE 0 END AS resolved FROM cases WHERE n&8<>0)
            SELECT {COLUMNS} FROM supervisor_policies p {ACTIONABLE}");
        let mut statement=db.prepare(&sql).unwrap();
        let actual=statement.query_map([100],row).unwrap().collect::<pg::Result<Vec<_>>>().unwrap();
        let expected=(0..32).filter(|n|(n&1!=0 && n&2!=0 && n&4!=0) || (n&8!=0 && n&16==0))
            .map(|n|format!("00000000-0000-0000-0000-{n:012}").parse::<ProjectId>().unwrap()).collect::<Vec<_>>();
        assert_eq!(actual.iter().map(|value|value.project_id).collect::<Vec<_>>(),expected);
    }

    #[test]
    fn relational_supervisor_policy_migration_rolls_back_unknown_fields_and_identity_mismatch() {
        for mismatch in [false,true] {
            let mut db=legacy_database();
            let value=example();
            let mut raw=serde_json::to_value(&value).unwrap();
            if mismatch {raw["stream_id"]=serde_json::json!(StreamId::new());}
            else {raw["unmodeled"]=serde_json::json!({"retain":"original"});}
            let original=raw.to_string();
            db.execute("INSERT INTO supervisor_policies(project_id,stream_id,data) VALUES($1,$2,$3)",
                params![value.project_id.to_string(),value.stream_id.to_string(),original]).unwrap();
            {
                let tx=db.transaction().unwrap();
                assert!(migrate(&tx).is_err());
            }
            let restored:String=db.query_row("SELECT data FROM supervisor_policies WHERE project_id=$1",
                [value.project_id.to_string()],|r|r.get(0)).unwrap();
            assert_eq!(restored,original);
        }
    }
}
