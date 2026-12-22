//! Primary command storage: typed headers, execution inputs and result variants.
//! The migration remains unregistered until legacy SQL predicates/views and
//! purge paths have all switched. Never deploy a parallel JSON projection.
use super::*;
use std::collections::{BTreeMap,BTreeSet};

mod agents;
mod outputs;
mod workspaces;
mod list;

// Origin metadata only: do not read user prompt bodies into lists or histories.
// Merger runs without an original user prompt were dispatched by the Factory.
pub(super) const AGENT_WITHOUT_USER_INPUT: &str = "CASE
    WHEN user_prompt_utf8 IS NULL AND role<>'merger' THEN NULL
    WHEN octet_length(user_prompt_utf8)>0 THEN false
    ELSE NOT EXISTS(SELECT 1 FROM command_attachments a WHERE a.command_id=command_agents.command_id)
    END";

pub(super) fn save_termination_result(tx: &Transaction<'_>,id: CommandId,result: Option<&CommandOutput>) -> Result<()> {
    outputs::write_termination(tx,id,result)
}

pub(super) fn termination_results(db: &Connection,ids: Vec<String>) -> Result<Vec<(String,CommandOutput)>> {
    outputs::read_termination(db,params![ids])
}

pub(super) fn list_for_ids(db: &Connection,requested: &[CommandId]) -> Result<Vec<RunnerCommand>> {
    list::for_ids(db,requested)
}

pub(super) fn list_select(db: &Connection,sql: &str,values: impl pg::Params) -> Result<Vec<RunnerCommand>> {
    let mut statement=db.prepare(sql)?;
    let ids=statement.query_map(values,|row|row.get::<_,String>(0))?
        .map(|row|row?.parse().map_err(|_|StoreError::Internal)).collect::<Result<Vec<CommandId>>>()?;
    list_for_ids(db,&ids)
}

const HEADER: &str = "id,stream_id,runner_id,ownership_epoch::text AS ownership_epoch,
    kind,state,intent_key,created_ms::text AS created_ms";

pub(super) fn integer(row: &pg::Row,column: &str) -> pg::Result<u64> {
    row.get::<_,String>(column)?.parse().map_err(|_|pg::Error::Conversion)
}

pub(super) fn kind_name(kind: CommandKind) -> &'static str {
    match kind {
        CommandKind::CheckOpenCode=>"check_open_code",
        CommandKind::PrepareWorkspace=>"prepare_workspace",
        CommandKind::RunAgent=>"run_agent",
        CommandKind::Checkpoint=>"checkpoint",
        CommandKind::ReviewCheckpoint=>"review_checkpoint",
        CommandKind::IntegrateReview=>"integrate_review",
        CommandKind::TargetGit=>"target_git",
    }
}

pub(super) fn read_kind(raw: &str) -> pg::Result<CommandKind> {
    Ok(match raw {
        "check_open_code"=>CommandKind::CheckOpenCode,
        "prepare_workspace"=>CommandKind::PrepareWorkspace,
        "run_agent"=>CommandKind::RunAgent,
        "checkpoint"=>CommandKind::Checkpoint,
        "review_checkpoint"=>CommandKind::ReviewCheckpoint,
        "integrate_review"=>CommandKind::IntegrateReview,
        "target_git"=>CommandKind::TargetGit,
        _=>return Err(pg::Error::Conversion),
    })
}

pub(super) fn state_name(state: CommandState) -> &'static str {
    match state {
        CommandState::Pending=>"pending",CommandState::Accepted=>"accepted",
        CommandState::Succeeded=>"succeeded",CommandState::Failed=>"failed",
    }
}

pub(super) fn read_state(raw: &str) -> pg::Result<CommandState> {
    Ok(match raw {
        "pending"=>CommandState::Pending,"accepted"=>CommandState::Accepted,
        "succeeded"=>CommandState::Succeeded,"failed"=>CommandState::Failed,
        _=>return Err(pg::Error::Conversion),
    })
}

fn phase_name(phase: AgentPhase) -> &'static str {
    match phase {
        AgentPhase::Starting=>"starting",AgentPhase::Running=>"running",
        AgentPhase::WaitingInput=>"waiting_input",AgentPhase::Finalizing=>"finalizing",
        AgentPhase::Unknown=>"unknown",AgentPhase::Succeeded=>"succeeded",
        AgentPhase::Failed=>"failed",AgentPhase::Interrupted=>"interrupted",
    }
}

