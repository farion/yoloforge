//! Typed primary Git-sync storage. Runtime queries never reconstruct JSON.
use super::*;
use factory_protocol::project_sync as wire;
use std::collections::{BTreeMap,BTreeSet};

fn legacy(raw: &str) -> anyhow::Result<wire::State> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    let object=value.as_object().ok_or_else(||anyhow::anyhow!("Expected project sync state"))?;
    anyhow::ensure!(object.keys().all(|key|["head","conflict","revision","bootstrap_ms",
        "observed","replace","blocked","repairs"].contains(&key.as_str())),
        "Legacy project sync contains unmodeled attributes; migration would lose data");
    // Each map has a concrete domain value type. Unknown nested payloads fail
    // decoding; none is placed in a generic value/blob/payload column.
    Ok(serde_json::from_value(value)?)
}

pub(super) fn query(db: &Connection,suffix: &str,values: impl pg::Params) -> Result<BTreeMap<ProjectId,wire::State>> {
    let mut states=query_base(db,suffix,values)?;
    if !states.is_empty() {activity(db,&mut states)?;}
    Ok(states)
}

fn query_base(db: &Connection,suffix: &str,values: impl pg::Params) -> Result<BTreeMap<ProjectId,wire::State>> {
    let mut statement=db.prepare(&format!("SELECT p.project_id,p.head,p.revision::text AS revision,
        p.bootstrap_ms::text AS bootstrap_ms FROM project_sync p {suffix}"))?;
    let mut states=statement.query_map(values,|row|Ok((
        row.get::<_,String>("project_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        wire::State {head:row.get("head")?,
            revision:row.get::<_,String>("revision")?.parse().map_err(|_|pg::Error::Conversion)?,
            bootstrap_ms:row.get::<_,String>("bootstrap_ms")?.parse().map_err(|_|pg::Error::Conversion)?,
            ..Default::default()},
    )))?.collect::<pg::Result<BTreeMap<ProjectId,wire::State>>>()?;
    if states.is_empty() {return Ok(states);}
    let ids=params![states.keys().map(ToString::to_string).collect::<Vec<_>>()];
    let mut statement=db.prepare("SELECT project_id,source_key,observed_oid,replaced_oid
        FROM project_sync_sources WHERE project_id=ANY($1::text[]) ORDER BY project_id,source_key")?;
    for row in statement.query_map(ids.clone(),|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,
        row.get::<_,Option<String>>(2)?,row.get::<_,Option<String>>(3)?)))? {
        let (project,key,observed,replaced)=row?;
        let state=selected(&mut states,&project)?;
        if let Some(oid)=observed {state.observed.insert(key.clone(),oid);}
        if let Some(oid)=replaced {state.replace.insert(key,oid);}
    }
    let mut statement=db.prepare("SELECT project_id,oid FROM project_sync_conflicts
        WHERE project_id=ANY($1::text[]) ORDER BY project_id,position")?;
    for row in statement.query_map(ids.clone(),|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?)))? {
        let (project,oid)=row?;
        selected(&mut states,&project)?.conflict.push(oid);
    }
    let mut statement=db.prepare("SELECT project_id,runner_key,blocked_reason,repair_request
        FROM project_sync_runner_state WHERE project_id=ANY($1::text[]) ORDER BY project_id,runner_key")?;
    for row in statement.query_map(ids,|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,
        row.get::<_,Option<String>>(2)?,row.get::<_,Option<String>>(3)?)))? {
        let (project,key,blocked,repair)=row?;
        let state=selected(&mut states,&project)?;
        if let Some(reason)=blocked {state.blocked.insert(key.clone(),reason);}
        if let Some(request)=repair {state.repairs.insert(key,request.parse().map_err(|_|StoreError::Internal)?);}
    }
    Ok(states)
}

