use super::*;

pub(in super::super) fn stream_status(value: StreamState) -> &'static str {
    match value {
        StreamState::Idle => "idle",
        StreamState::Queued => "queued",
        StreamState::Running => "running",
        StreamState::WaitingInput => "waiting_input",
        StreamState::Pausing => "pausing",
        StreamState::Paused => "paused",
        StreamState::Blocked => "blocked",
        StreamState::Review => "review",
        StreamState::Completed => "completed",
        StreamState::Failed => "failed",
    }
}

pub(in super::super) fn read_stream_status(value: &str) -> Result<StreamState> {
    match value {
        "idle" => Ok(StreamState::Idle),
        "queued" => Ok(StreamState::Queued),
        "running" => Ok(StreamState::Running),
        "waiting_input" => Ok(StreamState::WaitingInput),
        "pausing" => Ok(StreamState::Pausing),
        "paused" => Ok(StreamState::Paused),
        "blocked" => Ok(StreamState::Blocked),
        "review" => Ok(StreamState::Review),
        "completed" => Ok(StreamState::Completed),
        "failed" => Ok(StreamState::Failed),
        _ => Err(StoreError::Internal),
    }
}

pub(in super::super) fn save_stream(tx: &Transaction<'_>, stream: &Workstream) -> Result<()> {
    if tx.execute("INSERT INTO streams(id,project_id,revision,goal,runner_id,ownership_epoch,branch,status,created_ms,
        checkpoint_command,checkpoint_commit,checkpoint_sha256,checkpoint_bytes)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
        ON CONFLICT(id) DO UPDATE SET project_id=EXCLUDED.project_id,revision=EXCLUDED.revision,
            goal=EXCLUDED.goal,runner_id=EXCLUDED.runner_id,ownership_epoch=EXCLUDED.ownership_epoch,
            branch=EXCLUDED.branch,status=EXCLUDED.status,created_ms=EXCLUDED.created_ms,
            checkpoint_command=EXCLUDED.checkpoint_command,checkpoint_commit=EXCLUDED.checkpoint_commit,
            checkpoint_sha256=EXCLUDED.checkpoint_sha256,checkpoint_bytes=EXCLUDED.checkpoint_bytes
        WHERE streams.revision=EXCLUDED.revision-1",
        params![stream.id.to_string(),stream.project_id.to_string(),stream.revision.0,stream.goal,
            stream.runner_id.to_string(),stream.ownership_epoch,stream.branch,stream_status(stream.status),stream.created_unix_ms,
            stream.checkpoint.as_ref().map(|c|c.command_id.to_string()),stream.checkpoint.as_ref().map(|c|&c.commit),
            stream.checkpoint.as_ref().map(|c|&c.bundle_sha256),stream.checkpoint.as_ref().map(|c|c.bundle_bytes)])?!=1 {return Err(StoreError::WorkConflict);}
    tx.execute(
        "DELETE FROM stream_memberships WHERE stream_id=$1",
        [stream.id.to_string()],
    )?;
    for (position, ticket) in stream.ticket_ids.iter().enumerate() {
        tx.execute(
            "INSERT INTO stream_memberships(stream_id,position,ticket_id) VALUES($1,$2,$3)",
            params![stream.id.to_string(), position, ticket.to_string()],
        )?;
    }
    Ok(())
}

// A Reviewer stream serves one Intent after the other: only that of its active command counts.
const LOCK_STREAM_TICKETS: &str = "WITH active AS (
        SELECT id FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted'))
    SELECT t.id FROM tickets t WHERE t.id IN (
        SELECT ticket_id FROM stream_memberships WHERE stream_id=$1
        UNION ALL SELECT v.ticket_id FROM active c JOIN validations v ON v.reviewer_id=c.id
        UNION ALL SELECT i.ticket_id FROM active c JOIN intent_input_commands i ON i.command_id=c.id
    ) ORDER BY t.id FOR NO KEY UPDATE OF t";

