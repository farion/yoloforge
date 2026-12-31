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
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(error) if error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).map_err(|_| pg::Error::Conversion)?
        }
        Err(_) => return Err(pg::Error::Conversion),
    };
    if text.chars().count() > 160 {
        Ok(text.chars().take(159).chain(std::iter::once('…')).collect())
    } else {
        Ok(text.to_owned())
    }
}

fn markers(source: Option<String>, recovery: bool, reviewed: bool) -> String {
    if let Some(id) = source {
        format!("{DIRECT_MERGE_PREFIX}{id}")
    } else {
        let mut lines = vec![String::new()];
        if recovery || reviewed {
            lines.push(if recovery {
                MERGER_RECOVERY_PROMPT_MARKER.into()
            } else {
                String::new()
            });
        }
        if reviewed {
            lines.push(REVIEWED_MERGER_POLICY.into());
        }
        lines.join("\n")
    }
}

// Keep the headers from the window scan instead of sorting IDs and
// fetching every selected command again through its primary key.
fn presence_sql() -> String {
    format!("WITH candidates AS (
             SELECT c.id,c.stream_id,c.runner_id,c.ownership_epoch,c.kind,c.state,c.intent_key,c.created_ms,c.rowid,
                COALESCE(a.continuation_root,c.id) AS root,
                MAX(c.rowid) OVER(PARTITION BY c.kind,CASE WHEN c.kind='run_agent'
                    THEN COALESCE(a.continuation_root,c.id) ELSE c.stream_id END) AS latest
             FROM commands c LEFT JOIN command_agents a ON c.kind='run_agent' AND a.command_id=c.id
             WHERE c.runner_id=$1 AND (c.kind='run_agent' OR (c.kind='prepare_workspace' AND c.state='succeeded')))
        SELECT {HEADER} FROM candidates x WHERE (rowid=latest OR rowid IS NULL)
            AND (kind='prepare_workspace' OR NOT EXISTS(
                SELECT 1 FROM session_closures sc WHERE sc.root_command_id=x.root))
        ORDER BY rowid NULLS FIRST")
}

// Presence uses the local journal for agent setup. Only continuations need
// agent metadata to identify the session; workspace probes need registration.
fn presence_metadata_ids(
    rows: impl Iterator<Item = (CommandId, CommandKind)>,
) -> (Vec<String>, Vec<String>) {
    let mut agents = Vec::new();
    let mut workspaces = Vec::new();
    for (id, kind) in rows {
        match kind {
            CommandKind::RunAgent => agents.push(id.to_string()),
            CommandKind::PrepareWorkspace => workspaces.push(id.to_string()),
            _ => {}
        }
    }
    (agents, workspaces)
}

pub(in crate::store) fn presence(db: &Connection, runner: RunnerId) -> Result<Vec<RunnerCommand>> {
    let mut statement = db.prepare(&presence_sql())?;
    let rows = statement
        .query_map([runner.to_string()], header)?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = rows.iter().map(|c| c.id).collect::<Vec<_>>();
    let (agents, workspaces) = presence_metadata_ids(rows.iter().map(|c| (c.id, c.kind)));
    let mut commands = rows
        .into_iter()
        .map(|c| (c.id, c))
        .collect::<BTreeMap<_, _>>();
    if !agents.is_empty() {
        read_agents(db, &mut commands, params![agents])?;
    }
    if !workspaces.is_empty() {
        workspaces::read_metadata(db, &mut commands, params![workspaces])?;
    }
    ids.into_iter()
        .map(|id| commands.remove(&id).ok_or(StoreError::Internal))
        .collect()
}