pub(super) fn requires_input(db: &Connection, project: ProjectId) -> Result<bool> {
    let mut statement = db.prepare(
        "SELECT DISTINCT COALESCE(e.blocker,CASE WHEN c.state='failed' THEN 'agent_failed' END)
         FROM factory_merger_executions e JOIN commands c ON c.id=e.command_id
         WHERE e.project_id=$1 AND (
             EXISTS(SELECT 1 FROM project_integrations i WHERE i.project_id=$1 AND i.status<>'integrated'
                  AND (i.merger_command=c.id OR i.merger_prepare=c.id)))
         UNION SELECT 'paused' WHERE EXISTS(SELECT 1 FROM projects p WHERE p.id=$1 AND p.paused
              AND EXISTS(SELECT 1 FROM project_integrations i WHERE i.project_id=$1 AND i.status<>'integrated'))
         UNION SELECT 'question' FROM questions q JOIN project_integrations i
              ON q.command_id=i.merger_command OR q.command_id=i.merger_prepare
              WHERE i.project_id=$1 AND i.status<>'integrated'
                  AND q.state IN ('pending','rejected') AND q.orchestration_note<>$2")?;
    let blockers = statement.query_map(params![project.to_string(), QUESTION_AUTOMATION_PENDING], |row| row.get::<_,Option<String>>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    if blockers.iter().flatten().any(|code| super::factory_merger::blocker_requires_input(code)) {
        return Ok(true);
    }
    let needs_merger: bool = db.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM project_integrations i WHERE i.project_id=$1
            AND (i.status='conflict' OR ({})))",super::project_integrations::FAILED_CANDIDATE),
        [project.to_string()], |row| row.get(0))?;
    if needs_merger {
        let available = super::models::role_selection(db, project, MERGER_ROLE).and_then(|selection| {
            if let Some(model) = &selection { super::models::require_available(db, model)?; }
            Ok(selection.is_some())
        });
        return match available {
            Ok(available) => Ok(!available),
            Err(StoreError::Invalid(_)) => Ok(true),
            Err(error) => Err(error),
        };
    }
    Ok(false)
}

