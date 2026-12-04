//! Primary, typed scheduler configuration and ordered runner relationships.
use super::*;
use std::collections::BTreeMap;

fn legacy(raw: &str) -> anyhow::Result<SchedulerPolicy> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let object = value.as_object().ok_or_else(|| anyhow::anyhow!("Expected a scheduler policy object"))?;
    anyhow::ensure!(object.keys().all(|key| [
        "project_id", "revision", "enabled", "runner_ids", "max_parallel",
    ].contains(&key.as_str())), "Legacy scheduler policy has unmodeled fields; migration would lose data");
    Ok(serde_json::from_value(value)?)
}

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

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_scheduler.sql"))?;
    let mut after = 0u64;
    loop {
        let mut statement = tx.prepare("SELECT rowid,project_id,data FROM scheduler_policies
            WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows = statement.query_map([after], |row| Ok((
            row.get::<_,u64>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,
        )))?.collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() { break; }
        for (rowid,project,raw) in rows {
            let policy = legacy(&raw).map_err(|error|
                anyhow::anyhow!("Scheduler policy migration blocked at row {rowid}: {error}"))?;
            anyhow::ensure!(policy.project_id.to_string()==project,
                "Scheduler policy migration blocked: identity mismatch at row {rowid}");
            save(tx,&policy).map_err(|error|
                anyhow::anyhow!("Scheduler policy migration write failed at row {rowid}: {error:?}"))?;
            let restored = load(tx,policy.project_id).map_err(|error|
                anyhow::anyhow!("Scheduler policy migration readback failed at row {rowid}: {error:?}"))?;
            anyhow::ensure!(restored==Some(policy),
                "Scheduler policy migration blocked: relational round-trip differs at row {rowid}");
            after = rowid;
        }
    }
    tx.execute_batch("ALTER TABLE scheduler_policies ALTER COLUMN revision SET NOT NULL,
        ALTER COLUMN enabled SET NOT NULL,ALTER COLUMN max_parallel SET NOT NULL,DROP COLUMN data")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_database() -> Connection {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE scheduler_policies (
            rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
            project_id text COLLATE \"C\" PRIMARY KEY,
            data text NOT NULL CONSTRAINT scheduler_policies_data_check CHECK(data IS JSON))").unwrap();
        db
    }

    #[test]
    fn stateless_scheduler_policy_decoder_preserves_runner_order_and_empty_automatic_mapping() {
        let project = ProjectId::new();
        let first = RunnerId::new();
        let second = RunnerId::new();
        let raw = serde_json::json!({"project_id":project,"revision":7,"enabled":true,
            "runner_ids":[second,first,second],"max_parallel":3});
        let policy = legacy(&raw.to_string()).unwrap();
        assert_eq!(policy.runner_ids,vec![second,first,second]);
        assert_eq!(policy.revision,Revision(7));
        let mut automatic = raw;
        automatic["runner_ids"] = serde_json::json!([]);
        assert!(legacy(&automatic.to_string()).unwrap().runner_ids.is_empty());
        automatic["remaining_starts"] = serde_json::json!(4);
        assert!(legacy(&automatic.to_string()).is_err(),"Never discard unmodeled legacy attributes");
    }

    // Compile-only until database test execution is explicitly authorized.
    #[test]
    fn scheduler_policy_migration_preserves_primary_identity_and_ordered_relationships() {
        let mut db=legacy_database();
        let first=RunnerId::new();
        let second=RunnerId::new();
        let policies=[
            SchedulerPolicy {project_id:ProjectId::new(),revision:Revision(9),enabled:true,
                runner_ids:vec![second,first,second],max_parallel:3},
            SchedulerPolicy {project_id:ProjectId::new(),revision:Revision(2),enabled:false,
                runner_ids:vec![],max_parallel:1},
        ];
        for (index,policy) in policies.iter().enumerate() {
            db.execute("INSERT INTO scheduler_policies(rowid,project_id,data) VALUES($1,$2,$3)",
                params![index+41,policy.project_id.to_string(),serde_json::to_string(policy).unwrap()]).unwrap();
        }
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(query(&db,"ORDER BY p.rowid",[]).unwrap(),policies);
        assert_eq!(load(&db,policies[0].project_id).unwrap(),Some(policies[0].clone()));
        assert_eq!(load(&db,ProjectId::new()).unwrap(),None);
        let identity:u64=db.query_row("SELECT rowid FROM scheduler_policies WHERE project_id=$1",
            [policies[0].project_id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(identity,41);
        let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
            WHERE table_schema=current_schema() AND table_name='scheduler_policies' AND column_name='data'",
            [],|r|r.get(0)).unwrap();
        assert_eq!(legacy_columns,0);
        let mut changed=policies[0].clone();
        changed.revision=Revision(10);
        changed.runner_ids=vec![first,second];
        let tx=db.transaction().unwrap();
        save(&tx,&changed).unwrap();
        tx.commit().unwrap();
        assert_eq!(load(&db,changed.project_id).unwrap(),Some(changed));
        assert_eq!(load(&db,policies[1].project_id).unwrap(),Some(policies[1].clone()));
    }

    #[test]
    fn scheduler_policy_migration_rolls_back_unmodeled_fields_or_identity_mismatch() {
        for unknown in [false,true] {
            let mut db=legacy_database();
            let project=ProjectId::new();
            let mut original=serde_json::json!({"project_id":project,"revision":3,"enabled":true,
                "runner_ids":[],"max_parallel":1});
            if unknown { original["unmodeled"]=serde_json::json!({"must":"survive"}); }
            else { original["project_id"]=serde_json::json!(ProjectId::new()); }
            let original=original.to_string();
            db.execute("INSERT INTO scheduler_policies(project_id,data) VALUES($1,$2)",
                params![project.to_string(),original]).unwrap();
            {
                let tx=db.transaction().unwrap();
                assert!(migrate(&tx).is_err());
            }
            let restored:String=db.query_row("SELECT data FROM scheduler_policies WHERE project_id=$1",
                [project.to_string()],|r|r.get(0)).unwrap();
            assert_eq!(restored,original);
            let typed_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
                WHERE table_schema=current_schema() AND table_name='scheduler_policies'
                    AND column_name IN ('revision','enabled','max_parallel')",[],|r|r.get(0)).unwrap();
            assert_eq!(typed_columns,0,"The failed migration must roll back its DDL too");
        }
    }
}
