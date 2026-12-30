//! Bounded desktop metadata, never an execution payload.
//! The legacy desktop wire shape is assembled in Rust; SQL reads typed columns.
use super::*;

const AGENT_COLUMNS: &str = "command_id,role,read_only,factory_handoff,discussion,manual_turn,
    defer_publication,merge_source,merge_recovery,reviewed_merger,review_of,review_source,
    continuation_root,continuation_previous,provider_id,model_id,reasoning_variant";
const PROGRESS_COLUMNS: &str = "command_id AS progress_id,session_id,message_id,phase,
    substring(summary_utf8 FROM 1 FOR 644) AS preview";
const RESULT_COLUMNS: &str = "command_id AS result_id,agent_session_id,agent_message_id,agent_phase,
    substring(agent_summary_utf8 FROM 1 FOR 644) AS result_preview,publication_confirmed,publication_blocked";

// A byte prefix may end in the middle of a UTF-8 character. Invalid bytes in
// the interior are still an error; neither originals nor persisted text change.
fn preview(bytes: Vec<u8>) -> pg::Result<String> {
    let text=match std::str::from_utf8(&bytes) {
        Ok(text)=>text,
        Err(error) if error.error_len().is_none()=>std::str::from_utf8(&bytes[..error.valid_up_to()])
            .map_err(|_|pg::Error::Conversion)?,
        Err(_)=>return Err(pg::Error::Conversion),
    };
    if text.chars().count()>160 {
        Ok(text.chars().take(159).chain(std::iter::once('…')).collect())
    } else {Ok(text.to_owned())}
}

fn markers(source: Option<String>,recovery: bool,reviewed: bool) -> String {
    if let Some(id)=source {format!("{DIRECT_MERGE_PREFIX}{id}")}
    else {
        let mut lines=vec![String::new()];
        if recovery || reviewed {lines.push(if recovery {MERGER_RECOVERY_PROMPT_MARKER.into()} else {String::new()});}
        if reviewed {lines.push(REVIEWED_MERGER_POLICY.into());}
        lines.join("\n")
    }
}