pub(super) fn read_phase(raw: &str) -> pg::Result<AgentPhase> {
    Ok(match raw {
        "starting"=>AgentPhase::Starting,"running"=>AgentPhase::Running,
        "waiting_input"=>AgentPhase::WaitingInput,"finalizing"=>AgentPhase::Finalizing,
        "unknown"=>AgentPhase::Unknown,"succeeded"=>AgentPhase::Succeeded,
        "failed"=>AgentPhase::Failed,"interrupted"=>AgentPhase::Interrupted,
        _=>return Err(pg::Error::Conversion),
    })
}

fn header(row: &pg::Row) -> pg::Result<RunnerCommand> {
    Ok(RunnerCommand {
        id:row.get::<_,String>("id")?.parse().map_err(|_|pg::Error::Conversion)?,
        stream_id:row.get::<_,String>("stream_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        runner_id:row.get::<_,String>("runner_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        ownership_epoch:integer(row,"ownership_epoch")?,kind:read_kind(&row.get::<_,String>("kind")?)?,
        state:read_state(&row.get::<_,String>("state")?)?,intent_key:row.get("intent_key")?,
        created_unix_ms:integer(row,"created_ms")?,
        result:None,workspace_spec:None,agent_spec:None,agent_progress:None,
    })
}

fn selected<'a>(commands: &'a mut BTreeMap<CommandId,RunnerCommand>,id: &str) -> Result<&'a mut RunnerCommand> {
    let id:CommandId=id.parse().map_err(|_|StoreError::Internal)?;
    commands.get_mut(&id).ok_or(StoreError::Internal)
}

/// Selected execution/detail inputs only. Normal REST lists must use explicit
/// metadata columns, never this loader. Every relationship is read set-wise.
pub(super) fn for_ids(db: &Connection,requested: &[CommandId]) -> Result<Vec<RunnerCommand>> {
    if requested.is_empty() {return Ok(Vec::new());}
    let keys=requested.iter().map(ToString::to_string).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    let ids=params![keys];
    let mut statement=db.prepare(&format!("SELECT {HEADER} FROM commands WHERE id=ANY($1::text[])"))?;
    let mut commands=statement.query_map(ids.clone(),header)?
        .map(|row|row.map(|command|(command.id,command))).collect::<pg::Result<BTreeMap<_,_>>>()?;
    if commands.len()!=keys.len() {return Err(StoreError::NotFound);}
    workspaces::read(db,&mut commands,ids.clone())?;
    agents::read(db,&mut commands,ids.clone())?;
    outputs::read(db,&mut commands,ids.clone())?;
    let mut statement=db.prepare("SELECT command_id,session_id,message_id,phase,summary_utf8
        FROM command_progress WHERE command_id=ANY($1::text[])")?;
    for row in statement.query_map(ids,|row|Ok((row.get::<_,String>("command_id")?,AgentProgress {
        session_id:row.get("session_id")?,message_id:row.get("message_id")?,
        phase:read_phase(&row.get::<_,String>("phase")?)?,
        summary:String::from_utf8(row.get("summary_utf8")?).map_err(|_|pg::Error::Conversion)?,
    })))? {
        let (id,progress)=row?;
        selected(&mut commands,&id)?.agent_progress=Some(progress);
    }
    requested.iter().map(|id|commands.get(id).cloned().ok_or(StoreError::NotFound)).collect()
}

pub(super) fn load(db: &Connection,id: CommandId) -> Result<RunnerCommand> {
    for_ids(db,&[id])?.pop().ok_or(StoreError::NotFound)
}

/// Selected outcome/proof checks cannot accidentally receive prompts, files,
/// tool configuration or a fabricated, partially populated execution profile.
pub(super) struct Outcome {
    pub id: CommandId,
    pub stream_id: StreamId,
    pub runner_id: RunnerId,
    pub ownership_epoch: u64,
    pub kind: CommandKind,
    pub state: CommandState,
    pub result: Option<CommandOutput>,
}

pub(super) fn outcome(db: &Connection,id: CommandId) -> Result<Outcome> {
    let mut value=db.query_row("SELECT id,stream_id,runner_id,ownership_epoch::text AS ownership_epoch,
        kind,state FROM commands WHERE id=$1",[id.to_string()],|row|Ok(Outcome {
            id:row.get::<_,String>("id")?.parse().map_err(|_|pg::Error::Conversion)?,
            stream_id:row.get::<_,String>("stream_id")?.parse().map_err(|_|pg::Error::Conversion)?,
            runner_id:row.get::<_,String>("runner_id")?.parse().map_err(|_|pg::Error::Conversion)?,
            ownership_epoch:integer(row,"ownership_epoch")?,kind:read_kind(&row.get::<_,String>("kind")?)?,
            state:read_state(&row.get::<_,String>("state")?)?,result:None,
        })).optional()?.ok_or(StoreError::NotFound)?;
    if let Some((selected,result))=outputs::read_values(db,params![vec![id.to_string()]])?.pop() {
        if selected!=id.to_string() {return Err(StoreError::Internal);}
        value.result=Some(result);
    }
    Ok(value)
}

