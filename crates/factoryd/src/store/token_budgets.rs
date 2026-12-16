use super::*;

fn legacy(raw: &str) -> anyhow::Result<TokenBudget> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    let object=value.as_object().ok_or_else(||anyhow::anyhow!("Expected a token budget object"))?;
    anyhow::ensure!(object.keys().all(|key|["project_id","revision","limits"].contains(&key.as_str())),
        "Legacy token budget contains unmodeled fields; migration would lose data");
    // TokenLimits already denies unknown fields, including nested attributes.
    Ok(serde_json::from_value(value)?)
}

fn budget_row(row: &pg::Row) -> pg::Result<TokenBudget> {
    let integer=|name|row.get::<_,Option<String>>(name)?
        .map(|value|value.parse::<u64>().map_err(|_|pg::Error::Conversion)).transpose();
    Ok(TokenBudget {
        project_id:row.get::<_,String>("project_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        revision:Revision(integer("revision")?.ok_or(pg::Error::Conversion)?),
        limits:TokenLimits {work:integer("work_limit")?,orchestration:integer("orchestration_limit")?,
            memory:integer("memory_limit")?},
    })
}

pub(super) fn query(db: &Connection,suffix: &str,values: impl pg::Params) -> Result<Vec<TokenBudget>> {
    query_with_error(db,suffix,values,StoreError::from)
}

fn query_with_error(db: &Connection,suffix: &str,values: impl pg::Params,
    error: fn(pg::Error)->StoreError) -> Result<Vec<TokenBudget>> {
    // Transport exact decimal scalars because the thin DB adapter's integer
    // decoder supports bigint, not PostgreSQL NUMERIC. Storage stays numeric;
    // there is no serialized record, floating-point conversion or text payload.
    let mut statement=db.prepare(&format!("SELECT project_id,revision::text AS revision,
        work_limit::text AS work_limit,orchestration_limit::text AS orchestration_limit,memory_limit::text AS memory_limit
        FROM token_budgets {suffix}")).map_err(error)?;
    statement.query_map(values,budget_row).map_err(error)?.collect::<pg::Result<Vec<_>>>().map_err(error)
}

fn save(tx: &Transaction<'_>,budget: &TokenBudget) -> Result<()> {
    tx.execute("INSERT INTO token_budgets(project_id,revision,work_limit,orchestration_limit,memory_limit)
        VALUES($1,$2,$3,$4,$5) ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision,
        work_limit=EXCLUDED.work_limit,orchestration_limit=EXCLUDED.orchestration_limit,memory_limit=EXCLUDED.memory_limit",
        params![budget.project_id.to_string(),budget.revision.0,budget.limits.work,
            budget.limits.orchestration,budget.limits.memory])?;
    Ok(())
}

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_token_budgets.sql"))?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,project_id,data FROM token_budgets
            WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,
            row.get::<_,String>(1)?,row.get::<_,String>(2)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {break;}
        for (rowid,project,raw) in rows {
            let budget=legacy(&raw).map_err(|error|
                anyhow::anyhow!("Token budget migration blocked at row {rowid}: {error}"))?;
            anyhow::ensure!(budget.project_id.to_string()==project,
                "Token budget migration blocked: identity mismatch at row {rowid}");
            save(tx,&budget).map_err(|error|
                anyhow::anyhow!("Token budget migration write failed at row {rowid}: {error:?}"))?;
            let restored=query(tx,"WHERE project_id=$1",[project]).map_err(|error|
                anyhow::anyhow!("Token budget migration readback failed at row {rowid}: {error:?}"))?;
            anyhow::ensure!(restored==vec![budget],
                "Token budget migration blocked: relational round-trip differs at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE token_budgets ALTER COLUMN revision SET NOT NULL,DROP COLUMN data")?;
    Ok(())
}

pub(super) fn budget_reason(reason: &str) -> bool {
    reason.starts_with("Token budget") || reason.starts_with("Project token limit")
}

pub(super) fn load(tx: &Transaction<'_>, id: ProjectId) -> Result<TokenBudget> {
    load_with_error(tx,id,StoreError::from)
}

pub(super) fn load_with_error(tx: &Transaction<'_>, id: ProjectId,
    error: fn(pg::Error)->StoreError) -> Result<TokenBudget> {
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
        [id.to_string()],
        |r| r.get(0),
    ).map_err(error)?;
    if !exists {
        return Err(StoreError::NotFound);
    }
    Ok(match query_with_error(tx,"WHERE project_id=$1",[id.to_string()],error)?.pop() {
        Some(budget) => budget,
        None => TokenBudget {
            project_id: id,
            revision: Revision(0),
            limits: TokenLimits::default(),
        },
    })
}

fn bucket(role: &str) -> &'static str {
    match role {
        "" | "work" => "work",
        "memorizer" | "orchestrator-memory" => "memory",
        _ => "orchestration",
    }
}
pub(super) fn admit(tx: &Transaction<'_>, id: ProjectId, role: &str) -> Result<()> {
    let budget = load(tx, id)?;
    let category = bucket(role);
    let limit = match category {
        "work" => budget.limits.work,
        "memory" => budget.limits.memory,
        _ => budget.limits.orchestration,
    };
    let Some(limit) = limit else {
        return Ok(());
    };
    let usage = super::usage::usage_in(tx, id)?;
    let mut used = 0u64;
    for group in usage.groups.iter().filter(|g| bucket(&g.role) == category) {
        if group.messages_missing_tokens > 0 {
            return Err(StoreError::Invalid(
                "Token budget: archived usage is incomplete",
            ));
        }
        used = used
            .checked_add(group.tokens.input)
            .and_then(|v| v.checked_add(group.tokens.output))
            .ok_or(StoreError::Invalid("Token budget total overflow"))?;
    }
    if used >= limit {
        return Err(StoreError::Invalid(
            "Project token limit reached; increase or disable this category's limit",
        ));
    }
    // Finished commands without final archives are unknown, never zero consumption.
    let mut stmt = tx.prepare("SELECT COALESCE(a.role,'') FROM commands c
        JOIN streams s ON s.id=c.stream_id
        LEFT JOIN command_agents a ON a.command_id=c.id
        LEFT JOIN archive_status st ON st.command_id=c.id
        WHERE s.project_id=$1 AND c.kind='run_agent' AND c.state IN ('succeeded','failed')
          AND NOT COALESCE(st.final_scan_complete,false)")?;
    for role in stmt.query_map([id.to_string()], |r| r.get::<_, String>(0))? {
        if bucket(&role?) == category {
            return Err(StoreError::Invalid(
                "Token budget: final archive missing for previous execution",
            ));
        }
    }
    Ok(())
}
impl Store {
    pub fn token_budget(&self, id: ProjectId) -> Result<TokenBudget> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        load(&tx, id)
    }
    pub fn set_token_budget(&self, id: ProjectId, body: SetTokenBudget) -> Result<TokenBudget> {
        self.mutate(body.request_id,&format!("project.token_budget/{id}"),&body,|tx| {
            let mut budget=load(tx,id)?;
            if budget.revision!=body.expected_revision {return Err(StoreError::RevisionConflict(budget.revision));}
            budget.revision.0=budget.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
            budget.limits=body.limits.clone();
            save(tx,&budget)?;
            event(tx,"project.token_budget",id.to_string(),&budget)?;
            Ok(budget)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_token_budget_migration_accepts_the_actual_legacy_schema_without_a_json_check() {
        let initial=include_str!("../../postgres/001_initial.sql");
        let table=initial.split("CREATE TABLE token_budgets(").nth(1).unwrap().split(';').next().unwrap();
        assert!(!table.contains("CHECK"));
        assert!(include_str!("../../postgres/071_relational_token_budgets.sql")
            .contains("DROP CONSTRAINT IF EXISTS token_budgets_data_check"));
    }

    #[test]
    fn stateless_token_budget_decoder_preserves_unsigned_limits_and_rejects_unmodeled_fields() {
        let mut value=serde_json::json!({"project_id":ProjectId::new(),"revision":u64::MAX,
            "limits":{"work":u64::MAX,"orchestration":null,"memory":0}});
        let budget=legacy(&value.to_string()).unwrap();
        assert_eq!(budget.revision,Revision(u64::MAX));
        assert_eq!(budget.limits,TokenLimits {work:Some(u64::MAX),orchestration:None,memory:Some(0)});
        value["limits"]["extra"]=serde_json::json!("must survive");
        assert!(legacy(&value.to_string()).is_err());
        value["limits"].as_object_mut().unwrap().remove("extra");
        value["extra"]=serde_json::json!("must survive");
        assert!(legacy(&value.to_string()).is_err());
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_token_budget_migration_keeps_exact_limits_and_removes_source_documents() {
        let mut db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE token_budgets (
            rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,project_id text PRIMARY KEY,
            data text NOT NULL)").unwrap();
        let budgets=[
            TokenBudget {project_id:ProjectId::new(),revision:Revision(u64::MAX),
                limits:TokenLimits {work:Some(u64::MAX),orchestration:None,memory:Some(0)}},
            TokenBudget {project_id:ProjectId::new(),revision:Revision(4),limits:TokenLimits::default()},
        ];
        for (index,budget) in budgets.iter().enumerate() {
            db.execute("INSERT INTO token_budgets(rowid,project_id,data) VALUES($1,$2,$3)",
                params![index+31,budget.project_id.to_string(),serde_json::to_string(budget).unwrap()]).unwrap();
        }
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(query(&db,"ORDER BY rowid",[]).unwrap(),budgets);
        assert_eq!(query(&db,"WHERE project_id=$1",[budgets[0].project_id.to_string()]).unwrap(),vec![budgets[0].clone()]);
        let rowid:u64=db.query_row("SELECT rowid FROM token_budgets WHERE project_id=$1",
            [budgets[0].project_id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(rowid,31);
        let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
            WHERE table_schema=current_schema() AND table_name='token_budgets' AND column_name='data'",
            [],|r|r.get(0)).unwrap();
        assert_eq!(legacy_columns,0);
    }

    #[test]
    fn relational_token_budget_migration_rolls_back_unknown_nested_data() {
        let mut db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE token_budgets (
            rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,project_id text PRIMARY KEY,
            data text NOT NULL CONSTRAINT token_budgets_data_check CHECK(data IS JSON))").unwrap();
        let project=ProjectId::new();
        let original=serde_json::json!({"project_id":project,"revision":3,
            "limits":{"work":0,"orchestration":null,"memory":null,"unmodeled":"retain"}}).to_string();
        db.execute("INSERT INTO token_budgets(project_id,data) VALUES($1,$2)",
            params![project.to_string(),original]).unwrap();
        {
            let tx=db.transaction().unwrap();
            assert!(migrate(&tx).is_err());
        }
        let restored:String=db.query_row("SELECT data FROM token_budgets WHERE project_id=$1",
            [project.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(restored,original);
    }
    #[test]
    fn categories_default_unlimited_and_revision_fenced_limits_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("budget.db");
        let store = Store::open_test(&path).unwrap();
        let project = store
            .create_project(CreateProject {
                logo: None,
                runner_mapping: None,
                key: None,
                request_id: RequestId::new(),
                name: "budget".into(),
                repository: "/repo".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        assert_eq!(
            store.token_budget(project.id).unwrap().limits,
            TokenLimits::default()
        );
        let body = SetTokenBudget {
            request_id: RequestId::new(),
            expected_revision: Revision(0),
            limits: TokenLimits {
                work: Some(0),
                orchestration: None,
                memory: Some(0),
            },
        };
        let saved = store.set_token_budget(project.id, body.clone()).unwrap();
        assert_eq!(
            store.set_token_budget(project.id, body.clone()).unwrap(),
            saved
        );
        assert!(store
            .set_token_budget(
                project.id,
                SetTokenBudget {
                    request_id: RequestId::new(),
                    ..body
                }
            )
            .is_err());
        drop(store);
        let store = Store::open_test(&path).unwrap();
        assert_eq!(store.token_budget(project.id).unwrap(), saved);
        let mut db = store.0.get().unwrap();
        let tx = db.transaction().unwrap();
        for role in ["", "work", "memorizer", "orchestrator-memory"] {
            assert!(admit(&tx, project.id, role).is_err());
        }
        for role in ["supervisor", "orchestrator", "orchestrator-question"] {
            assert!(admit(&tx, project.id, role).is_ok());
        }
    }
}