// Presence uses the local journal for agent setup. Only continuations need
// agent metadata to identify the session; workspace probes need registration.
pub(in crate::store) fn presence(db:&Connection,sql:&str,values:impl pg::Params)->Result<Vec<RunnerCommand>> {
    // Keep the headers from the window scan instead of sorting IDs and
    // fetching every selected command again through its primary key.
    let mut statement=db.prepare(&format!("WITH candidates AS ({sql})
        SELECT {HEADER} FROM candidates x WHERE (rowid=latest OR rowid IS NULL)
            AND (kind='prepare_workspace' OR NOT EXISTS(
                SELECT 1 FROM session_closures sc WHERE sc.root_command_id=x.root))
        ORDER BY rowid NULLS FIRST"))?;
    let rows=statement.query_map(values,header)?.collect::<pg::Result<Vec<_>>>()?;
    let ids=rows.iter().map(|c|c.id).collect::<Vec<_>>();
    let workspaces=rows.iter().filter(|c|c.kind==CommandKind::PrepareWorkspace)
        .map(|c|c.id.to_string()).collect::<Vec<_>>();
    let mut commands=rows.into_iter().map(|c|(c.id,c)).collect::<BTreeMap<_,_>>();
    let agents=commands.values().filter(|c|c.kind==CommandKind::RunAgent)
        .map(|c|c.id.to_string()).collect::<Vec<_>>();
    if !agents.is_empty() {read_agents(db,&mut commands,params![agents])?;}
    if !workspaces.is_empty() {workspaces::read_metadata(db,&mut commands,params![workspaces])?;}
    ids.into_iter().map(|id|commands.remove(&id).ok_or(StoreError::Internal)).collect()
}

pub(super) fn for_ids(db: &Connection,requested: &[CommandId]) -> Result<Vec<RunnerCommand>> {
    if requested.is_empty() {return Ok(Vec::new());}
    let keys=requested.iter().map(ToString::to_string).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    let values=params![keys];
    // Each optional relation has command_id as its primary key. Keep all
    // three independent: a terminal result can coexist with live progress.
    let mut statement=db.prepare(&format!("SELECT {HEADER},a.*,p.*,r.* FROM commands c
        LEFT JOIN (SELECT {AGENT_COLUMNS},{AGENT_WITHOUT_USER_INPUT} AS without_user_input
            FROM command_agents) a ON a.command_id=c.id
        LEFT JOIN (SELECT {PROGRESS_COLUMNS} FROM command_progress) p ON p.progress_id=c.id
        LEFT JOIN (SELECT {RESULT_COLUMNS} FROM command_results WHERE kind='agent') r ON r.result_id=c.id
        WHERE c.id=ANY($1::text[])"))?;
    let mut commands=statement.query_map(values.clone(),list_command)?
        .map(|row|row.map(|command|(command.id,command))).collect::<pg::Result<BTreeMap<_,_>>>()?;
    workspaces::read_metadata(db,&mut commands,values)?;
    // Missing historical references are omitted, matching an SQL membership
    // query. Execution loaders deliberately require every requested ID.
    Ok(requested.iter().filter_map(|id|commands.get(id).cloned()).collect())
}

fn read_agents(db:&Connection,commands:&mut BTreeMap<CommandId,RunnerCommand>,values:Vec<pg::Value>)->Result<()> {
    let mut statement=db.prepare(&format!("SELECT {AGENT_COLUMNS}, NULL::boolean AS without_user_input
        FROM command_agents WHERE command_id=ANY($1::text[]) AND continuation_root IS NOT NULL"))?;
    for row in statement.query_map(values,|row|Ok((row.get::<_,String>("command_id")?,agent(row)?)))? {
        let (id,agent)=row?;
        selected(commands,&id)?.agent_spec=Some(agent);
    }
    Ok(())
}

fn agent(row:&pg::Row)->pg::Result<AgentSpec> {
    Ok(AgentSpec {
        role:row.get("role")?,read_only:row.get("read_only")?,factory_handoff:row.get("factory_handoff")?,
        discussion:row.get("discussion")?,manual_turn:row.get("manual_turn")?,defer_publication:row.get("defer_publication")?,
        review_of:row.get::<_,Option<String>>("review_of")?.map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        review_source:row.get::<_,Option<String>>("review_source")?.map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        continuation:row.get::<_,Option<String>>("continuation_root")?.map(|root|Ok::<_,pg::Error>(SessionContinuation {
            root_command_id:root.parse().map_err(|_|pg::Error::Conversion)?,
            previous_command_id:row.get::<_,String>("continuation_previous")?.parse().map_err(|_|pg::Error::Conversion)?,
        })).transpose()?,
        prompt:markers(row.get("merge_source")?,row.get("merge_recovery")?,row.get("reviewed_merger")?),
        profile:ExecutionProfile {provider_id:row.get("provider_id")?,model_id:row.get("model_id")?,
            reasoning_variant:row.get("reasoning_variant")?,..Default::default()},
        // Preserve the empty sentinel, but never expose the original text here.
        user_prompt:(row.get::<_,Option<bool>>("without_user_input")? == Some(true)).then(String::new),
        repo_skills:None,factory_skills:Vec::new(),local_mcps:Vec::new(),remote_mcps:Vec::new(),
        files:Vec::new(),images:Vec::new(),
    })
}

fn list_command(row:&pg::Row)->pg::Result<RunnerCommand> {
    let mut command=header(row)?;
    if row.get::<_,Option<String>>("command_id")?.is_some() {command.agent_spec=Some(agent(row)?);}
    if row.get::<_,Option<String>>("progress_id")?.is_some() {
        command.agent_progress=Some(AgentProgress {
            session_id:row.get("session_id")?,message_id:row.get("message_id")?,
            phase:read_phase(&row.get::<_,String>("phase")?)?,summary:preview(row.get("preview")?)?,
        });
    }
    if row.get::<_,Option<String>>("result_id")?.is_some() {
        command.result=Some(CommandOutput::Agent {agent:AgentProgress {
            session_id:row.get("agent_session_id")?,message_id:row.get("agent_message_id")?,
            phase:read_phase(&row.get::<_,String>("agent_phase")?)?,
            summary:match (row.get::<_,bool>("publication_blocked")?,row.get::<_,bool>("publication_confirmed")?) {
                (true,_)=>PUBLICATION_BLOCKED_PREFIX.into(),
                (_,true)=>PUBLICATION_CONFIRMED_PREFIX.into(),
                _=>preview(row.get("result_preview")?)?,
            },
        }});
    }
    Ok(command)
}

#[cfg(test)]
#[path = "../../../tests/unit/store/command_storage/list/tests.rs"]
mod tests;
