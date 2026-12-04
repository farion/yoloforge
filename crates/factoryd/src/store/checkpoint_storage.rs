//! Checkpoint inputs and pinned context are relational, not serialized context
//! documents hidden in a text column. JSON is assembled only at the API boundary.
use super::*;
use serde::Deserialize;

#[derive(Clone,Debug,Eq,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Context {
    project_id: ProjectId,
    stream_id: StreamId,
    goal: String,
    ticket_ids: Vec<TicketId>,
    branch: String,
    predecessor_checkpoint: Option<CheckpointImport>,
    profile: ExecutionProfile,
    knowledge: String,
    archives_may_be_incomplete: bool,
}

fn context(raw: &str) -> anyhow::Result<Context> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    if let Some(predecessor)=value.get("predecessor_checkpoint").filter(|v|!v.is_null()) {
        fields(predecessor,&["command_id","commit","bundle_sha256","bundle_bytes"])?;
    }
    let result:Context=serde_json::from_value(value)?;
    anyhow::ensure!(serde_json::to_value(&result)?.to_string()==raw,
        "Checkpoint context has an unmodeled encoding; refusing to alter the original context");
    Ok(result)
}

fn fields(value: &serde_json::Value,allowed: &[&str]) -> anyhow::Result<()> {
    let object=value.as_object().ok_or_else(||anyhow::anyhow!("Expected checkpoint object"))?;
    anyhow::ensure!(object.keys().all(|key|allowed.contains(&key.as_str())),"Unmodeled checkpoint attribute; migration would lose data");
    Ok(())
}

const COLUMNS: &str = "command_id,committed_only,origin_runner,origin_repository,origin_path,origin_base_branch,
    project_id,stream_id,goal_utf8,branch,predecessor_command,predecessor_commit,predecessor_sha256,
    predecessor_bytes::text AS predecessor_bytes,toolchain,start_command,test_command,provider_id,model_id,
    context_tokenizer,knowledge_tokens::text AS knowledge_tokens,knowledge_utf8,archives_may_be_incomplete";

fn id<T: std::str::FromStr>(row: &pg::Row,column: &str) -> pg::Result<T> {
    row.get::<_,String>(column)?.parse().map_err(|_|pg::Error::Conversion)
}

fn number(row: &pg::Row,column: &str) -> pg::Result<u64> {
    id(row,column)
}

fn text(row: &pg::Row,column: &str) -> pg::Result<String> {
    String::from_utf8(row.get(column)?).map_err(|_|pg::Error::Conversion)
}