pub(in super::super) fn load_stream(db: &Connection, stream: StreamId) -> Result<Workstream> {
    if db.workflow {
        db.prepare(LOCK_STREAM_TICKETS)?
            .query_map([stream.to_string()], |_| Ok(()))?
            .collect::<pg::Result<()>>()?;
        db.query_row(
            "SELECT id FROM streams WHERE id=$1 FOR NO KEY UPDATE",
            [stream.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .ok_or(StoreError::NotFound)?;
    }
    query_streams(db, "WHERE s.id=$1", [stream.to_string()])?
        .pop()
        .ok_or(StoreError::NotFound)
}

pub(in super::super) fn streams_for_ids(
    db: &Connection,
    streams: &[StreamId],
) -> Result<Vec<Workstream>> {
    let streams = streams
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    if streams.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = (1..=streams.len())
        .map(|i| format!("${i}"))
        .collect::<Vec<_>>()
        .join(",");
    let values = streams
        .iter()
        .map(|id| pg::ToValue::to_value(&id.to_string()))
        .collect::<Vec<_>>();
    query_streams(
        db,
        &format!("WHERE s.id IN ({placeholders}) ORDER BY s.rowid,s.id"),
        values,
    )
}

/// Two set-based queries for exactly the selected streams and their ordered
/// relationships. Filters, order, and any page limit are supplied in SQL.
pub(in super::super) fn query_streams(
    db: &Connection,
    suffix: &str,
    values: impl pg::Params,
) -> Result<Vec<Workstream>> {
    let mut statement = db.prepare(&format!(
        "SELECT s.id,s.project_id,s.revision,s.goal,s.runner_id,
        s.ownership_epoch,s.branch,s.status,s.created_ms,s.checkpoint_command,s.checkpoint_commit,
        s.checkpoint_sha256,s.checkpoint_bytes FROM streams s {suffix}"
    ))?;
    let mut streams = statement
        .query_map(values, |r| {
            let checkpoint = r
                .get::<_, Option<String>>("checkpoint_command")?
                .map(|command| {
                    Ok::<_, pg::Error>(CheckpointImport {
                        command_id: command.parse().map_err(|_| pg::Error::Conversion)?,
                        commit: r.get("checkpoint_commit")?,
                        bundle_sha256: r.get("checkpoint_sha256")?,
                        bundle_bytes: r.get("checkpoint_bytes")?,
                    })
                })
                .transpose()?;
            Ok(Workstream {
                id: r
                    .get::<_, String>("id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                project_id: r
                    .get::<_, String>("project_id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                revision: Revision(r.get("revision")?),
                goal: r.get("goal")?,
                runner_id: r
                    .get::<_, String>("runner_id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                ownership_epoch: r.get("ownership_epoch")?,
                branch: r.get("branch")?,
                status: read_stream_status(&r.get::<_, String>("status")?)
                    .map_err(|_| pg::Error::Conversion)?,
                created_unix_ms: r.get("created_ms")?,
                checkpoint,
                ticket_ids: vec![],
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    if streams.is_empty() {
        return Ok(streams);
    }
    let positions = streams
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.to_string(), i))
        .collect::<std::collections::BTreeMap<_, _>>();
    let placeholders = (1..=streams.len())
        .map(|i| format!("${i}"))
        .collect::<Vec<_>>()
        .join(",");
    let values = streams
        .iter()
        .map(|s| pg::ToValue::to_value(&s.id.to_string()))
        .collect::<Vec<_>>();
    let mut statement = db.prepare(&format!(
        "SELECT stream_id,ticket_id FROM stream_memberships
        WHERE stream_id IN ({placeholders}) ORDER BY stream_id,position"
    ))?;
    for row in statement.query_map(values, |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (stream, ticket) = row?;
        streams[*positions.get(&stream).ok_or(StoreError::Internal)?]
            .ticket_ids
            .push(id(ticket)?);
    }
    Ok(streams)
}
