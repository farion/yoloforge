use super::*;

pub(super) fn extract_event_meta<'a>(kind: &str, value: &'a serde_json::Value) -> EventMeta<'a> {
    let project_id = value
        .get("project_id")
        .or_else(|| value.get("project"))
        .and_then(|v| v.as_str());
    let ticket_id = value.get("ticket_id").and_then(|v| v.as_str()).or_else(|| {
        value
            .get("project_id")
            .and_then(|_| value.get("id"))
            .and_then(|v| v.as_str())
    });
    let command_id = if matches!(kind, "command.created" | "command.updated") {
        value.get("id").and_then(|v| v.as_str())
    } else {
        value
            .get("command_id")
            .or_else(|| value.get("execution_command"))
            .and_then(|v| v.as_str())
    };
    let source_command_id = value
        .get("source_command_id")
        .or_else(|| value.get("target_command_id"))
        .and_then(|v| v.as_str());
    let reviewer_id = value.get("reviewer_id").and_then(|v| v.as_str());
    let previous_command_id = value.get("previous_command").and_then(|v| v.as_str());
    let previous_root_id = value.get("previous_root").and_then(|v| v.as_str());
    let retry_of_command_id = value.get("retry_of").and_then(|v| v.as_str());
    let requested_session_id = value.get("requested_session").and_then(|v| v.as_str());
    let entity_key = value.get("key").and_then(|v| v.as_str());
    let entity_state = value
        .get("state")
        .or_else(|| value.get("status"))
        .and_then(|v| v.as_str());
    let command_kind = value.get("kind").and_then(|v| v.as_str());
    let agent_role = value.pointer("/agent_spec/role").and_then(|v| v.as_str());
    let agent_phase = value
        .pointer("/agent_progress/phase")
        .and_then(|v| v.as_str());
    let direct_merge = match agent_role {
        Some(role) if role == MERGER_ROLE => Some(
            value
                .pointer("/agent_spec/prompt")
                .and_then(|v| v.as_str())
                .and_then(|p| p.strip_prefix(DIRECT_MERGE_PREFIX))
                .is_some_and(|s| s.parse::<CommandId>().is_ok()),
        ),
        _ => None,
    };
    let action = if kind == "chat.admin.mutated" {
        value
            .pointer("/operation/body/action")
            .or_else(|| value.pointer("/operation/action"))
    } else {
        value.get("action")
    }
    .and_then(|v| v.as_str());
    let outcome = value.get("outcome").and_then(|v| v.as_str());
    let reason = match kind {
        "publication.recovery_failed" => value.as_str(),
        "task.routing" => value.get("routing_note").and_then(|v| v.as_str()),
        "command.created" | "command.updated" => value
            .pointer("/result/workspace_error")
            .or_else(|| value.pointer("/result/git_summary"))
            .and_then(|v| v.as_str()),
        _ => value
            .get("reason")
            .or_else(|| value.get("blocker"))
            .and_then(|v| v.as_str()),
    };
    let solution = value.get("solution").and_then(|v| v.as_str());
    let mcp_blocker_id = value.pointer("/mcp/id").and_then(|v| v.as_str());
    let mcp_blocker_optional = value.pointer("/mcp/optional").and_then(|v| v.as_bool());
    let bool_flag = match kind {
        "task.saved" => value.get("draft").and_then(|v| v.as_bool()),
        "task.retried" => value.get("fresh_session").and_then(|v| v.as_bool()),
        "publication.retry_queued" => value.get("merger").and_then(|v| v.as_bool()),
        "supervisor.evaluation" => value.get("resolved").and_then(|v| v.as_bool()),
        "scheduler.blocked" => value.get("missing_model").and_then(|v| v.as_bool()),
        _ => None,
    };
    let boot_machine = value.get("machine").and_then(|v| v.as_str());
    let boot_id = value.get("boot").and_then(|v| v.as_str());
    let has_attachment = value_has_attachment(value);
    let mut input_hashes = BTreeSet::new();
    collect_input_hashes(value, &mut input_hashes);
    EventMeta {
        project_id,
        ticket_id,
        command_id,
        source_command_id,
        reviewer_id,
        previous_command_id,
        previous_root_id,
        retry_of_command_id,
        requested_session_id,
        entity_key,
        entity_state,
        command_kind,
        agent_role,
        agent_phase,
        direct_merge,
        action,
        outcome,
        reason,
        solution,
        mcp_blocker_id,
        mcp_blocker_optional,
        bool_flag,
        boot_machine,
        boot_id,
        has_attachment,
        input_hashes,
    }
}

pub(in super::super) fn insert_event(
    tx: &Connection,
    kind: &str,
    aggregate_id: &str,
    payload: &serde_json::Value,
) -> Result<u64> {
    event_replay::validate_event_identity(kind, aggregate_id, payload)?;
    let history_kind = event_replay::event_variant(kind, payload)?;
    tx.atomic_journal_write(|tx| insert_event_in(tx, kind, aggregate_id, payload, history_kind))
}

