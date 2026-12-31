//! Primary relational runtime termination records and immutable evidence.
use super::relational::{integer as number, parsed as id, text};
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
    match state {
        TerminationState::Requested => "requested",
        TerminationState::Unknown => "unknown",
        TerminationState::Stopped => "stopped",
    }
}

fn row(row: &pg::Row) -> pg::Result<RuntimeTermination> {
    let binding = row
        .get::<_, Option<String>>("binding_command_id")?
        .map(|command| {
            Ok::<_, pg::Error>(RuntimeBinding {
                command_id: command.parse().map_err(|_| pg::Error::Conversion)?,
                stream_id: id(row, "binding_stream_id")?,
                runner_id: id(row, "binding_runner_id")?,
                ownership_epoch: number(row, "binding_epoch")?,
                runtime: RuntimeRef {
                    container_id: row.get("binding_container")?,
                    started_at: row.get("binding_started_at")?,
                },
                daemon_id: row.get("binding_daemon")?,
                endpoint: row.get("binding_endpoint")?,
                workspace: row.get("binding_workspace")?,
            })
        })
        .transpose()?;
    let proof = row
        .get::<_, Option<String>>("proof_container")?
        .map(|container| {
            Ok::<_, pg::Error>(RemovalProof {
                runtime: RuntimeRef {
                    container_id: container,
                    started_at: row.get("proof_started_at")?,
                },
                daemon_id: row.get("proof_daemon")?,
                observed_unix_ms: number(row, "proof_observed_ms")?,
            })
        })
        .transpose()?;
    Ok(RuntimeTermination {
        command_id: id(row, "command_id")?,
        stream_id: id(row, "stream_id")?,
        runner_id: id(row, "runner_id")?,
        ownership_epoch: number(row, "ownership_epoch")?,
        request_id: id(row, "request_id")?,
        runtime: RuntimeRef {
            container_id: row.get("container_id")?,
            started_at: row.get("started_at")?,
        },
        previous_request: row
            .get::<_, Option<String>>("previous_request")?
            .map(|value| value.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        reason: text(row, "reason_utf8")?,
        summary: text(row, "summary_utf8")?,
        state: match row.get::<_, String>("state")?.as_str() {
            "requested" => TerminationState::Requested,
            "unknown" => TerminationState::Unknown,
            "stopped" => TerminationState::Stopped,
            _ => return Err(pg::Error::Conversion),
        },
        automatic_failover: row.get("automatic_failover")?,
        archive_may_be_incomplete: row.get("archive_may_be_incomplete")?,
        binding,
        proof,
        result: None,
    })
}

pub(super) fn query(
    db: &Connection,
    predicate: &str,
    values: impl pg::Params,
) -> Result<Vec<RuntimeTermination>> {
    let mut statement=db.prepare(&format!("SELECT {COLUMNS} FROM runtime_terminations t
        LEFT JOIN runtime_termination_bindings b ON b.termination_command_id=t.command_id {predicate}"))?;
    let mut records = statement
        .query_map(values, row)?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = records
        .iter()
        .map(|value| value.command_id.to_string())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(records);
    }
    let mut results = super::command_storage::termination_results(db, ids)?
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    for record in &mut records {
        record.result = results.remove(&record.command_id.to_string());
    }
    Ok(records)
}

/// Compatibility desktop list shape. Evidence/results and pinned environment
/// details belong to the selected termination endpoint, not normal snapshots.
pub(super) fn metadata(db: &Connection, ids: Vec<String>) -> Result<Vec<RuntimeTermination>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let columns = COLUMNS
        .split(',')
        .map(str::trim)
        .filter(|column| !column.starts_with("b."))
        .map(|column| match column {
            "t.reason_utf8" => "''::bytea AS reason_utf8",
            "t.summary_utf8" => "''::bytea AS summary_utf8",
            _ => column,
        })
        .collect::<Vec<_>>()
        .join(",");
    let mut statement = db.prepare(&format!(
        "SELECT {columns},NULL::text AS binding_command_id
        FROM runtime_terminations t WHERE t.command_id=ANY($1::text[]) ORDER BY t.command_id"
    ))?;
    Ok(statement
        .query_map([ids], row)?
        .collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn load(db: &Connection, id: CommandId) -> Result<Option<RuntimeTermination>> {
    Ok(query(db, "WHERE t.command_id=$1", [id.to_string()])?.pop())
}

pub(super) fn save(tx: &Transaction<'_>, value: &RuntimeTermination) -> Result<()> {
    let proof = value.proof.as_ref();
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
    tx.execute(
        "DELETE FROM runtime_termination_bindings WHERE termination_command_id=$1",
        [value.command_id.to_string()],
    )?;
    if let Some(binding) = &value.binding {
        tx.execute("INSERT INTO runtime_termination_bindings(termination_command_id,command_id,stream_id,runner_id,
            ownership_epoch,container_id,started_at,daemon_id,endpoint,workspace) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
            params![value.command_id.to_string(),binding.command_id.to_string(),binding.stream_id.to_string(),
                binding.runner_id.to_string(),binding.ownership_epoch,binding.runtime.container_id,binding.runtime.started_at,
                binding.daemon_id,binding.endpoint,binding.workspace])?;
    }
    super::command_storage::save_termination_result(tx, value.command_id, value.result.as_ref())
}

// Deliberately not registered before the central Command conversion is complete.