pub(super) fn load(db: &Connection,command: CommandId) -> Result<Option<CheckpointSpec>> {
    let selected=db.query_row(&format!("SELECT {COLUMNS} FROM checkpoints WHERE command_id=$1"),[command.to_string()],|row| {
        let predecessor=row.get::<_,Option<String>>("predecessor_command")?.map(|command|Ok::<_,pg::Error>(CheckpointImport {
            command_id:command.parse().map_err(|_|pg::Error::Conversion)?,commit:row.get("predecessor_commit")?,
            bundle_sha256:row.get("predecessor_sha256")?,bundle_bytes:number(row,"predecessor_bytes")?,
        })).transpose()?;
        let planning=row.get::<_,Option<String>>("context_tokenizer")?.map(|name|Ok::<_,pg::Error>(ContextPlanning {
            tokenizer:match name.as_str() {
                "cl100k_base"=>ContextTokenizer::Cl100kBase,"o200k_base"=>ContextTokenizer::O200kBase,
                "p50k_base"=>ContextTokenizer::P50kBase,_=>return Err(pg::Error::Conversion),
            },
            knowledge_tokens:number(row,"knowledge_tokens")?.try_into().map_err(|_|pg::Error::Conversion)?,
        })).transpose()?;
        let origin=row.get::<_,Option<String>>("origin_runner")?.map(|runner|Ok::<_,pg::Error>(ProjectCheckpointOrigin {
            runner_id:runner.parse().map_err(|_|pg::Error::Conversion)?,repository:row.get("origin_repository")?,
            repository_path:row.get("origin_path")?,base_branch:row.get("origin_base_branch")?,
        })).transpose()?;
        Ok((row.get::<_,bool>("committed_only")?,origin,Context {
            project_id:id(row,"project_id")?,stream_id:id(row,"stream_id")?,goal:text(row,"goal_utf8")?,
            ticket_ids:Vec::new(),branch:row.get("branch")?,predecessor_checkpoint:predecessor,
            profile:ExecutionProfile {toolchain:row.get("toolchain")?,start_command:row.get("start_command")?,
                test_command:row.get("test_command")?,provider_id:row.get("provider_id")?,model_id:row.get("model_id")?,
                context_planning:planning},
            knowledge:text(row,"knowledge_utf8")?,archives_may_be_incomplete:row.get("archives_may_be_incomplete")?,
        }))
    }).optional()?;
    let Some((committed_only,project_result,mut context))=selected else {return Ok(None);};
    let mut statement=db.prepare("SELECT source_id FROM checkpoint_source_commands WHERE command_id=$1 ORDER BY position")?;
    let source_commands=statement.query_map([command.to_string()],|row|id(row,"source_id"))?.collect::<pg::Result<Vec<_>>>()?;
    let mut statement=db.prepare("SELECT ticket_id FROM checkpoint_context_tickets WHERE command_id=$1 ORDER BY position")?;
    context.ticket_ids=statement.query_map([command.to_string()],|row|id(row,"ticket_id"))?.collect::<pg::Result<Vec<_>>>()?;
    let mut statement=db.prepare("SELECT container_id,started_at,daemon_id,observed_ms::text AS observed_ms
        FROM checkpoint_removal_proofs WHERE command_id=$1 ORDER BY position")?;
    let stopped_runtimes=statement.query_map([command.to_string()],|row|Ok(RemovalProof {
        runtime:RuntimeRef {container_id:row.get("container_id")?,started_at:row.get("started_at")?},
        daemon_id:row.get("daemon_id")?,observed_unix_ms:number(row,"observed_ms")?,
    }))?.collect::<pg::Result<Vec<_>>>()?;
    Ok(Some(CheckpointSpec {command_id:command,committed_only,project_result,source_commands,stopped_runtimes,
        context:serde_json::to_value(context)?.to_string()}))
}

pub(super) fn save(tx: &Transaction<'_>,value: &CheckpointSpec) -> Result<()> {
    let context=context(&value.context).map_err(|_|StoreError::Invalid(
        "Checkpoint context needs complete typed modeling; serialized document storage is not authorized"))?;
    let origin=value.project_result.as_ref();
    let predecessor=context.predecessor_checkpoint.as_ref();
    let planning=context.profile.context_planning.as_ref();
    let tokenizer=planning.map(|p|match p.tokenizer {
        ContextTokenizer::Cl100kBase=>"cl100k_base",ContextTokenizer::O200kBase=>"o200k_base",ContextTokenizer::P50kBase=>"p50k_base",
    });
    tx.execute("INSERT INTO checkpoints(command_id,committed_only,origin_runner,origin_repository,origin_path,origin_base_branch,
        project_id,stream_id,goal_utf8,branch,predecessor_command,predecessor_commit,predecessor_sha256,predecessor_bytes,
        toolchain,start_command,test_command,provider_id,model_id,context_tokenizer,knowledge_tokens,knowledge_utf8,
        archives_may_be_incomplete) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23)
        ON CONFLICT(command_id) DO UPDATE SET committed_only=EXCLUDED.committed_only,
        origin_runner=EXCLUDED.origin_runner,origin_repository=EXCLUDED.origin_repository,origin_path=EXCLUDED.origin_path,
        origin_base_branch=EXCLUDED.origin_base_branch,project_id=EXCLUDED.project_id,stream_id=EXCLUDED.stream_id,
        goal_utf8=EXCLUDED.goal_utf8,branch=EXCLUDED.branch,predecessor_command=EXCLUDED.predecessor_command,
        predecessor_commit=EXCLUDED.predecessor_commit,predecessor_sha256=EXCLUDED.predecessor_sha256,
        predecessor_bytes=EXCLUDED.predecessor_bytes,toolchain=EXCLUDED.toolchain,start_command=EXCLUDED.start_command,
        test_command=EXCLUDED.test_command,provider_id=EXCLUDED.provider_id,model_id=EXCLUDED.model_id,
        context_tokenizer=EXCLUDED.context_tokenizer,knowledge_tokens=EXCLUDED.knowledge_tokens,
        knowledge_utf8=EXCLUDED.knowledge_utf8,archives_may_be_incomplete=EXCLUDED.archives_may_be_incomplete",
        params![value.command_id.to_string(),value.committed_only,origin.map(|o|o.runner_id.to_string()),
            origin.map(|o|o.repository.clone()),origin.map(|o|o.repository_path.clone()),origin.map(|o|o.base_branch.clone()),
            context.project_id.to_string(),context.stream_id.to_string(),context.goal.as_bytes(),context.branch,
            predecessor.map(|p|p.command_id.to_string()),predecessor.map(|p|p.commit.clone()),
            predecessor.map(|p|p.bundle_sha256.clone()),predecessor.map(|p|p.bundle_bytes),
            context.profile.toolchain,context.profile.start_command,context.profile.test_command,
            context.profile.provider_id,context.profile.model_id,tokenizer,planning.map(|p|p.knowledge_tokens),
            context.knowledge.as_bytes(),context.archives_may_be_incomplete])?;
    for table in ["checkpoint_source_commands","checkpoint_context_tickets","checkpoint_removal_proofs"] {
        tx.execute(&format!("DELETE FROM {table} WHERE command_id=$1"),[value.command_id.to_string()])?;
    }
    for (position,id) in value.source_commands.iter().enumerate() {
        tx.execute("INSERT INTO checkpoint_source_commands(command_id,position,source_id) VALUES($1,$2,$3)",
            params![value.command_id.to_string(),position,id.to_string()])?;
    }
    for (position,id) in context.ticket_ids.iter().enumerate() {
        tx.execute("INSERT INTO checkpoint_context_tickets(command_id,position,ticket_id) VALUES($1,$2,$3)",
            params![value.command_id.to_string(),position,id.to_string()])?;
    }
    for (position,proof) in value.stopped_runtimes.iter().enumerate() {
        tx.execute("INSERT INTO checkpoint_removal_proofs(command_id,position,container_id,started_at,daemon_id,observed_ms)
            VALUES($1,$2,$3,$4,$5,$6)",params![value.command_id.to_string(),position,proof.runtime.container_id,
                proof.runtime.started_at,proof.daemon_id,proof.observed_unix_ms])?;
    }
    Ok(())
}