fn activity(db: &Connection,states: &mut BTreeMap<ProjectId,wire::State>) -> Result<()> {
        let keys=states.keys().map(ToString::to_string).collect::<Vec<_>>();
        let now=super::super::unix_ms();
        let mut statement=db.prepare("SELECT i.project_id,COUNT(*),
            bool_or(i.processing_until_ms>$2 OR
                (c.state='accepted' AND ce.command_id IS NOT NULL AND ce.blocker IS NULL)
                OR (p.state='accepted' AND pe.command_id IS NOT NULL AND pe.blocker IS NULL)),
            bool_or(i.processing_failed OR ce.blocker IS NOT NULL OR pe.blocker IS NOT NULL
                OR (i.status='conflict' AND (c.state IS NOT DISTINCT FROM 'failed' OR p.state IS NOT DISTINCT FROM 'failed'))
                OR (i.status<>'integrated' AND c.id IS NOT NULL AND ce.command_id IS NULL))
            FROM project_integrations i LEFT JOIN commands c ON c.id=i.merger_command
            LEFT JOIN commands p ON p.id=i.merger_prepare
            LEFT JOIN factory_merger_executions ce ON ce.command_id=c.id
            LEFT JOIN factory_merger_executions pe ON pe.command_id=p.id
            WHERE i.project_id=ANY($1::text[]) AND i.status<>'integrated' GROUP BY i.project_id")?;
        for row in statement.query_map(params![keys.clone(),now],|r|Ok((r.get::<_,String>(0)?,
            wire::IntegrationActivity {waiting:r.get(1)?,working:r.get::<_,Option<bool>>(2)?.unwrap_or(false),blocked:r.get(3)?,..Default::default()})))? {
            let (id,activity)=row?;selected(states,&id)?.integration=activity;
        }
        // A validation or its automatic repair is real integration work too.
        // Read only the newest candidate's scalar state, never its potentially large log.
        let mut statement=db.prepare("SELECT DISTINCT ON (i.project_id) i.project_id,i.sequence,v.state,v.exit_code,
             c.id,CASE WHEN ce.blocker IS NOT NULL THEN 'blocked' ELSE c.state END,
             CASE WHEN c.id IS NOT NULL THEN 'merger' END
            FROM project_integrations i
              JOIN LATERAL (SELECT v.state,v.exit_code,v.sequence FROM project_validation_runs v
                  JOIN project_integrations checked ON checked.sequence=v.integration
                  WHERE checked.project_id=i.project_id AND v.commit_oid=i.resolution_oid
                  ORDER BY v.sequence DESC LIMIT 1) v ON true
              LEFT JOIN commands c ON c.id=i.merger_command AND i.status IN ('conflict','proposed')
              LEFT JOIN factory_merger_executions ce ON ce.command_id=c.id
            WHERE i.project_id=ANY($1::text[]) AND i.status IN ('proposed','conflict')
             ORDER BY i.project_id,COALESCE(v.state='running' OR
                 (c.state IN ('pending','accepted') AND ce.blocker IS NULL),false) DESC,
                 i.sequence DESC,v.sequence DESC")?;
        for row in statement.query_map([keys.clone()],|r|Ok((r.get::<_,String>(0)?,wire::IntegrationCheck {
            integration:r.get(1)?,state:r.get(2)?,exit_code:r.get(3)?,
            repair_command:r.get::<_,Option<String>>(4)?.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
            repair_state:r.get(5)?,repair_role:r.get(6)?,
        })))? {
            let (id,check)=row?;
            let activity=&mut selected(states,&id)?.integration;
            activity.working|=check.state=="running" || check.repair_state.as_deref()==Some("accepted");
            activity.blocked|=matches!(check.state.as_str(),"failed"|"script_error");
            activity.check=Some(check);
        }
        let mut statement=db.prepare("SELECT m.project_id,
            ((c.state='accepted' AND ce.command_id IS NOT NULL AND ce.blocker IS NULL)
                OR (p.state='accepted' AND pe.command_id IS NOT NULL AND pe.blocker IS NULL)),
            (ce.blocker IS NOT NULL OR pe.blocker IS NOT NULL OR c.state IS NOT DISTINCT FROM 'failed'
                OR (ce.command_id IS NULL AND pe.command_id IS NULL))
            FROM project_mergers m
            LEFT JOIN commands c ON c.id=m.command_id JOIN commands p ON p.id=m.prepare_id
            LEFT JOIN factory_merger_executions ce ON ce.command_id=c.id
            LEFT JOIN factory_merger_executions pe ON pe.command_id=p.id
            WHERE m.project_id=ANY($1::text[]) AND (c.state IN ('pending','accepted','failed') OR p.state IN ('pending','accepted'))")?;
        for row in statement.query_map([keys.clone()],|r|
            Ok((r.get::<_,String>(0)?,r.get::<_,Option<bool>>(1)?.unwrap_or(false),r.get::<_,bool>(2)?)))? {
            let (id,working,blocked)=row?;
            add_integrator_activity(selected(states,&id)?,1,working,blocked);
        }
        let mut statement=db.prepare("SELECT project_id,COUNT(*),bool_or(blocker IS NOT NULL AND blocker<>'busy') FROM project_merger_prompts
            WHERE project_id=ANY($1::text[]) AND command_id IS NULL GROUP BY project_id")?;
        for row in statement.query_map([keys.clone()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?,r.get::<_,bool>(2)?)))? {
            let (id,count,blocked)=row?;
            add_integrator_activity(selected(states,&id)?,count,false,blocked);
        }
        // Offline checkouts remain visible in the target list but cannot keep
        // the project waiting on a report from a desktop that is no longer active.
        let mut statement=db.prepare("SELECT t.project_id,COUNT(*) FILTER(WHERE t.commit_oid IS DISTINCT FROM s.head),
            bool_or(t.phase='syncing'),
            bool_or(t.phase='unavailable'),bool_or(t.phase='local_changes')
            FROM (SELECT project_id,commit_oid,phase FROM project_local_targets
                WHERE seen_ms >= $2 OR desktop_id=ANY($3::text[])
                UNION ALL SELECT project_id,commit_oid,phase FROM project_runner_checkouts) t
            JOIN project_sync s ON s.project_id=t.project_id
            WHERE t.project_id=ANY($1::text[]) GROUP BY t.project_id")?;
        for row in statement.query_map(params![keys,now.saturating_sub(wire::LOCAL_TARGET_FRESHNESS_MS),
            db.connected_sync_desktops()],|r|Ok((r.get::<_,String>(0)?,
            wire::LocalTargetActivity {waiting:r.get(1)?,working:r.get(2)?,blocked:r.get(3)?,local_changes:r.get(4)?})))? {
            let (id,activity)=row?;selected(states,&id)?.local_targets=activity;
        }
    Ok(())
}

// General jobs and free prompts have no candidate adoption to confirm.
// Keep their metadata available to the Integrator, never to sync consumers.
fn add_integrator_activity(state: &mut wire::State, waiting: u64, working: bool, blocked: bool) {
    state.integrator.waiting+=waiting;
    state.integrator.working|=working;
    state.integrator.blocked|=blocked;
}

fn selected<'a>(states: &'a mut BTreeMap<ProjectId,wire::State>,project: &str) -> Result<&'a mut wire::State> {
    let project=project.parse().map_err(|_|StoreError::Internal)?;
    states.get_mut(&project).ok_or(StoreError::Internal)
}

/// Header and relationships must change in the caller's existing transaction.
pub(super) fn save(tx: &Transaction<'_>,id: ProjectId,state: &wire::State) -> Result<()> {
    tx.execute("INSERT INTO project_sync(project_id,head,revision,bootstrap_ms) VALUES($1,$2,$3,$4)
        ON CONFLICT(project_id) DO UPDATE SET head=EXCLUDED.head,revision=EXCLUDED.revision,bootstrap_ms=EXCLUDED.bootstrap_ms",
        params![id.to_string(),state.head,state.revision,state.bootstrap_ms])?;
    tx.execute("DELETE FROM project_sync_sources WHERE project_id=$1",[id.to_string()])?;
    let sources=state.observed.keys().chain(state.replace.keys()).collect::<BTreeSet<_>>();
    for source in sources {
        tx.execute("INSERT INTO project_sync_sources(project_id,source_key,observed_oid,replaced_oid)
            VALUES($1,$2,$3,$4)",params![id.to_string(),source,state.observed.get(source),state.replace.get(source)])?;
    }
    tx.execute("DELETE FROM project_sync_conflicts WHERE project_id=$1",[id.to_string()])?;
    for (position,oid) in state.conflict.iter().enumerate() {
        tx.execute("INSERT INTO project_sync_conflicts(project_id,position,oid) VALUES($1,$2,$3)",
            params![id.to_string(),position,oid])?;
    }
    tx.execute("DELETE FROM project_sync_runner_state WHERE project_id=$1",[id.to_string()])?;
    let runners=state.blocked.keys().chain(state.repairs.keys()).collect::<BTreeSet<_>>();
    for runner in runners {
        tx.execute("INSERT INTO project_sync_runner_state(project_id,runner_key,blocked_reason,repair_request)
            VALUES($1,$2,$3,$4)",params![id.to_string(),runner,state.blocked.get(runner),
                state.repairs.get(runner).map(ToString::to_string)])?;
    }
    Ok(())
}

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_project_sync.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,project_id,data FROM project_sync
            WHERE rowid>$1 ORDER BY rowid LIMIT 32")?;
        let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,
            row.get::<_,String>(1)?,row.get::<_,String>(2)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {break;}
        for (rowid,key,raw) in rows {
            let project=key.parse().map_err(|_|anyhow::anyhow!("Invalid project identity at sync row {rowid}"))?;
            let state=legacy(&raw).map_err(|error|
                anyhow::anyhow!("Project sync migration blocked at row {rowid}: {error}"))?;
            save(tx,project,&state).map_err(|error|
                anyhow::anyhow!("Project sync migration write failed at row {rowid}: {error:?}"))?;
            let restored=query_base(tx,"WHERE p.project_id=$1",[key]).map_err(|error|
                anyhow::anyhow!("Project sync migration readback failed at row {rowid}: {error:?}"))?;
            anyhow::ensure!(restored.get(&project)==Some(&state),
                "Project sync migration blocked: relational round-trip differs at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE project_sync ALTER COLUMN revision SET NOT NULL,
        ALTER COLUMN bootstrap_ms SET NOT NULL,DROP COLUMN data")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_general_integrator_jobs_and_prompts_do_not_change_git_sync() {
        let mut state=wire::State {head:Some("a".repeat(40)),..Default::default()};
        for (working,blocked) in [(true,false),(false,false),(false,true),(true,true)] {
            add_integrator_activity(&mut state,1,working,blocked);
            assert!(state.integration.is_empty());
        }
        assert_eq!(state.integrator.waiting,4);
        assert!(state.integrator.working && state.integrator.blocked);
        // A candidate is still pending even when all visible commits match.
        state.integration=wire::IntegrationActivity {waiting:1,..Default::default()};
        add_integrator_activity(&mut state,1,true,false);
        assert_eq!(state.integration.waiting,1);
        assert!(!state.integration.working);
        state.integration.working=true;
        state.integration.blocked=true;
        add_integrator_activity(&mut state,1,false,false);
        assert!(state.integration.working && state.integration.blocked);
    }

    fn example() -> wire::State {
        wire::State {
            head:Some("a".repeat(40)),revision:u64::MAX,bootstrap_ms:u64::MAX,
            conflict:vec!["b".repeat(40),"a".repeat(40),"b".repeat(40)],
            observed:[("external".into(),"a".repeat(40)),("runner/local/λ".into(),"c".repeat(40))].into(),
            replace:[("replace-only".into(),"d".repeat(40)),("runner/local/λ".into(),"e".repeat(40))].into(),
            blocked:[("runner".into(),"Commit local changes — retry\\n".into()),("blocked-only".into(),String::new())].into(),
            repairs:[("runner".into(),RequestId::new()),("repair-only".into(),RequestId::new())].into(),
            ..Default::default()
        }
    }

    #[test]
    fn stateless_project_sync_decoder_retains_order_independent_memberships_and_exact_counters() {
        let value=example();
        assert_eq!(legacy(&serde_json::to_string(&value).unwrap()).unwrap(),value);
        let older=serde_json::json!({"head":null,"revision":0,"bootstrap_ms":0,"conflict":[],
            "observed":{},"replace":{}});
        assert_eq!(legacy(&older.to_string()).unwrap(),wire::State::default());
        let mut unknown=older.clone();
        unknown["unmodeled"]=serde_json::json!({"retain":"original"});
        assert!(legacy(&unknown.to_string()).is_err());
        unknown=older;
        unknown["observed"]["external"]=serde_json::json!({"not":"a commit string"});
        assert!(legacy(&unknown.to_string()).is_err());
    }

    #[test]
    fn stateless_project_sync_primary_schema_has_only_domain_specific_columns() {
        let schema=include_str!("../../postgres/071_relational_project_sync.sql");
        for forbidden in ["json","payload","CREATE VIEW","CREATE TRIGGER"] {
            assert!(!schema.contains(forbidden));
        }
        assert!(schema.contains("PRIMARY KEY(project_id,source_key)"));
        assert!(schema.contains("PRIMARY KEY(project_id,runner_key)"));
        assert!(schema.contains("PRIMARY KEY(project_id,position)"));
        assert!(schema.contains("observed_oid IS NOT NULL OR replaced_oid IS NOT NULL"));
        assert!(schema.contains("blocked_reason IS NOT NULL OR repair_request IS NOT NULL"));
    }

    fn legacy_database() -> Connection {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE projects(id text PRIMARY KEY);
            CREATE TABLE project_sync(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
                project_id text PRIMARY KEY,data text NOT NULL)").unwrap();
        db
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_sync_migration_preserves_sources_conflict_order_runner_jobs_and_owner_scope() {
        let mut db=legacy_database();
        let project=ProjectId::new();
        let other=ProjectId::new();
        let state=example();
        let empty=wire::State::default();
        for (index,(id,value)) in [(project,&state),(other,&empty)].into_iter().enumerate() {
            db.execute("INSERT INTO projects(id) VALUES($1)",[id.to_string()]).unwrap();
            db.execute("INSERT INTO project_sync(rowid,project_id,data) VALUES($1,$2,$3)",
                params![index+51,id.to_string(),serde_json::to_string(value).unwrap()]).unwrap();
        }
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        {
            let tx=db.read_transaction().unwrap();
            assert_eq!(query_base(&tx,"",[]).unwrap(),[(project,state.clone()),(other,empty.clone())].into());
            assert_eq!(query_base(&tx,"WHERE p.project_id=$1",[project.to_string()]).unwrap(),[(project,state.clone())].into());
            assert!(query_base(&tx,"WHERE p.project_id=$1",[ProjectId::new().to_string()]).unwrap().is_empty());
        }
        let rowid:u64=db.query_row("SELECT rowid FROM project_sync WHERE project_id=$1",
            [project.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(rowid,51);
        let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
            WHERE table_schema=current_schema() AND table_name='project_sync' AND column_name='data'",[],|r|r.get(0)).unwrap();
        assert_eq!(legacy_columns,0);
        {
            let tx=db.transaction().unwrap();
            save(&tx,project,&empty).unwrap();
            assert_eq!(query_base(&tx,"WHERE p.project_id=$1",[project.to_string()]).unwrap(),[(project,empty.clone())].into());
            // Drop restores both the header and all source/runner relationships.
        }
        {
            let tx=db.read_transaction().unwrap();
            assert_eq!(query_base(&tx,"WHERE p.project_id=$1",[project.to_string()]).unwrap(),[(project,state)].into());
        }
        let tx=db.transaction().unwrap();
        save(&tx,project,&empty).unwrap();
        assert_eq!(query_base(&tx,"",[]).unwrap(),[(project,empty.clone()),(other,empty)].into());
        tx.commit().unwrap();
    }

    #[test]
    fn relational_sync_migration_rolls_back_without_discarding_unknown_or_malformed_details() {
        for malformed in [false,true] {
            let mut db=legacy_database();
            let project=ProjectId::new();
            let mut value=serde_json::to_value(example()).unwrap();
            if malformed {value["blocked"]["runner"]=serde_json::json!({"retain":"nested data"});}
            else {value["unmodeled"]=serde_json::json!({"retain":"original"});}
            let original=value.to_string();
            db.execute("INSERT INTO projects(id) VALUES($1)",[project.to_string()]).unwrap();
            db.execute("INSERT INTO project_sync(project_id,data) VALUES($1,$2)",
                params![project.to_string(),original]).unwrap();
            {
                let tx=db.transaction().unwrap();
                assert!(migrate(&tx).is_err());
            }
            let restored:String=db.query_row("SELECT data FROM project_sync WHERE project_id=$1",
                [project.to_string()],|r|r.get(0)).unwrap();
            assert_eq!(restored,original);
            let child_tables:u64=db.query_row("SELECT count(*) FROM information_schema.tables
                WHERE table_schema=current_schema() AND table_name IN
                    ('project_sync_sources','project_sync_conflicts','project_sync_runner_state')",[],|r|r.get(0)).unwrap();
            assert_eq!(child_tables,0);
        }
    }
}
