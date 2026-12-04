//! Primary relational runtime termination records and immutable evidence.
use super::*;
use std::collections::BTreeMap;

const COLUMNS: &str = "t.command_id,t.stream_id,t.state,t.request_id,t.runner_id,
    t.ownership_epoch::text AS ownership_epoch,t.container_id,t.started_at,t.previous_request,
    t.reason_utf8,t.summary_utf8,t.automatic_failover,t.archive_may_be_incomplete,
    t.proof_container,t.proof_started_at,t.proof_daemon,t.proof_observed_ms::text AS proof_observed_ms,
    b.command_id AS binding_command_id,b.stream_id AS binding_stream_id,b.runner_id AS binding_runner_id,
    b.ownership_epoch::text AS binding_epoch,b.container_id AS binding_container,b.started_at AS binding_started_at,
    b.daemon_id AS binding_daemon,b.endpoint AS binding_endpoint,b.workspace AS binding_workspace";

fn state_name(state: TerminationState) -> &'static str {
    match state {TerminationState::Requested=>"requested",TerminationState::Unknown=>"unknown",TerminationState::Stopped=>"stopped"}
}

fn number(row: &pg::Row,column: &str) -> pg::Result<u64> {
    row.get::<_,String>(column)?.parse().map_err(|_|pg::Error::Conversion)
}

fn text(row: &pg::Row,column: &str) -> pg::Result<String> {
    String::from_utf8(row.get(column)?).map_err(|_|pg::Error::Conversion)
}

fn id<T: std::str::FromStr>(row: &pg::Row,column: &str) -> pg::Result<T> {
    row.get::<_,String>(column)?.parse().map_err(|_|pg::Error::Conversion)
}