pub(super) fn for_ids(db: &Connection, requested: &[CommandId]) -> Result<Vec<RunnerCommand>> {
    if requested.is_empty() {
        return Ok(Vec::new());
    }
    let keys = requested
        .iter()
        .map(ToString::to_string)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let values = params![keys];
    // Each optional relation has command_id as its primary key. Keep all
    // three independent: a terminal result can coexist with live progress.
    let mut statement=db.prepare(&format!("SELECT {HEADER},a.*,p.*,r.* FROM commands c
        LEFT JOIN (SELECT {AGENT_COLUMNS},{AGENT_WITHOUT_USER_INPUT} AS without_user_input
            FROM command_agents) a ON a.command_id=c.id
        LEFT JOIN (SELECT {PROGRESS_COLUMNS} FROM command_progress) p ON p.progress_id=c.id
        LEFT JOIN (SELECT {RESULT_COLUMNS} FROM command_results WHERE kind='agent') r ON r.result_id=c.id
        WHERE c.id=ANY($1::text[])"))?;
    let mut commands = statement
        .query_map(values.clone(), list_command)?
        .map(|row| row.map(|command| (command.id, command)))
        .collect::<pg::Result<BTreeMap<_, _>>>()?;
    workspaces::read_metadata(db, &mut commands, values)?;
    // Missing historical references are omitted, matching an SQL membership
    // query. Execution loaders deliberately require every requested ID.
    Ok(requested
        .iter()
        .filter_map(|id| commands.get(id).cloned())
        .collect())
}

fn read_agents(
    db: &Connection,
    commands: &mut BTreeMap<CommandId, RunnerCommand>,
    values: Vec<pg::Value>,
) -> Result<()> {
    let mut statement = db.prepare(&format!(
        "SELECT {AGENT_COLUMNS}, NULL::boolean AS without_user_input
        FROM command_agents WHERE command_id=ANY($1::text[]) AND continuation_root IS NOT NULL"
    ))?;
    for row in statement.query_map(values, |row| {
        Ok((row.get::<_, String>("command_id")?, agent(row)?))
    })? {
        let (id, agent) = row?;
        selected(commands, &id)?.agent_spec = Some(agent);
    }
    Ok(())
}

fn agent(row: &pg::Row) -> pg::Result<AgentSpec> {
    let mut spec = agents::metadata(row)?;
    spec.prompt = markers(
        row.get("merge_source")?,
        row.get("merge_recovery")?,
        row.get("reviewed_merger")?,
    );
    // Preserve the empty sentinel, but never expose the original text here.
    spec.user_prompt =
        (row.get::<_, Option<bool>>("without_user_input")? == Some(true)).then(String::new);
    Ok(spec)
}

fn list_command(row: &pg::Row) -> pg::Result<RunnerCommand> {
    let mut command = header(row)?;
    if row.get::<_, Option<String>>("command_id")?.is_some() {
        command.agent_spec = Some(agent(row)?);
    }
    if row.get::<_, Option<String>>("progress_id")?.is_some() {
        command.agent_progress = Some(AgentProgress {
            session_id: row.get("session_id")?,
            message_id: row.get("message_id")?,
            phase: read_phase(&row.get::<_, String>("phase")?)?,
            summary: preview(row.get("preview")?)?,
        });
    }
    if row.get::<_, Option<String>>("result_id")?.is_some() {
        command.result = Some(CommandOutput::Agent {
            agent: AgentProgress {
                session_id: row.get("agent_session_id")?,
                message_id: row.get("agent_message_id")?,
                phase: read_phase(&row.get::<_, String>("agent_phase")?)?,
                summary: match (
                    row.get::<_, bool>("publication_blocked")?,
                    row.get::<_, bool>("publication_confirmed")?,
                ) {
                    (true, _) => PUBLICATION_BLOCKED_PREFIX.into(),
                    (_, true) => PUBLICATION_CONFIRMED_PREFIX.into(),
                    _ => preview(row.get("result_preview")?)?,
                },
            },
        });
    }
    Ok(command)
}

#[cfg(test)]
#[path = "../../../tests/unit/store/command_storage/list/tests.rs"]
mod tests;
