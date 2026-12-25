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
    if update_observation_row(tx,value)? {tx.wake_runner_on_commit(value.runner_id);}
    progress(tx,value)?;
    super::intent_state::observe(tx,value.id)
}

fn update_observation_row(tx: &Transaction<'_>,value: &RunnerCommand) -> Result<bool> {
    // ACK/state transitions change the inbox. Progress-only telemetry must not
    // wake that inbox and feed its own observation back into execution.
    tx.query_row("WITH previous AS MATERIALIZED (
        SELECT id,state FROM commands WHERE id=$1 AND stream_id=$2 AND runner_id=$3
            AND ownership_epoch=$4 AND kind=$5)
        UPDATE commands c SET state=$6 FROM previous p WHERE c.id=p.id
        RETURNING p.state IS DISTINCT FROM c.state",
        params![value.id.to_string(),value.stream_id.to_string(),value.runner_id.to_string(),
            value.ownership_epoch,kind_name(value.kind),state_name(value.state)],|r|r.get(0))
        .optional()?.ok_or(StoreError::WorkConflict)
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
#[path = "../../tests/unit/store/command_storage/tests.rs"]
mod tests;