fn row(row: &pg::Row) -> pg::Result<RuntimeTermination> {
    let binding=row.get::<_,Option<String>>("binding_command_id")?.map(|command|Ok::<_,pg::Error>(RuntimeBinding {
        command_id:command.parse().map_err(|_|pg::Error::Conversion)?,
        stream_id:id(row,"binding_stream_id")?,runner_id:id(row,"binding_runner_id")?,ownership_epoch:number(row,"binding_epoch")?,
        runtime:RuntimeRef {container_id:row.get("binding_container")?,started_at:row.get("binding_started_at")?},
        daemon_id:row.get("binding_daemon")?,endpoint:row.get("binding_endpoint")?,workspace:row.get("binding_workspace")?,
    })).transpose()?;
    let proof=row.get::<_,Option<String>>("proof_container")?.map(|container|Ok::<_,pg::Error>(RemovalProof {
        runtime:RuntimeRef {container_id:container,started_at:row.get("proof_started_at")?},
        daemon_id:row.get("proof_daemon")?,observed_unix_ms:number(row,"proof_observed_ms")?,
    })).transpose()?;
    Ok(RuntimeTermination {
        command_id:id(row,"command_id")?,stream_id:id(row,"stream_id")?,runner_id:id(row,"runner_id")?,
        ownership_epoch:number(row,"ownership_epoch")?,request_id:id(row,"request_id")?,
        runtime:RuntimeRef {container_id:row.get("container_id")?,started_at:row.get("started_at")?},
        previous_request:row.get::<_,Option<String>>("previous_request")?
            .map(|value|value.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        reason:text(row,"reason_utf8")?,summary:text(row,"summary_utf8")?,
        state:match row.get::<_,String>("state")?.as_str() {
            "requested"=>TerminationState::Requested,"unknown"=>TerminationState::Unknown,"stopped"=>TerminationState::Stopped,
            _=>return Err(pg::Error::Conversion),
        },
        automatic_failover:row.get("automatic_failover")?,archive_may_be_incomplete:row.get("archive_may_be_incomplete")?,
        binding,proof,result:None,
    })
}

pub(super) fn query(db: &Connection,predicate: &str,values: impl pg::Params) -> Result<Vec<RuntimeTermination>> {
    let mut statement=db.prepare(&format!("SELECT {COLUMNS} FROM runtime_terminations t
        LEFT JOIN runtime_termination_bindings b ON b.termination_command_id=t.command_id {predicate}"))?;
    let mut records=statement.query_map(values,row)?.collect::<pg::Result<Vec<_>>>()?;
    let ids=records.iter().map(|value|value.command_id.to_string()).collect::<Vec<_>>();
    if ids.is_empty() {return Ok(records);}
    let mut results=super::command_storage::termination_results(db,ids)?.into_iter().collect::<BTreeMap<_,_>>();
    for record in &mut records {record.result=results.remove(&record.command_id.to_string());}
    Ok(records)
}

/// Compatibility desktop list shape. Evidence/results and pinned environment
/// details belong to the selected termination endpoint, not normal snapshots.
pub(super) fn metadata(db: &Connection,ids: Vec<String>) -> Result<Vec<RuntimeTermination>> {
    if ids.is_empty() {return Ok(Vec::new());}
    let columns=COLUMNS.split(',').map(str::trim).filter(|column|!column.starts_with("b."))
        .map(|column|match column {
            "t.reason_utf8"=>"''::bytea AS reason_utf8",
            "t.summary_utf8"=>"''::bytea AS summary_utf8",
            _=>column,
        }).collect::<Vec<_>>().join(",");
    let mut statement=db.prepare(&format!("SELECT {columns},NULL::text AS binding_command_id
        FROM runtime_terminations t WHERE t.command_id=ANY($1::text[]) ORDER BY t.command_id"))?;
    Ok(statement.query_map([ids],row)?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn load(db: &Connection,id: CommandId) -> Result<Option<RuntimeTermination>> {
    Ok(query(db,"WHERE t.command_id=$1",[id.to_string()])?.pop())
}

pub(super) fn save(tx: &Transaction<'_>,value: &RuntimeTermination) -> Result<()> {
    let proof=value.proof.as_ref();
    tx.execute("INSERT INTO runtime_terminations(command_id,stream_id,state,request_id,runner_id,ownership_epoch,
        container_id,started_at,previous_request,reason_utf8,summary_utf8,automatic_failover,archive_may_be_incomplete,
        proof_container,proof_started_at,proof_daemon,proof_observed_ms)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)
        ON CONFLICT(command_id) DO UPDATE SET stream_id=EXCLUDED.stream_id,state=EXCLUDED.state,
        request_id=EXCLUDED.request_id,runner_id=EXCLUDED.runner_id,ownership_epoch=EXCLUDED.ownership_epoch,
        container_id=EXCLUDED.container_id,started_at=EXCLUDED.started_at,previous_request=EXCLUDED.previous_request,
        reason_utf8=EXCLUDED.reason_utf8,summary_utf8=EXCLUDED.summary_utf8,
        automatic_failover=EXCLUDED.automatic_failover,archive_may_be_incomplete=EXCLUDED.archive_may_be_incomplete,
        proof_container=EXCLUDED.proof_container,proof_started_at=EXCLUDED.proof_started_at,
        proof_daemon=EXCLUDED.proof_daemon,proof_observed_ms=EXCLUDED.proof_observed_ms",
        params![value.command_id.to_string(),value.stream_id.to_string(),state_name(value.state),value.request_id.to_string(),
            value.runner_id.to_string(),value.ownership_epoch,value.runtime.container_id,value.runtime.started_at,
            value.previous_request.map(|id|id.to_string()),value.reason.as_bytes(),value.summary.as_bytes(),
            value.automatic_failover,value.archive_may_be_incomplete,
            proof.map(|p|p.runtime.container_id.clone()),proof.map(|p|p.runtime.started_at.clone()),
            proof.map(|p|p.daemon_id.clone()),proof.map(|p|p.observed_unix_ms)])?;
    tx.execute("DELETE FROM runtime_termination_bindings WHERE termination_command_id=$1",[value.command_id.to_string()])?;
    if let Some(binding)=&value.binding {
        tx.execute("INSERT INTO runtime_termination_bindings(termination_command_id,command_id,stream_id,runner_id,
            ownership_epoch,container_id,started_at,daemon_id,endpoint,workspace) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
            params![value.command_id.to_string(),binding.command_id.to_string(),binding.stream_id.to_string(),
                binding.runner_id.to_string(),binding.ownership_epoch,binding.runtime.container_id,binding.runtime.started_at,
                binding.daemon_id,binding.endpoint,binding.workspace])?;
    }
    super::command_storage::save_termination_result(tx,value.command_id,value.result.as_ref())
}

fn fields(value: &serde_json::Value,allowed: &[&str]) -> anyhow::Result<()> {
    let object=value.as_object().ok_or_else(||anyhow::anyhow!("Expected a termination object"))?;
    anyhow::ensure!(object.keys().all(|key|allowed.contains(&key.as_str())),"Unmodeled termination attribute; migration would lose data");
    Ok(())
}

fn legacy(raw: &str) -> anyhow::Result<RuntimeTermination> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    fields(&value,&["binding","request_id","command_id","stream_id","runner_id","ownership_epoch","runtime",
        "previous_request","reason","state","summary","proof","result","archive_may_be_incomplete","automatic_failover"])?;
    fields(&value["runtime"],&["container_id","started_at"])?;
    if let Some(binding)=value.get("binding").filter(|v|!v.is_null()) {
        fields(binding,&["command_id","stream_id","runner_id","ownership_epoch","runtime","daemon_id","endpoint","workspace"])?;
        fields(&binding["runtime"],&["container_id","started_at"])?;
    }
    if let Some(proof)=value.get("proof").filter(|v|!v.is_null()) {
        fields(proof,&["runtime","daemon_id","observed_unix_ms"])?;
        fields(&proof["runtime"],&["container_id","started_at"])?;
    }
    if let Some(result)=value.get("result").filter(|v|!v.is_null()) {super::command_storage::validate_output(result)?;}
    Ok(serde_json::from_value(value)?)
}

// Deliberately not registered before the central Command conversion is complete.
pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_terminations.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,command_id,stream_id,state,data FROM runtime_terminations
            WHERE rowid>$1 ORDER BY rowid LIMIT 16")?;
        let records=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?,
            row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,String>(4)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if records.is_empty() {break;}
        for (rowid,command,stream,state,raw) in records {
            let value=legacy(&raw)?;
            anyhow::ensure!(value.command_id.to_string()==command && value.stream_id.to_string()==stream
                && state_name(value.state)==state,"Termination identity/state mismatch at row {rowid}");
            save(tx,&value).map_err(|e|anyhow::anyhow!("Termination write at row {rowid}: {e:?}"))?;
            anyhow::ensure!(load(tx,value.command_id).map_err(|e|anyhow::anyhow!("{e:?}"))?==Some(value),
                "Termination round-trip mismatch at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE runtime_terminations DROP COLUMN data,
        ALTER COLUMN request_id SET NOT NULL,ALTER COLUMN runner_id SET NOT NULL,
        ALTER COLUMN ownership_epoch SET NOT NULL,ALTER COLUMN container_id SET NOT NULL,
        ALTER COLUMN started_at SET NOT NULL,ALTER COLUMN reason_utf8 SET NOT NULL,
        ALTER COLUMN summary_utf8 SET NOT NULL,ALTER COLUMN automatic_failover SET NOT NULL,
        ALTER COLUMN archive_may_be_incomplete SET NOT NULL")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> RuntimeTermination {
        let command=CommandId::new();
        let stream=StreamId::new();
        let runner=RunnerId::new();
        let runtime=RuntimeRef {container_id:"a".repeat(64),started_at:"original-start".into()};
        RuntimeTermination {
            request_id:RequestId::new(),command_id:command,stream_id:stream,runner_id:runner,
            ownership_epoch:u64::MAX,runtime:runtime.clone(),previous_request:Some(RequestId::new()),
            reason:"Original\0λ\\u0000".into(),summary:"Original summary\0λ".into(),
            state:TerminationState::Stopped,automatic_failover:true,archive_may_be_incomplete:true,
            binding:Some(RuntimeBinding {command_id:command,stream_id:stream,runner_id:runner,ownership_epoch:u64::MAX,
                runtime:runtime.clone(),daemon_id:"pinned-daemon".into(),endpoint:"http://127.0.0.1:7777".into(),
                workspace:"/original/λ".into()}),
            proof:Some(RemovalProof {runtime,daemon_id:"pinned-daemon".into(),observed_unix_ms:u64::MAX}),
            result:Some(CommandOutput::Agent {agent:AgentProgress {session_id:"session".into(),
                message_id:"message".into(),phase:AgentPhase::Failed,summary:"Distinct\0result λ".into()}}),
        }
    }

    #[test]
    fn stateless_termination_codec_preserves_original_evidence_and_rejects_unknown_nested_fields() {
        let original=example();
        assert_eq!(legacy(&serde_json::to_string(&original).unwrap()).unwrap(),original);
        for path in ["root","runtime","binding","binding_runtime","proof","proof_runtime","result","agent"] {
            let mut value=serde_json::to_value(&original).unwrap();
            let target=match path {
                "root"=>&mut value,"runtime"=>&mut value["runtime"],"binding"=>&mut value["binding"],
                "binding_runtime"=>&mut value["binding"]["runtime"],"proof"=>&mut value["proof"],
                "proof_runtime"=>&mut value["proof"]["runtime"],"result"=>&mut value["result"],
                _=>&mut value["result"]["agent"],
            };
            target["unmodeled"]=serde_json::json!({"retain":"original"});
            assert!(legacy(&value.to_string()).is_err(),"path={path}");
        }
        for state in [TerminationState::Requested,TerminationState::Unknown,TerminationState::Stopped] {
            assert_eq!(serde_json::to_value(state).unwrap().as_str(),Some(state_name(state)));
        }
        for forbidden in ["json","data","SELECT *"] {assert!(!COLUMNS.contains(forbidden));}
    }

    fn database() -> Connection {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE projects(id text PRIMARY KEY);
            CREATE TABLE tickets(id text PRIMARY KEY);
            CREATE TABLE commands(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,id text PRIMARY KEY,
                stream_id text NOT NULL,runner_id text NOT NULL,state text NOT NULL,
                data text NOT NULL CONSTRAINT commands_data_check CHECK(data IS JSON));
            CREATE TABLE runtime_terminations(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
                command_id text PRIMARY KEY REFERENCES commands(id),stream_id text NOT NULL,state text NOT NULL,
                data text NOT NULL CONSTRAINT runtime_terminations_data_check CHECK(data IS JSON))").unwrap();
        db.execute_batch(include_str!("../../postgres/relational_binary.sql")).unwrap();
        db.execute_batch(include_str!("../../postgres/071_relational_commands.sql")).unwrap();
        db
    }

    fn insert(db: &Connection,value: &RuntimeTermination,raw: &str) {
        db.execute("INSERT INTO commands(id,stream_id,runner_id,state) VALUES($1,$2,$3,'failed')",
            params![value.command_id.to_string(),value.stream_id.to_string(),value.runner_id.to_string()]).unwrap();
        db.execute("INSERT INTO runtime_terminations(command_id,stream_id,state,data) VALUES($1,$2,$3,$4)",
            params![value.command_id.to_string(),value.stream_id.to_string(),state_name(value.state),raw]).unwrap();
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_termination_migration_preserves_pinned_evidence_results_exact_counters_and_native_nuls() {
        let mut db=database();
        let original=example();
        insert(&db,&original,&serde_json::to_string(&original).unwrap());
        {
            let tx=db.transaction().unwrap();
            migrate(&tx).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(load(&db,original.command_id).unwrap(),Some(original.clone()));
        assert_eq!(load(&db,CommandId::new()).unwrap(),None);
        let columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
            WHERE table_schema=current_schema() AND table_name='runtime_terminations' AND column_name='data'",
            [],|row|row.get(0)).unwrap();
        assert_eq!(columns,0);
        for state in [TerminationState::Requested,TerminationState::Unknown,TerminationState::Stopped] {
            let mut changed=original.clone();
            changed.state=state;
            changed.ownership_epoch=0;
            changed.binding=None;changed.proof=None;changed.result=None;changed.previous_request=None;
            changed.automatic_failover=false;changed.archive_may_be_incomplete=false;
            let tx=db.transaction().unwrap();
            save(&tx,&changed).unwrap();
            assert_eq!(load(&tx,changed.command_id).unwrap(),Some(changed));
            // Deliberately roll back: verify that evidence removal is transactional.
        }
        assert_eq!(load(&db,original.command_id).unwrap(),Some(original));
    }

    #[test]
    fn relational_termination_migration_rolls_back_unknown_fields_and_identity_mismatches() {
        for mismatch in [false,true] {
            let mut db=database();
            let original=example();
            let mut raw=serde_json::to_value(&original).unwrap();
            if mismatch {raw["stream_id"]=serde_json::json!(StreamId::new());}
            else {raw["binding"]["unmodeled"]=serde_json::json!({"retain":"original"});}
            let raw=raw.to_string();
            insert(&db,&original,&raw);
            {
                let tx=db.transaction().unwrap();
                assert!(migrate(&tx).is_err());
            }
            let stored:String=db.query_row("SELECT data FROM runtime_terminations WHERE command_id=$1",
                [original.command_id.to_string()],|row|row.get(0)).unwrap();
            assert_eq!(stored,raw);
        }
    }
}