pub(super) fn select(db: &Connection,sql: &str,values: impl pg::Params) -> Result<Vec<RunnerCommand>> {
    let mut statement=db.prepare(sql)?;
    let ids=statement.query_map(values,|row|row.get::<_,String>(0))?
        .map(|row|row?.parse().map_err(|_|StoreError::Internal)).collect::<Result<Vec<CommandId>>>()?;
    for_ids(db,&ids)
}

fn values(value: &RunnerCommand) -> Vec<pg::Value> {
    params![value.id.to_string(),value.stream_id.to_string(),value.runner_id.to_string(),value.ownership_epoch,
        kind_name(value.kind),state_name(value.state),value.intent_key,value.created_unix_ms]
}

fn children(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<()> {
    workspaces::write(tx,value.id,value.workspace_spec.as_ref())?;
    agents::write(tx,value.id,value.agent_spec.as_ref())?;
    outputs::write(tx,value.id,value.result.as_ref())?;
    progress(tx,value)
}

pub(super) fn progress(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<()> {
    if let Some(progress)=&value.agent_progress {
        tx.execute("INSERT INTO command_progress(command_id,session_id,message_id,phase,summary_utf8) VALUES($1,$2,$3,$4,$5)
            ON CONFLICT(command_id) DO UPDATE SET session_id=EXCLUDED.session_id,message_id=EXCLUDED.message_id,
            phase=EXCLUDED.phase,summary_utf8=EXCLUDED.summary_utf8",
            params![value.id.to_string(),progress.session_id,progress.message_id,phase_name(progress.phase),progress.summary.as_bytes()])?;
    } else {
        tx.execute("DELETE FROM command_progress WHERE command_id=$1",[value.id.to_string()])?;
    }
    Ok(())
}

/// Progress/acknowledgement never rewrite the immutable execution inputs.
/// The explicit callers only change state/progress; other mutations use save.
pub(super) fn save_observation(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<()> {
    update_observation_row(tx,value)?;
    progress(tx,value)?;
    super::intent_state::observe(tx,value.id)
}

fn update_observation_row(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<()> {
    let changed=tx.execute("UPDATE commands SET state=$6 WHERE id=$1 AND stream_id=$2 AND runner_id=$3
        AND ownership_epoch=$4 AND kind=$5",params![value.id.to_string(),value.stream_id.to_string(),
            value.runner_id.to_string(),value.ownership_epoch,kind_name(value.kind),state_name(value.state)])?;
    if changed!=1 {return Err(StoreError::WorkConflict);}
    Ok(())
}

pub(super) fn save_result(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<()> {
    // Completion may release admission slots for other runners.
    tx.wake_all_on_commit();
    update_observation_row(tx,value)?;
    outputs::write(tx,value.id,value.result.as_ref())?;
    progress(tx,value)?;
    super::intent_state::observe(tx,value.id)
}

pub(super) fn insert(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<()> {
    super::runner_identities::require_command(tx,value)?;
    tx.execute("INSERT INTO commands(id,stream_id,runner_id,ownership_epoch,kind,state,intent_key,created_ms)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8)",values(value))?;
    children(tx,value)?;
    if value.state == CommandState::Pending {
        tx.wake_runner_on_commit(value.runner_id);
        if factory_protocol::directs::reports_agent_startup(value)
            || (value.kind == CommandKind::PrepareWorkspace && factory_protocol::directs::startup_step(value.agent_progress.as_ref()).is_some()) {
            tx.log_work_on_commit(value);
        }
    }
    super::intent_state::observe(tx,value.id)
}

pub(super) fn save(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<()> {
    save_record(tx,value)?;
    if value.state == CommandState::Pending { tx.wake_runner_on_commit(value.runner_id); }
    super::intent_state::observe(tx,value.id)
}

// Migration writes original records before all canonical-state tables exist.
// Only live business writes may derive new intent transitions.
fn save_record(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<()> {
    let changed=tx.execute("UPDATE commands SET stream_id=$2,runner_id=$3,ownership_epoch=$4,kind=$5,state=$6,
        intent_key=$7,created_ms=$8 WHERE id=$1",values(value))?;
    if changed!=1 {return Err(StoreError::NotFound);}
    children(tx,value)
}

fn fields(value: &serde_json::Value,allowed: &[&str]) -> anyhow::Result<()> {
    let object=value.as_object().ok_or_else(||anyhow::anyhow!("Expected a legacy command object"))?;
    anyhow::ensure!(object.keys().all(|key|allowed.contains(&key.as_str())),
        "Legacy command contains unmodeled attributes; migration would lose data");
    Ok(())
}

fn removal(value: &serde_json::Value) -> anyhow::Result<()> {
    fields(value,&["runtime","daemon_id","observed_unix_ms"])?;
    fields(&value["runtime"],&["container_id","started_at"])
}

fn legacy(raw: &str) -> anyhow::Result<RunnerCommand> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    fields(&value,&["id","intent_key","stream_id","runner_id","ownership_epoch","kind","state","result",
        "workspace_spec","agent_spec","agent_progress","created_unix_ms"])?;
    if let Some(workspace)=value.get("workspace_spec").filter(|v|!v.is_null()) {
        fields(workspace,&["target_git","setup","checkpoint","project_id","branch","base_branch"])?;
        if let Some(setup)=workspace.get("setup").filter(|v|!v.is_null()) {
            fields(setup,&["repository_source","runner_id","repository_path","service_registration","harness"])?;
        }
        if let Some(checkpoint)=workspace.get("checkpoint").filter(|v|!v.is_null()) {
            fields(checkpoint,&["command_id","commit","bundle_sha256","bundle_bytes"])?;
        }
    }
    if let Some(agent)=value.get("agent_spec").filter(|v|!v.is_null()) {
        fields(agent,&["factory_handoff","user_prompt","discussion","manual_turn","defer_publication","repo_skills",
            "factory_skills","local_mcps","remote_mcps","files","role","review_of","review_source","images","read_only",
            "continuation","prompt","profile"])?;
        if let Some(continuation)=agent.get("continuation").filter(|v|!v.is_null()) {
            fields(continuation,&["root_command_id","previous_command_id"])?;
        }
        for kind in ["images","files","remote_mcps"] {
            if let Some(array)=agent.get(kind) {
                for item in array.as_array().ok_or_else(||anyhow::anyhow!("Invalid command input array"))? {
                    fields(item,if kind=="remote_mcps" {&["id","name","revision"]} else {&["name","mime","data"]})?;
                }
            }
        }
    }
    if let Some(progress)=value.get("agent_progress").filter(|v|!v.is_null()) {
        fields(progress,&["session_id","message_id","phase","summary"])?;
    }
    if let Some(result)=value.get("result").filter(|v|!v.is_null()) {
        validate_output(result)?;
    }
    Ok(serde_json::from_value(value)?)
}

pub(super) fn validate_output(result: &serde_json::Value) -> anyhow::Result<()> {
        let object=result.as_object().ok_or_else(||anyhow::anyhow!("Invalid command output"))?;
        let variant=["git_summary","review","integration","review_error","checkpoint","checkpoint_error",
            "status","workspace","workspace_error","agent"].into_iter().find(|key|object.contains_key(*key))
            .ok_or_else(||anyhow::anyhow!("Unknown command output variant"))?;
        fields(result,match variant {
            "git_summary"=>&["git_summary","git_succeeded"],
            "status"=>if matches!(result["status"].as_str(),Some("ready"|"unsupported")) {&["status","version"]} else {&["status"]},
            "review"=>&["review"],"integration"=>&["integration"],"review_error"=>&["review_error"],
            "checkpoint"=>&["checkpoint"],"checkpoint_error"=>&["checkpoint_error"],
            "workspace"=>&["workspace"],"workspace_error"=>&["workspace_error"],_=>&["agent"],
        })?;
        match variant {
            "review"=>{
                fields(&result["review"],&["checkpoint","target_commit","candidate_commit","tree","image","test_exit_code","removal","log_path"])?;
                removal(&result["review"]["removal"])?;
            }
            "integration"=>fields(&result["integration"],&["review_command","target_branch","previous_commit","commit"])?,
            "checkpoint"=>fields(&result["checkpoint"],&["commit","parent","tree","bundle_path","bundle_sha256","bundle_bytes","manifest_path"])?,
            "workspace"=>fields(&result["workspace"],&["path","branch","base_commit"])?,
            "agent"=>fields(&result["agent"],&["session_id","message_id","phase","summary"])?,
            _=>{},
        }
    Ok(())
}

/// Do not register until all callers/views/purge paths agree on this schema.
pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_commands.sql"))?;
    tx.execute_batch(include_str!("../../postgres/074_command_harness.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,id,stream_id,runner_id,state,data FROM commands
            WHERE rowid>$1 ORDER BY rowid LIMIT 16")?;
        let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?,
            row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,String>(4)?,row.get::<_,String>(5)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {break;}
        for (rowid,id,stream,runner,state,raw) in rows {
            let value=legacy(&raw).map_err(|error|anyhow::anyhow!("Command migration blocked at row {rowid}: {error}"))?;
            anyhow::ensure!(value.id.to_string()==id && value.stream_id.to_string()==stream
                && value.runner_id.to_string()==runner && state_name(value.state)==state,
                "Command migration blocked: identity/state mismatch at row {rowid}");
            save_record(tx,&value).map_err(|error|anyhow::anyhow!("Command migration write failed at row {rowid}: {error:?}"))?;
            anyhow::ensure!(load(tx,value.id).map_err(|e|anyhow::anyhow!("{e:?}"))?==value,
                "Command migration blocked: relational round-trip differs at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE commands ALTER COLUMN ownership_epoch SET NOT NULL,
        ALTER COLUMN kind SET NOT NULL,ALTER COLUMN created_ms SET NOT NULL,
        DROP COLUMN IF EXISTS desktop_metadata,DROP COLUMN IF EXISTS archive_metadata,
        DROP COLUMN IF EXISTS input_hashes,DROP COLUMN data")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(id: CommandId,project: ProjectId,ticket: TicketId,stream: StreamId,runner: RunnerId) -> RunnerCommand {
        RunnerCommand {
            id,stream_id:stream,runner_id:runner,ownership_epoch:u64::MAX,kind:CommandKind::RunAgent,
            state:CommandState::Accepted,intent_key:Some("INT-42".into()),created_unix_ms:u64::MAX,
            workspace_spec:Some(WorkspaceSpec {
                project_id:project,branch:"work/original".into(),base_branch:"main".into(),
                checkpoint:Some(CheckpointImport {command_id:id,commit:"a".repeat(40),
                    bundle_sha256:"b".repeat(64),bundle_bytes:u64::MAX}),
                setup:Some(ProjectSetup {runner_id:runner,repository_source:"factory:managed".into(),
                    repository_path:"C:\\source\\λ".into(),service_registration:String::new(),
                    harness:Some(serde_json::json!({"instructions":["AGENTS.md","原始\u{0}路径","AGENTS.md"],"mcp":{"servers":{}}}))}),
                target_git:Some(TargetGitPlan {resume:true,commit:true,commit_message:Some("Original\ncommit".into()),
                    tag:Some(TargetTag::Named {name:"v1.2.3".into()}),push:true,remote:Some("origin".into())}),
            }),
            agent_spec:Some(AgentSpec {
                factory_handoff:true,user_prompt:Some(String::new()),discussion:true,manual_turn:true,defer_publication:true,
                repo_skills:Some(vec!["same".into(),"same".into(),"other".into()]),
                factory_skills:vec![FactorySkillRef {id:"skill".into(),version:u32::MAX}],
                local_mcps:vec![LocalMcp {id:"mcp".into(),name:"Original MCP".into(),
                    command:vec!["tool".into(),"--literal".into(),"{\"original\":true}".into(),String::new()],
                    runners:vec![runner,runner],all_runners:true,excluded_runners:vec![runner]}],
                remote_mcps:vec![RemoteMcpRef {id:"remote".into(),name:"Remote MCP".into(),revision:Revision(u64::MAX)}],
                files:vec![PromptFile {name:"original.bin".into(),mime:"application/octet-stream".into(),data:"AP9B".into()}],
                images:vec![PromptImage {name:"original.png".into(),mime:"image/png".into(),data:"AP9B".into()}],
                role:String::new(),review_of:Some(ticket),review_source:Some(id),read_only:false,
                continuation:Some(SessionContinuation {root_command_id:id,previous_command_id:id}),
                prompt:"Original\0λ\\u0000".into(),
                profile:ExecutionProfile {toolchain:"Rust".into(),start_command:"cargo run".into(),
                    test_command:"cargo test".into(),provider_id:"provider".into(),model_id:"model".into(),
                    context_planning:Some(ContextPlanning {tokenizer:ContextTokenizer::O200kBase,knowledge_tokens:16384})},
            }),
            agent_progress:Some(AgentProgress {session_id:"session".into(),message_id:"message".into(),
                phase:AgentPhase::Finalizing,summary:"Current\0progress λ".into()}),
            result:Some(CommandOutput::Agent {agent:AgentProgress {session_id:"result-session".into(),message_id:"result-message".into(),
                phase:AgentPhase::Succeeded,summary:"Distinct\0result λ".into()}}),
        }
    }

    fn result_variants(id: CommandId) -> Vec<CommandOutput> {
        vec![
            CommandOutput::TargetGit {git_summary:"Git\0λ".into(),git_succeeded:false},
            CommandOutput::Review {review:ReviewResult {checkpoint:id,target_commit:"a".repeat(40),
                candidate_commit:"b".repeat(40),tree:"c".repeat(40),image:"image".into(),test_exit_code:-3,
                removal:RemovalProof {runtime:RuntimeRef {container_id:"d".repeat(64),started_at:"original".into()},
                    daemon_id:"daemon".into(),observed_unix_ms:u64::MAX},log_path:"original.log".into()}},
            CommandOutput::Integration {integration:IntegrationResult {review_command:id,target_branch:"main".into(),
                previous_commit:"a".repeat(40),commit:"b".repeat(40)}},
            CommandOutput::ReviewError {review_error:"Review\0λ".into()},
            CommandOutput::Checkpoint {checkpoint:GitCheckpoint {commit:"a".repeat(40),parent:"b".repeat(40),
                tree:"c".repeat(40),bundle_path:"original.bundle".into(),bundle_sha256:"d".repeat(64),
                bundle_bytes:u64::MAX,manifest_path:"original.manifest".into()}},
            CommandOutput::CheckpointError {checkpoint_error:"Checkpoint\0λ".into()},
            CommandOutput::OpenCode(OpenCodeStatus::NotConfigured),
            CommandOutput::OpenCode(OpenCodeStatus::Ready {version:"1.2.3".into()}),
            CommandOutput::OpenCode(OpenCodeStatus::Unsupported {version:"0.1.0".into()}),
            CommandOutput::OpenCode(OpenCodeStatus::Unavailable),
            CommandOutput::Workspace {workspace:Workspace {path:"C:\\work\\λ".into(),branch:"work".into(),base_commit:"a".repeat(40)}},
            CommandOutput::WorkspaceError {workspace_error:"Workspace\0λ".into()},
            CommandOutput::Agent {agent:AgentProgress {session_id:"session".into(),message_id:"message".into(),
                phase:AgentPhase::Unknown,summary:"Agent\0λ".into()}},
        ]
    }

    #[test]
    fn stateless_command_decoder_preserves_all_result_variants_and_rejects_silently_ignored_fields() {
        let value=example(CommandId::new(),ProjectId::new(),TicketId::new(),StreamId::new(),RunnerId::new());
        for result in result_variants(value.id) {
            let mut command=value.clone();
            command.result=Some(result);
            assert_eq!(legacy(&serde_json::to_string(&command).unwrap()).unwrap(),command);
        }
        for path in ["root","agent","continuation","workspace","checkpoint","result","removal"] {
            let mut command=value.clone();
            if path=="removal" {command.result=Some(result_variants(command.id)[1].clone());}
            let mut raw=serde_json::to_value(&command).unwrap();
            let object=match path {
                "root"=>&mut raw,"agent"=>&mut raw["agent_spec"],"continuation"=>&mut raw["agent_spec"]["continuation"],
                "workspace"=>&mut raw["workspace_spec"],"checkpoint"=>&mut raw["workspace_spec"]["checkpoint"],
                "removal"=>&mut raw["result"]["review"]["removal"],_=>&mut raw["result"],
            };
            object["unmodeled"]=serde_json::json!({"retain":"original"});
            assert!(legacy(&raw.to_string()).is_err(),"path={path}");
        }
    }

    #[test]
    fn stateless_command_enums_have_total_explicit_scalar_mappings() {
        for kind in [CommandKind::CheckOpenCode,CommandKind::PrepareWorkspace,CommandKind::RunAgent,
            CommandKind::Checkpoint,CommandKind::ReviewCheckpoint,CommandKind::IntegrateReview,CommandKind::TargetGit] {
            assert_eq!(read_kind(kind_name(kind)).unwrap(),kind);
            assert_eq!(serde_json::to_value(kind).unwrap().as_str(),Some(kind_name(kind)));
        }
        for state in [CommandState::Pending,CommandState::Accepted,CommandState::Succeeded,CommandState::Failed] {
            assert_eq!(read_state(state_name(state)).unwrap(),state);
            assert_eq!(serde_json::to_value(state).unwrap().as_str(),Some(state_name(state)));
        }
        for phase in [AgentPhase::Starting,AgentPhase::Running,AgentPhase::WaitingInput,AgentPhase::Finalizing,
            AgentPhase::Unknown,AgentPhase::Succeeded,AgentPhase::Failed,AgentPhase::Interrupted] {
            assert_eq!(read_phase(phase_name(phase)).unwrap(),phase);
            assert_eq!(serde_json::to_value(phase).unwrap().as_str(),Some(phase_name(phase)));
        }
        assert!(read_kind("unmodeled").is_err());
        assert!(read_state("unmodeled").is_err());
        assert!(read_phase("unmodeled").is_err());
        for forbidden in ["json","data","prompt","summary"] {assert!(!HEADER.contains(forbidden));}
    }

    fn legacy_database() -> Connection {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE projects(id text PRIMARY KEY,logo_digest text);
            CREATE TABLE tickets(id text PRIMARY KEY,execution_command text,status text);
            CREATE TABLE validations(ticket_id text,source_id text,reviewer_id text,retired integer);
            CREATE TABLE deleted_intents(ticket_id text PRIMARY KEY);
            CREATE TABLE ticket_attachments(blob_digest text);
            CREATE TABLE direct_pending_attachments(blob_digest text);
            CREATE TABLE session_prompt_queue_attachments(blob_digest text);
            CREATE TABLE deferred_turn_attachments(blob_digest text);
            CREATE TABLE commands(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
                id text PRIMARY KEY,stream_id text NOT NULL,runner_id text NOT NULL,state text NOT NULL,
                data text NOT NULL CONSTRAINT commands_data_check CHECK(data IS JSON))").unwrap();
        db.execute_batch(include_str!("../../postgres/relational_binary.sql")).unwrap();
        db.execute_batch(&super::super::intent_state::lifecycle_sql()).unwrap();
        db
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_command_migration_round_trips_all_results_inputs_relationships_and_original_native_nuls() {
        let mut db=legacy_database();
        let project=ProjectId::new();
        let ticket=TicketId::new();
        let stream=StreamId::new();
        let runner=RunnerId::new();
        db.execute("INSERT INTO projects(id) VALUES($1)",[project.to_string()]).unwrap();
        db.execute("INSERT INTO tickets(id) VALUES($1)",[ticket.to_string()]).unwrap();
        let reference=CommandId::new();
        let mut expected=Vec::new();
        let mut reference_value=example(reference,project,ticket,stream,runner);
        reference_value.agent_progress.as_mut().unwrap().summary=format!("Original\0λ{}", "🙂".repeat(1000));
        expected.push(reference_value);
        for result in result_variants(reference) {
            let mut value=example(CommandId::new(),project,ticket,stream,runner);
            value.result=Some(result);
            expected.push(value);
        }
        for _ in 0..20 {
            let mut value=example(CommandId::new(),project,ticket,stream,runner);
            value.agent_spec=None;value.workspace_spec=None;value.agent_progress=None;value.result=None;
            value.kind=CommandKind::CheckOpenCode;value.intent_key=None;
            expected.push(value);
        }
        for value in &expected {
            db.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,$2,$3,$4,$5)",
                params![value.id.to_string(),stream.to_string(),runner.to_string(),state_name(value.state),
                    serde_json::to_string(value).unwrap()]).unwrap();
        }
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        {
            let tx=db.read_transaction().unwrap();
            assert_eq!(for_ids(&tx,&expected.iter().map(|value|value.id).collect::<Vec<_>>()).unwrap(),expected);
            assert_eq!(for_ids(&tx,&[expected[2].id,expected[0].id,expected[2].id]).unwrap(),
                vec![expected[2].clone(),expected[0].clone(),expected[2].clone()]);
            assert!(matches!(load(&tx,CommandId::new()),Err(StoreError::NotFound)));
            let metadata=list_for_ids(&tx,&[expected[0].id]).unwrap().pop().unwrap();
            let agent=metadata.agent_spec.as_ref().unwrap();
            assert!(agent.prompt.is_empty());
            assert!(agent.files.is_empty() && agent.images.is_empty() && agent.local_mcps.is_empty());
            assert!(agent.profile.toolchain.is_empty() && agent.profile.start_command.is_empty()
                && agent.profile.test_command.is_empty());
            assert_eq!(agent.profile.provider_id,expected[0].agent_spec.as_ref().unwrap().profile.provider_id);
            assert_eq!(metadata.ownership_epoch,u64::MAX);
            assert_eq!(metadata.created_unix_ms,u64::MAX);
            let preview=&metadata.agent_progress.as_ref().unwrap().summary;
            assert_eq!(preview.chars().count(),160);
            assert!(preview.ends_with('…') && preview.starts_with("Original\0λ"));
            assert!(metadata.workspace_spec.as_ref().unwrap().target_git.as_ref().unwrap().commit_message.is_none());
            assert!(metadata.workspace_spec.as_ref().unwrap().setup.as_ref().unwrap().harness.is_none());
            assert!(serde_json::to_vec(&metadata).unwrap().len()<8_000);
            assert_eq!(load(&tx,expected[0].id).unwrap(),expected[0],"List reads must not change originals");
        }
        let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
            WHERE table_schema=current_schema() AND table_name='commands'
                AND column_name IN ('data','archive_metadata','desktop_metadata','input_hashes')",[],|row|row.get(0)).unwrap();
        assert_eq!(legacy_columns,0);
        let blobs:u64=db.query_row("SELECT count(*) FROM input_blobs",[],|row|row.get(0)).unwrap();
        assert_eq!(blobs,1,"Ordered image/file owners share the original binary, not serialized input documents");
        {
            let tx=db.transaction().unwrap();
            let mut observed=expected[0].clone();
            observed.agent_spec=None;
            observed.workspace_spec=None;
            observed.result=None;
            observed.agent_progress.as_mut().unwrap().summary="New\0observation".into();
            save_observation(&tx,&observed).unwrap();
            let stored=load(&tx,observed.id).unwrap();
            assert_eq!(stored.agent_spec,expected[0].agent_spec);
            assert_eq!(stored.workspace_spec,expected[0].workspace_spec);
            assert_eq!(stored.result,expected[0].result);
            assert_eq!(stored.agent_progress,observed.agent_progress);
            let mut stale=observed.clone();
            stale.ownership_epoch=0;
            assert!(matches!(save_observation(&tx,&stale),Err(StoreError::WorkConflict)));
            let mut completed=stored;
            completed.state=CommandState::Failed;
            completed.result=Some(CommandOutput::WorkspaceError {workspace_error:"Original\0failure".into()});
            save_result(&tx,&completed).unwrap();
            assert_eq!(load(&tx,completed.id).unwrap(),completed);
            tx.commit().unwrap();
        }
        let mut changed=expected[0].clone();
        changed.agent_spec.as_mut().unwrap().repo_skills=None;
        changed.agent_spec.as_mut().unwrap().local_mcps.clear();
        changed.agent_spec.as_mut().unwrap().remote_mcps.clear();
        changed.agent_spec.as_mut().unwrap().files.clear();
        changed.agent_spec.as_mut().unwrap().images.clear();
        changed.workspace_spec=None;changed.result=None;changed.agent_progress=None;
        let tx=db.transaction().unwrap();
        save(&tx,&changed).unwrap();
        assert_eq!(load(&tx,changed.id).unwrap(),changed);
        assert_eq!(load(&tx,expected[1].id).unwrap(),expected[1]);
        tx.commit().unwrap();
    }

    #[test]
    fn relational_command_migration_rolls_back_unmodeled_fields_or_identity_mismatch() {
        for mismatch in [false,true] {
            let mut db=legacy_database();
            let value=example(CommandId::new(),ProjectId::new(),TicketId::new(),StreamId::new(),RunnerId::new());
            let mut raw=serde_json::to_value(&value).unwrap();
            if mismatch {raw["runner_id"]=serde_json::json!(RunnerId::new());}
            else {raw["agent_spec"]["unmodeled"]=serde_json::json!({"retain":"original"});}
            let original=raw.to_string();
            db.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,$2,$3,$4,$5)",
                params![value.id.to_string(),value.stream_id.to_string(),value.runner_id.to_string(),state_name(value.state),original]).unwrap();
            {
                let tx=db.transaction().unwrap();
                assert!(migrate(&tx).is_err());
            }
            let restored:String=db.query_row("SELECT data FROM commands WHERE id=$1",[value.id.to_string()],|row|row.get(0)).unwrap();
            assert_eq!(restored,original);
        }
    }
}