pub(super) fn insert_event_in(
    tx: &Connection,
    kind: &str,
    aggregate_id: &str,
    payload: &serde_json::Value,
    history_kind: &str,
) -> Result<u64> {
    // The validated Revision variant is a single unsigned number. It has no
    // linked metadata, children or attachments. Insert its complete relational
    // row together with the event rather than updating both rows afterwards.
    let seq = if history_kind == "Revision" {
        let revision = payload
            .as_u64()
            .ok_or(StoreError::Invalid("Invalid event revision"))?;
        tx.query_row(
            "WITH header AS (
            INSERT INTO events(kind,aggregate_id,created_unix_ms,history_kind,has_attachment)
            VALUES($1,$2,$3,'Revision',false) RETURNING sequence)
            INSERT INTO history_revision(event_sequence,record_root_present,record_root_value)
            SELECT sequence,true,$4::text::numeric FROM header RETURNING event_sequence",
            params![kind, aggregate_id, crate::unix_ms(), revision.to_string()],
            |r| r.get(0),
        )?
    } else {
        insert_structured_event(tx, kind, aggregate_id, payload, history_kind)?
    };
    if crate::sync_work::project_event(kind) {
        tx.sync_project_on_commit(aggregate_id.parse().map_err(|_| StoreError::Internal)?);
    }
    Ok(seq)
}

fn insert_structured_event(
    tx: &Connection,
    kind: &str,
    aggregate_id: &str,
    payload: &serde_json::Value,
    history_kind: &str,
) -> Result<u64> {
    let m = extract_event_meta(kind, payload);
    let seq: u64 = tx.query_row(
        "INSERT INTO events(kind,aggregate_id,created_unix_ms,history_kind,has_attachment,project_id,command_id)
         VALUES($1,$2,$3,$4,$5,$6,$7)
         RETURNING sequence",
        params![
            kind, aggregate_id, crate::unix_ms(), history_kind, m.has_attachment,m.project_id,m.command_id,
        ],
        |r| r.get(0),
    )?;
    if !m.input_hashes.is_empty() {
        tx.execute(
            "INSERT INTO event_input_hashes(sequence,digest) SELECT $1,digest FROM unnest($2::text[]) AS u(digest)",
            params![seq, m.input_hashes.into_iter().collect::<Vec<_>>()],
        )?;
    }
    event_replay::save_event(tx, seq, kind, payload)?;
    Ok(seq)
}

pub(in super::super) fn event_payloads_by_sequences(
    db: &Connection,
    sequences: &[u64],
) -> Result<BTreeMap<u64, serde_json::Value>> {
    event_replay::event_payloads(db, sequences)
}

pub(in super::super) fn query_events(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
) -> Result<Vec<FactoryEvent>> {
    let mut stmt = db.prepare(sql)?;
    let headers = stmt
        .query_map(values, |r| {
            Ok((
                r.get::<_, u64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, u64>(3)?,
                r.get::<_, u64>(4)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let seqs: Vec<u64> = headers.iter().map(|(_, _, _, _, s)| *s).collect();
    let mut payloads = event_payloads_by_sequences(db, &seqs)?;
    headers
        .into_iter()
        .map(|(sequence, kind, aggregate_id, created_unix_ms, history)| {
            Ok(FactoryEvent {
                sequence,
                kind,
                aggregate_id,
                created_unix_ms,
                payload: payloads.remove(&history).ok_or(StoreError::Internal)?,
            })
        })
        .collect()
}

pub(in super::super) fn update_event_payload(
    tx: &Transaction<'_>,
    sequence: u64,
    kind: &str,
    payload: &serde_json::Value,
) -> Result<()> {
    tx.atomic_journal_write(|tx| event_replay::replace_event(tx, sequence, kind, payload))
}

pub(in super::super) fn problem_from_event_row(row: &pg::Row) -> pg::Result<IntentProblem> {
    let solution = match row.get::<_, Option<String>>("solution")?.as_deref() {
        None => None,
        Some("reassign_session") => Some(IntentSolution::ReassignSession),
        Some("retry_workspace") => Some(IntentSolution::RetryWorkspace),
        Some(other) => Some(
            serde_json::from_value(serde_json::Value::String(other.to_owned()))
                .map_err(|_| pg::Error::Conversion)?,
        ),
    };
    let mcp = match row.get::<_, Option<String>>("mcp_blocker_id")? {
        Some(id) => Some(McpBlocker {
            id,
            optional: row
                .get::<_, Option<bool>>("mcp_blocker_optional")?
                .unwrap_or(false),
        }),
        None => None,
    };
    Ok(IntentProblem {
        ticket_id: row
            .get::<_, String>("ticket_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        command_id: row
            .get::<_, String>("command_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        reason: String::from_utf8(row.get::<_, Option<Vec<u8>>>("reason")?.unwrap_or_default())
            .map_err(|_| pg::Error::Conversion)?,
        solution,
        mcp,
    })
}
