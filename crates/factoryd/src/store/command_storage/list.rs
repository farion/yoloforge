//! Bounded desktop metadata, never an execution payload.
//! The legacy desktop wire shape is assembled in Rust; SQL reads typed columns.
use super::*;

const AGENT_COLUMNS: &str = "command_id,role,read_only,factory_handoff,discussion,manual_turn,
    defer_publication,merge_source,merge_recovery,reviewed_merger,review_of,review_source,
    continuation_root,continuation_previous,provider_id,model_id";
const PROGRESS_COLUMNS: &str = "command_id,session_id,message_id,phase,
    substring(summary_utf8 FROM 1 FOR 644) AS preview";
const RESULT_COLUMNS: &str = "command_id,agent_session_id,agent_message_id,agent_phase,
    substring(agent_summary_utf8 FROM 1 FOR 644) AS preview,publication_confirmed,publication_blocked";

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

pub(super) fn for_ids(db: &Connection,requested: &[CommandId]) -> Result<Vec<RunnerCommand>> {
    if requested.is_empty() {return Ok(Vec::new());}
    let keys=requested.iter().map(ToString::to_string).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    let values=params![keys];
    let mut statement=db.prepare(&format!("SELECT {HEADER} FROM commands WHERE id=ANY($1::text[])"))?;
    let mut commands=statement.query_map(values.clone(),header)?
        .map(|row|row.map(|command|(command.id,command))).collect::<pg::Result<BTreeMap<_,_>>>()?;
    let mut statement=db.prepare(&format!("SELECT {AGENT_COLUMNS}, {AGENT_WITHOUT_USER_INPUT} AS without_user_input
        FROM command_agents WHERE command_id=ANY($1::text[])"))?;
    for row in statement.query_map(values.clone(),|row|Ok((row.get::<_,String>("command_id")?,AgentSpec {
        role:row.get("role")?,read_only:row.get("read_only")?,factory_handoff:row.get("factory_handoff")?,
        discussion:row.get("discussion")?,manual_turn:row.get("manual_turn")?,defer_publication:row.get("defer_publication")?,
        review_of:row.get::<_,Option<String>>("review_of")?.map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        review_source:row.get::<_,Option<String>>("review_source")?.map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        continuation:row.get::<_,Option<String>>("continuation_root")?.map(|root|Ok::<_,pg::Error>(SessionContinuation {
            root_command_id:root.parse().map_err(|_|pg::Error::Conversion)?,
            previous_command_id:row.get::<_,String>("continuation_previous")?.parse().map_err(|_|pg::Error::Conversion)?,
        })).transpose()?,
        prompt:markers(row.get("merge_source")?,row.get("merge_recovery")?,row.get("reviewed_merger")?),
        profile:ExecutionProfile {provider_id:row.get("provider_id")?,model_id:row.get("model_id")?,..Default::default()},
        // Preserve the empty sentinel, but never expose the original text here.
        user_prompt:(row.get::<_,Option<bool>>("without_user_input")? == Some(true)).then(String::new),
        repo_skills:None,factory_skills:Vec::new(),local_mcps:Vec::new(),remote_mcps:Vec::new(),
        files:Vec::new(),images:Vec::new(),
    })))? {
        let (id,agent)=row?;
        selected(&mut commands,&id)?.agent_spec=Some(agent);
    }
    workspaces::read_metadata(db,&mut commands,values.clone())?;
    let mut statement=db.prepare(&format!("SELECT {PROGRESS_COLUMNS} FROM command_progress WHERE command_id=ANY($1::text[])"))?;
    for row in statement.query_map(values.clone(),|row|Ok((row.get::<_,String>("command_id")?,AgentProgress {
        session_id:row.get("session_id")?,message_id:row.get("message_id")?,
        phase:read_phase(&row.get::<_,String>("phase")?)?,summary:preview(row.get("preview")?)?,
    })))? {
        let (id,progress)=row?;
        selected(&mut commands,&id)?.agent_progress=Some(progress);
    }
    let mut statement=db.prepare(&format!("SELECT {RESULT_COLUMNS} FROM command_results
        WHERE command_id=ANY($1::text[]) AND kind='agent'"))?;
    for row in statement.query_map(values,|row|Ok((row.get::<_,String>("command_id")?,AgentProgress {
        session_id:row.get("agent_session_id")?,message_id:row.get("agent_message_id")?,
        phase:read_phase(&row.get::<_,String>("agent_phase")?)?,
        summary:match (row.get::<_,bool>("publication_blocked")?,row.get::<_,bool>("publication_confirmed")?) {
            (true,_)=>PUBLICATION_BLOCKED_PREFIX.into(),
            (_,true)=>PUBLICATION_CONFIRMED_PREFIX.into(),
            _=>preview(row.get("preview")?)?,
        },
    })))? {
        let (id,agent)=row?;
        selected(&mut commands,&id)?.result=Some(CommandOutput::Agent {agent});
    }
    // Missing historical references are omitted, matching an SQL membership
    // query. Execution loaders deliberately require every requested ID.
    Ok(requested.iter().filter_map(|id|commands.get(id).cloned()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_command_list_reads_metadata_not_execution_inputs() {
        for sql in [AGENT_COLUMNS,PROGRESS_COLUMNS,RESULT_COLUMNS] {
            for forbidden in ["json","prompt_utf8","user_prompt","toolchain","start_command","test_command",
                "input_blobs","content","local_mcps"] {
                assert!(!sql.contains(forbidden));
            }
        }
        for sql in [PROGRESS_COLUMNS,RESULT_COLUMNS] {assert!(sql.contains("FROM 1 FOR 644"));}
    }

    #[test]
    fn stateless_command_list_previews_preserve_unicode_boundaries_nuls_and_publication_markers() {
        for text in ["Original\0λ\\u0000".to_owned(),"🙂".repeat(200),"λ".repeat(400)] {
            let prefix=text.as_bytes().iter().take(644).copied().collect();
            let expected=if text.chars().count()>160 {
                text.chars().take(159).chain(std::iter::once('…')).collect()
            } else {text.clone()};
            assert_eq!(preview(prefix).unwrap(),expected);
        }
        assert_eq!(preview(vec![b'a',0xf0,0x9f]).unwrap(),"a");
        assert!(preview(vec![0xff,b'a']).is_err());
        assert_eq!(markers(None,true,true),format!("\n{MERGER_RECOVERY_PROMPT_MARKER}\n{REVIEWED_MERGER_POLICY}"));
        let id=CommandId::new().to_string();
        assert_eq!(markers(Some(id.clone()),false,false),format!("{DIRECT_MERGE_PREFIX}{id}"));
    }
}