fn legacy(raw: &str) -> anyhow::Result<CheckpointSpec> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    fields(&value,&["command_id","committed_only","project_result","source_commands","stopped_runtimes","context"])?;
    if let Some(origin)=value.get("project_result").filter(|v|!v.is_null()) {
        fields(origin,&["runner_id","repository","repository_path","base_branch"])?;
    }
    for proof in value["stopped_runtimes"].as_array().ok_or_else(||anyhow::anyhow!("Invalid checkpoint proof list"))? {
        fields(proof,&["runtime","daemon_id","observed_unix_ms"])?;
        fields(&proof["runtime"],&["container_id","started_at"])?;
    }
    let result:CheckpointSpec=serde_json::from_value(value)?;
    context(&result.context)?;
    Ok(result)
}

// Activated only with the complete central Command conversion.
pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_checkpoints.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,command_id,data FROM checkpoints WHERE rowid>$1 ORDER BY rowid LIMIT 16")?;
        let records=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?,
            row.get::<_,String>(2)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if records.is_empty() {break;}
        for (rowid,id,raw) in records {
            let value=legacy(&raw)?;
            anyhow::ensure!(value.command_id.to_string()==id,"Checkpoint identity mismatch at row {rowid}");
            save(tx,&value).map_err(|e|anyhow::anyhow!("Checkpoint write at row {rowid}: {e:?}"))?;
            anyhow::ensure!(load(tx,value.command_id).map_err(|e|anyhow::anyhow!("{e:?}"))?==Some(value),
                "Checkpoint relational round-trip mismatch at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE checkpoints DROP COLUMN data,
        ALTER COLUMN committed_only SET NOT NULL,ALTER COLUMN project_id SET NOT NULL,
        ALTER COLUMN stream_id SET NOT NULL,ALTER COLUMN goal_utf8 SET NOT NULL,ALTER COLUMN branch SET NOT NULL,
        ALTER COLUMN toolchain SET NOT NULL,ALTER COLUMN start_command SET NOT NULL,ALTER COLUMN test_command SET NOT NULL,
        ALTER COLUMN provider_id SET NOT NULL,ALTER COLUMN model_id SET NOT NULL,
        ALTER COLUMN knowledge_utf8 SET NOT NULL,ALTER COLUMN archives_may_be_incomplete SET NOT NULL")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> CheckpointSpec {
        let command=CommandId::new();
        let ticket=TicketId::new();
        let context=Context {
            project_id:ProjectId::new(),stream_id:StreamId::new(),goal:"Original\0λ\\u0000".into(),
            ticket_ids:vec![ticket,ticket],branch:"work/original".into(),
            predecessor_checkpoint:Some(CheckpointImport {command_id:command,commit:"a".repeat(40),
                bundle_sha256:"b".repeat(64),bundle_bytes:u64::MAX}),
            profile:ExecutionProfile {toolchain:"Rust".into(),start_command:"cargo run".into(),test_command:"cargo test".into(),
                provider_id:"provider".into(),model_id:"model".into(),
                context_planning:Some(ContextPlanning {tokenizer:ContextTokenizer::O200kBase,knowledge_tokens:16384})},
            knowledge:"Original knowledge\0λ".into(),archives_may_be_incomplete:true,
        };
        let proof=RemovalProof {runtime:RuntimeRef {container_id:"c".repeat(64),started_at:"original-start".into()},
            daemon_id:"daemon".into(),observed_unix_ms:u64::MAX};
        CheckpointSpec {command_id:command,committed_only:true,source_commands:vec![command,command],
            stopped_runtimes:vec![proof.clone(),proof],context:serde_json::to_value(context).unwrap().to_string(),
            project_result:Some(ProjectCheckpointOrigin {runner_id:RunnerId::new(),repository:"factory:managed".into(),
                repository_path:"C:\\source\\λ".into(),base_branch:"main".into()})}
    }

    #[test]
    fn stateless_checkpoint_context_has_a_complete_typed_model_without_hidden_json_storage() {
        let original=example();
        assert_eq!(legacy(&serde_json::to_string(&original).unwrap()).unwrap(),original);
        assert!(context(&format!(" {}",original.context)).is_err(),"Never silently change original context encoding");
        for path in ["root","origin","proof","proof_runtime","context","predecessor","profile"] {
            let mut raw=serde_json::to_value(&original).unwrap();
            if matches!(path,"context"|"predecessor"|"profile") {
                let mut document:serde_json::Value=serde_json::from_str(raw["context"].as_str().unwrap()).unwrap();
                let target=match path {"predecessor"=>&mut document["predecessor_checkpoint"],
                    "profile"=>&mut document["profile"],_=>&mut document};
                target["unmodeled"]=serde_json::json!({"retain":"original"});
                raw["context"]=serde_json::json!(document.to_string());
            } else {
                let target=match path {"origin"=>&mut raw["project_result"],"proof"=>&mut raw["stopped_runtimes"][0],
                    "proof_runtime"=>&mut raw["stopped_runtimes"][0]["runtime"],_=>&mut raw};
                target["unmodeled"]=serde_json::json!({"retain":"original"});
            }
            assert!(legacy(&raw.to_string()).is_err(),"path={path}");
        }
        for forbidden in ["json","data","SELECT *"] {assert!(!COLUMNS.contains(forbidden));}
    }

    fn database() -> Connection {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE projects(id text PRIMARY KEY);
            CREATE TABLE streams(id text PRIMARY KEY);
            CREATE TABLE tickets(id text PRIMARY KEY);
            CREATE TABLE commands(id text PRIMARY KEY);
            CREATE TABLE checkpoints(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
                command_id text PRIMARY KEY REFERENCES commands(id),
                data text NOT NULL CONSTRAINT checkpoints_data_check CHECK(data IS JSON))").unwrap();
        db
    }

    fn insert(db: &Connection,value: &CheckpointSpec,raw: &str) {
        let context=context(&value.context).unwrap();
        db.execute("INSERT INTO projects(id) VALUES($1)",[context.project_id.to_string()]).unwrap();
        db.execute("INSERT INTO streams(id) VALUES($1)",[context.stream_id.to_string()]).unwrap();
        for ticket in context.ticket_ids.iter().collect::<std::collections::BTreeSet<_>>() {
            db.execute("INSERT INTO tickets(id) VALUES($1)",[ticket.to_string()]).unwrap();
        }
        db.execute("INSERT INTO commands(id) VALUES($1)",[value.command_id.to_string()]).unwrap();
        db.execute("INSERT INTO checkpoints(command_id,data) VALUES($1,$2)",params![value.command_id.to_string(),raw]).unwrap();
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_checkpoint_migration_preserves_native_text_ordered_duplicates_context_and_exact_proofs() {
        let mut db=database();
        let original=example();
        insert(&db,&original,&serde_json::to_string(&original).unwrap());
        {
            let tx=db.transaction().unwrap();
            migrate(&tx).unwrap();
            tx.commit().unwrap();
        }
        assert_eq!(load(&db,original.command_id).unwrap(),Some(original.clone()));
        assert!(load(&db,CommandId::new()).unwrap().is_none());
        let columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns WHERE
            table_schema=current_schema() AND table_name='checkpoints' AND column_name IN ('data','context')",
            [],|row|row.get(0)).unwrap();
        assert_eq!(columns,0);
        let mut changed=original.clone();
        changed.committed_only=false;changed.project_result=None;changed.source_commands.clear();changed.stopped_runtimes.clear();
        let mut context=context(&original.context).unwrap();
        context.predecessor_checkpoint=None;context.profile.context_planning=None;context.ticket_ids.clear();
        context.knowledge.clear();context.archives_may_be_incomplete=false;
        changed.context=serde_json::to_value(context).unwrap().to_string();
        {
            let tx=db.transaction().unwrap();
            save(&tx,&changed).unwrap();
            assert_eq!(load(&tx,changed.command_id).unwrap(),Some(changed));
        }
        assert_eq!(load(&db,original.command_id).unwrap(),Some(original));
    }

    #[test]
    fn relational_checkpoint_migration_rolls_back_unknown_context_and_identity_mismatches() {
        for mismatch in [false,true] {
            let mut db=database();
            let original=example();
            let mut raw=serde_json::to_value(&original).unwrap();
            if mismatch {raw["command_id"]=serde_json::json!(CommandId::new());}
            else {
                let mut context:serde_json::Value=serde_json::from_str(&original.context).unwrap();
                context["unmodeled"]=serde_json::json!({"retain":"original"});
                raw["context"]=serde_json::json!(context.to_string());
            }
            let raw=raw.to_string();
            insert(&db,&original,&raw);
            {
                let tx=db.transaction().unwrap();
                assert!(migrate(&tx).is_err());
            }
            let stored:String=db.query_row("SELECT data FROM checkpoints WHERE command_id=$1",
                [original.command_id.to_string()],|row|row.get(0)).unwrap();
            assert_eq!(stored,raw);
        }
    }
}
