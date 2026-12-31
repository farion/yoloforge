//! Relational storage and lossless migration for directs, draft resets,
//! session prompt queues, deferred manual turns and evaluation records.
use super::relational::{integer as num, opt_id, parsed as id};
use super::*;
use base64::Engine;
use factory_protocol::{
    directs::{Direct, DirectSelection, DirectState},
    models::ModelSelection,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(super) fn store_blob(tx: &Transaction<'_>, data: &str) -> Result<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| StoreError::Invalid("Invalid attachment base64"))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    tx.execute(
        "INSERT INTO input_blobs(digest,content) VALUES($1,$2) ON CONFLICT(digest) DO NOTHING",
        params![digest, bytes],
    )?;
    Ok(digest)
}

// ---- Directs ----
const DIRECT_COLS: &str = "d.id,d.project_id,d.stream_id,d.release_agent,d.state,d.reference,
    d.created_ms::text AS created_ms,d.selection_runner,d.model_access_id,d.model_id,
    d.optional_mcps_selected,d.root_command_id,d.current_command_id,d.preparation_failed,d.reasoning_variant,
    d.deferred_release_command_id";

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/workflow_storage/support/stateless_result_delivery_does_not_reenter_deleted_chat_lifecycle.rs"));

pub(super) fn save_direct_pending_turn(
    tx: &Transaction<'_>,
    direct_id: CommandId,
    turn: &super::directs::Turn,
) -> Result<()> {
    let mut stmt =
        tx.prepare("SELECT blob_digest FROM direct_pending_attachments WHERE direct_id=$1")?;
    let released = stmt
        .query_map([direct_id.to_string()], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    let key = direct_id.to_string();
    tx.execute(
        "DELETE FROM direct_pending_turns WHERE direct_id=$1",
        [&key],
    )?;
    tx.execute(
        "INSERT INTO direct_pending_turns(direct_id,prompt_utf8,mcps_pinned) VALUES($1,$2,$3)",
        params![key, turn.prompt.as_bytes(), turn.mcps.is_some()],
    )?;
    if let Some(request) = turn.request_id {
        tx.execute(
            "UPDATE direct_pending_turns SET prompt_request_id=$2 WHERE direct_id=$1",
            params![key, request.to_string()],
        )?;
    }
    for (pos, img) in turn.images.iter().enumerate() {
        let digest = store_blob(tx, &img.data)?;
        tx.execute(
            "INSERT INTO direct_pending_attachments(direct_id,kind,position,name,mime,blob_digest) VALUES($1,'image',$2,$3,$4,$5)",
            params![key, pos, img.name, img.mime, digest],
        )?;
    }
    for (pos, f) in turn.files.iter().enumerate() {
        let digest = store_blob(tx, &f.data)?;
        tx.execute(
            "INSERT INTO direct_pending_attachments(direct_id,kind,position,name,mime,blob_digest) VALUES($1,'file',$2,$3,$4,$5)",
            params![key, pos, f.name, f.mime, digest],
        )?;
    }
    if let Some(mcps) = &turn.mcps {
        for (pos, m) in mcps.local.iter().enumerate() {
            tx.execute(
                "INSERT INTO direct_pending_local_mcps(direct_id,position,mcp_id,name,all_runners) VALUES($1,$2,$3,$4,$5)",
                params![key, pos, m.id, m.name, m.all_runners],
            )?;
            for (apos, arg) in m.command.iter().enumerate() {
                tx.execute(
                    "INSERT INTO direct_pending_mcp_arguments(direct_id,mcp_position,position,argument) VALUES($1,$2,$3,$4)",
                    params![key, pos, apos, arg],
                )?;
            }
            for (excluded, runners) in [(false, &m.runners), (true, &m.excluded_runners)] {
                for (rpos, r) in runners.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO direct_pending_mcp_runners(direct_id,mcp_position,excluded,position,runner_id) VALUES($1,$2,$3,$4,$5)",
                        params![key, pos, excluded, rpos, r.to_string()],
                    )?;
                }
            }
        }
        for (pos, r) in mcps.remote.iter().enumerate() {
            tx.execute(
                "INSERT INTO direct_pending_remote_mcps(direct_id,position,mcp_id,name,revision) VALUES($1,$2,$3,$4,$5)",
                params![key, pos, r.id, r.name, r.revision.0],
            )?;
        }
    }
    super::relational::collect_input_blobs(tx, released)
}

pub(super) fn load_direct_pending_turn(
    db: &Connection,
    direct_id: CommandId,
) -> Result<Option<super::directs::Turn>> {
    let key = direct_id.to_string();
    let header: Option<(Vec<u8>, bool, Option<String>)> = db.query_row(
        "SELECT prompt_utf8,mcps_pinned,prompt_request_id FROM direct_pending_turns WHERE direct_id=$1",
        [&key],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).optional()?;
    let Some((prompt_bytes, mcps_pinned, request_id)) = header else {
        return Ok(None);
    };
    let prompt = String::from_utf8(prompt_bytes).map_err(|_| StoreError::Internal)?;
    let mut images = Vec::new();
    let mut files = Vec::new();
    let mut stmt = db.prepare(
        "SELECT a.kind,a.name,a.mime,b.content FROM direct_pending_attachments a
         JOIN input_blobs b ON b.digest=a.blob_digest WHERE a.direct_id=$1 ORDER BY a.kind,a.position",
    )?;
    for row in stmt.query_map([&key], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Vec<u8>>(3)?,
        ))
    })? {
        let (kind, name, mime, bytes) = row?;
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        if kind == "image" {
            images.push(PromptImage { name, mime, data });
        } else {
            files.push(PromptFile { name, mime, data });
        }
    }
    let mcps = if mcps_pinned {
        let mut local = Vec::new();
        let mut idx = BTreeMap::new();
        let mut stmt = db.prepare("SELECT position,mcp_id,name,all_runners FROM direct_pending_local_mcps WHERE direct_id=$1 ORDER BY position")?;
        for row in stmt.query_map([&key], |r| {
            Ok((
                r.get::<_, usize>(0)?,
                LocalMcp {
                    id: r.get(1)?,
                    name: r.get(2)?,
                    all_runners: r.get(3)?,
                    command: Vec::new(),
                    runners: Vec::new(),
                    excluded_runners: Vec::new(),
                },
            ))
        })? {
            let (pos, m) = row?;
            idx.insert(pos, local.len());
            local.push(m);
        }
        let mut stmt = db.prepare("SELECT mcp_position,argument FROM direct_pending_mcp_arguments WHERE direct_id=$1 ORDER BY mcp_position,position")?;
        for row in stmt.query_map([&key], |r| {
            Ok((r.get::<_, usize>(0)?, r.get::<_, String>(1)?))
        })? {
            let (pos, arg) = row?;
            if let Some(&i) = idx.get(&pos) {
                local[i].command.push(arg);
            }
        }
        let mut stmt = db.prepare("SELECT mcp_position,excluded,runner_id FROM direct_pending_mcp_runners WHERE direct_id=$1 ORDER BY mcp_position,excluded,position")?;
        for row in stmt.query_map([&key], |r| {
            Ok((
                r.get::<_, usize>(0)?,
                r.get::<_, bool>(1)?,
                id::<RunnerId>(r, "runner_id")?,
            ))
        })? {
            let (pos, excluded, r) = row?;
            if let Some(&i) = idx.get(&pos) {
                if excluded {
                    local[i].excluded_runners.push(r);
                } else {
                    local[i].runners.push(r);
                }
            }
        }
        let mut stmt = db.prepare("SELECT mcp_id,name,revision::text AS revision FROM direct_pending_remote_mcps WHERE direct_id=$1 ORDER BY position")?;
        let remote = stmt
            .query_map([&key], |r| {
                Ok(RemoteMcpRef {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    revision: Revision(num(r, "revision")?),
                })
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        Some(McpProfile { local, remote })
    } else {
        None
    };
    let request_id = request_id
        .map(|id| id.parse())
        .transpose()
        .map_err(|_| StoreError::Internal)?;
    Ok(Some(super::directs::Turn {
        request_id,
        prompt,
        images,
        files,
        mcps,
    }))
}

// ---- Draft Resets ----
pub(super) fn query_draft_resets(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
) -> Result<Vec<(DraftReset, bool)>> {
    let mut stmt = db.prepare(sql)?;
    let mut items = stmt
        .query_map(values, |r| {
            Ok((
                DraftReset {
                    request_id: id(r, "request_id")?,
                    ticket_id: id(r, "ticket_id")?,
                    command_id: id(r, "command_id")?,
                    root_id: id(r, "root_id")?,
                    stream_id: id(r, "stream_id")?,
                    ownership_epoch: num(r, "ownership_epoch")?,
                    merger_commands: Vec::new(),
                },
                r.get::<_, bool>("is_completed")?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let ids = items
        .iter()
        .map(|(d, _)| d.request_id.to_string())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(items);
    }
    let mut idx = BTreeMap::new();
    for (i, (d, _)) in items.iter().enumerate() {
        idx.insert(d.request_id.to_string(), i);
    }
    let mut stmt = db.prepare(
        "SELECT request_id,command_id FROM draft_reset_mergers WHERE request_id=ANY($1::text[]) ORDER BY request_id,position",
    )?;
    for row in stmt.query_map([ids], |r| {
        Ok((r.get::<_, String>(0)?, id::<CommandId>(r, "command_id")?))
    })? {
        let (req, cid) = row?;
        if let Some(&i) = idx.get(&req) {
            items[i].0.merger_commands.push(cid);
        }
    }
    Ok(items)
}

pub(super) fn save_draft_reset(
    tx: &Transaction<'_>,
    runner: RunnerId,
    d: &DraftReset,
) -> Result<()> {
    tx.execute(
        "INSERT INTO draft_resets(request_id,ticket_id,stream_id,root_id,runner_id,command_id,ownership_epoch)
         VALUES($1,$2,$3,$4,$5,$6,$7)",
        params![
            d.request_id.to_string(),
            d.ticket_id.to_string(),
            d.stream_id.to_string(),
            d.root_id.to_string(),
            runner.to_string(),
            d.command_id.to_string(),
            d.ownership_epoch,
        ],
    )?;
    for (pos, cid) in d.merger_commands.iter().enumerate() {
        tx.execute(
            "INSERT INTO draft_reset_mergers(request_id,position,command_id) VALUES($1,$2,$3)",
            params![d.request_id.to_string(), pos, cid.to_string()],
        )?;
    }
    Ok(())
}

// ---- Session Prompt Queue ----
pub(super) fn insert_queued_prompt(
    tx: &Transaction<'_>,
    command_id: CommandId,
    body: &PromptSession,
    deferred_direct: Option<CommandId>,
) -> Result<u64> {
    if let Some(direct) = deferred_direct {
        super::statistics::user_prompt(tx, body.request_id, "chat", &direct.to_string())?;
    } else {
        super::statistics::user_prompt_for_command(tx, body.request_id, command_id)?;
    }
    insert_prompt(tx, Some(command_id), body, deferred_direct)
}

pub(super) fn insert_prompt(
    tx: &Transaction<'_>,
    command_id: Option<CommandId>,
    body: &PromptSession,
    deferred_direct: Option<CommandId>,
) -> Result<u64> {
    let seq: u64 = tx.query_row(
        "INSERT INTO session_prompt_queue(command_id,request_id,prompt_utf8,deferred_direct_id) VALUES($1,$2,$3,$4) RETURNING sequence",
        params![command_id.map(|id|id.to_string()), body.request_id.to_string(), body.prompt.as_bytes(), deferred_direct.map(|id| id.to_string())],
        |r| r.get(0),
    )?;
    for (pos, img) in body.images.iter().enumerate() {
        let digest = store_blob(tx, &img.data)?;
        tx.execute(
            "INSERT INTO session_prompt_queue_attachments(sequence,kind,position,name,mime,blob_digest) VALUES($1,'image',$2,$3,$4,$5)",
            params![seq, pos, img.name, img.mime, digest],
        )?;
    }
    for (pos, f) in body.files.iter().enumerate() {
        let digest = store_blob(tx, &f.data)?;
        tx.execute(
            "INSERT INTO session_prompt_queue_attachments(sequence,kind,position,name,mime,blob_digest) VALUES($1,'file',$2,$3,$4,$5)",
            params![seq, pos, f.name, f.mime, digest],
        )?;
    }
    Ok(seq)
}

pub(super) fn poll_queued_prompt(
    db: &Connection,
    command_id: CommandId,
    after: u64,
) -> Result<Option<QueuedSessionPrompt>> {
    let row: Option<(u64, String, Vec<u8>)> = db.query_row(
        "SELECT sequence,request_id,prompt_utf8 FROM session_prompt_queue
         WHERE command_id=$1 AND sequence>$2 AND deferred_direct_id IS NULL
         AND NOT EXISTS(SELECT 1 FROM intent_input_runs i WHERE i.sequence=session_prompt_queue.sequence
             AND i.command_id=session_prompt_queue.command_id AND i.initial_input)
         ORDER BY sequence NULLS FIRST LIMIT 1",
        params![command_id.to_string(), after],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).optional()?;
    load_queued_prompt(db, row)
}

pub(super) fn next_direct_prompt(
    db: &Connection,
    direct: CommandId,
) -> Result<Option<QueuedSessionPrompt>> {
    let row = db
        .query_row(
            "SELECT sequence,request_id,prompt_utf8 FROM session_prompt_queue
         WHERE deferred_direct_id=$1 ORDER BY sequence LIMIT 1",
            [direct.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    load_queued_prompt(db, row)
}

pub(super) fn load_queued_prompt(
    db: &Connection,
    row: Option<(u64, String, Vec<u8>)>,
) -> Result<Option<QueuedSessionPrompt>> {
    let Some((sequence, req_id, prompt_bytes)) = row else {
        return Ok(None);
    };
    let mut images = Vec::new();
    let mut files = Vec::new();
    let mut stmt = db.prepare(
        "SELECT a.kind,a.name,a.mime,b.content FROM session_prompt_queue_attachments a
         JOIN input_blobs b ON b.digest=a.blob_digest WHERE a.sequence=$1 ORDER BY a.kind,a.position",
    )?;
    for row in stmt.query_map([sequence], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Vec<u8>>(3)?,
        ))
    })? {
        let (kind, name, mime, bytes) = row?;
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        if kind == "image" {
            images.push(PromptImage { name, mime, data });
        } else {
            files.push(PromptFile { name, mime, data });
        }
    }
    Ok(Some(QueuedSessionPrompt {
        sequence,
        input: PromptSession {
            request_id: req_id.parse().map_err(|_| StoreError::Internal)?,
            prompt: String::from_utf8(prompt_bytes).map_err(|_| StoreError::Internal)?,
            images,
            files,
        },
    }))
}

pub(super) fn remove_direct_prompts(
    tx: &Transaction<'_>,
    direct: CommandId,
    sequence: Option<u64>,
) -> Result<()> {
    let key = direct.to_string();
    let mut statement = tx.prepare("DELETE FROM session_prompt_queue_attachments WHERE sequence IN
        (SELECT sequence FROM session_prompt_queue WHERE deferred_direct_id=$1 AND ($2::bigint IS NULL OR sequence=$2))
        RETURNING blob_digest")?;
    let digests = statement
        .query_map(params![key, sequence], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    tx.execute("DELETE FROM session_prompt_queue WHERE deferred_direct_id=$1 AND ($2::bigint IS NULL OR sequence=$2)", params![key, sequence])?;
    super::relational::collect_input_blobs(tx, digests)
}

pub(super) fn purge_queued_prompt_inputs(
    tx: &Transaction<'_>,
    command_id: CommandId,
) -> Result<()> {
    let mut stmt = tx.prepare(
        "DELETE FROM session_prompt_queue_attachments
         WHERE sequence IN (SELECT sequence FROM session_prompt_queue WHERE command_id=$1 AND deferred_direct_id IS NULL)
         RETURNING blob_digest",
    )?;
    let digests = stmt
        .query_map([command_id.to_string()], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    super::relational::collect_input_blobs(tx, digests)
}

// ---- Supervisor Evaluations ----
const SUP_EVAL_COLS: &str = "command_id,project_id,target_command_id,resolved<>0 AS is_resolved,
    followup_command_id,runtime_container,runtime_started_at,
    target_stream_revision::text AS target_stream_revision,policy_revision::text AS policy_revision,
    created_ms::text AS created_ms,outcome,decision_action,decision_reason,decision_memory,
    decision_followup,action_request_id,knowledge_id";

fn sup_action_str(a: SupervisorAction) -> &'static str {
    match a {
        SupervisorAction::Wait => "wait",
        SupervisorAction::Compact => "compact",
        SupervisorAction::Close => "close",
        SupervisorAction::Terminate => "terminate",
        SupervisorAction::Continue => "continue",
        SupervisorAction::Reallocate => "reallocate",
    }
}

fn sup_eval_row(row: &pg::Row) -> pg::Result<SupervisorEvaluation> {
    let runtime = match row.get::<_, Option<String>>("runtime_container")? {
        Some(container_id) => Some(RuntimeRef {
            container_id,
            started_at: row.get("runtime_started_at")?,
        }),
        None => None,
    };
    let decision = match row.get::<_, Option<String>>("decision_action")? {
        Some(act) => Some(SupervisorDecision {
            action: match act.as_str() {
                "wait" => SupervisorAction::Wait,
                "compact" => SupervisorAction::Compact,
                "close" => SupervisorAction::Close,
                "terminate" => SupervisorAction::Terminate,
                "continue" => SupervisorAction::Continue,
                "reallocate" => SupervisorAction::Reallocate,
                _ => return Err(pg::Error::Conversion),
            },
            reason: row.get("decision_reason")?,
            memory: row.get("decision_memory")?,
            followup: row.get("decision_followup")?,
        }),
        None => None,
    };
    Ok(SupervisorEvaluation {
        followup_command_id: opt_id(row, "followup_command_id")?,
        runtime,
        command_id: id(row, "command_id")?,
        project_id: id(row, "project_id")?,
        target_command_id: id(row, "target_command_id")?,
        target_stream_revision: Revision(num(row, "target_stream_revision")?),
        policy_revision: Revision(num(row, "policy_revision")?),
        created_unix_ms: num(row, "created_ms")?,
        resolved: row.get("is_resolved")?,
        outcome: row.get("outcome")?,
        decision,
        action_request_id: opt_id(row, "action_request_id")?,
        knowledge_id: opt_id(row, "knowledge_id")?,
    })
}

pub(super) fn query_supervisor_evaluations(
    db: &Connection,
    predicate: &str,
    values: impl pg::Params,
) -> Result<Vec<SupervisorEvaluation>> {
    let mut stmt = db.prepare(&format!(
        "SELECT {SUP_EVAL_COLS} FROM supervisor_evaluations {predicate}"
    ))?;
    Ok(stmt
        .query_map(values, sup_eval_row)?
        .collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn save_supervisor_evaluation(
    tx: &Transaction<'_>,
    e: &SupervisorEvaluation,
) -> Result<()> {
    let rt = e.runtime.as_ref();
    let d = e.decision.as_ref();
    tx.execute(
        "INSERT INTO supervisor_evaluations(command_id,project_id,target_command_id,resolved,
            followup_command_id,runtime_container,runtime_started_at,target_stream_revision,
            policy_revision,created_ms,outcome,decision_action,decision_reason,decision_memory,
            decision_followup,action_request_id,knowledge_id)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)
         ON CONFLICT(command_id) DO UPDATE SET resolved=EXCLUDED.resolved,
            followup_command_id=EXCLUDED.followup_command_id,runtime_container=EXCLUDED.runtime_container,
            runtime_started_at=EXCLUDED.runtime_started_at,target_stream_revision=EXCLUDED.target_stream_revision,
            policy_revision=EXCLUDED.policy_revision,created_ms=EXCLUDED.created_ms,outcome=EXCLUDED.outcome,
            decision_action=EXCLUDED.decision_action,decision_reason=EXCLUDED.decision_reason,
            decision_memory=EXCLUDED.decision_memory,decision_followup=EXCLUDED.decision_followup,
            action_request_id=EXCLUDED.action_request_id,knowledge_id=EXCLUDED.knowledge_id",
        params![
            e.command_id.to_string(),
            e.project_id.to_string(),
            e.target_command_id.to_string(),
            i64::from(e.resolved),
            e.followup_command_id.map(|v| v.to_string()),
            rt.map(|r| r.container_id.clone()),
            rt.map(|r| r.started_at.clone()),
            e.target_stream_revision.0,
            e.policy_revision.0,
            e.created_unix_ms,
            e.outcome,
            d.map(|x| sup_action_str(x.action)),
            d.map(|x| x.reason.clone()),
            d.map(|x| x.memory.clone()),
            d.map(|x| x.followup.clone()),
            e.action_request_id.map(|v| v.to_string()),
            e.knowledge_id.map(|v| v.to_string()),
        ],
    )?;
    Ok(())
}

// ---- Routing & Title Evaluations ----

// ---- Question Evaluations ----

// ---- Memory Evaluations ----

// ---- Workspace Recoveries ----

// ---- Migration ----

#[path = "workflow_storage/evaluations.rs"]
mod evaluations;
pub(super) use evaluations::load_routing_evaluation;
pub(super) use evaluations::load_workspace_recovery;
pub(super) use evaluations::pending_memory_evaluations;
pub(super) use evaluations::save_memory_evaluation;
pub(super) use evaluations::save_question_evaluation;
pub(super) use evaluations::save_routing_evaluation;
pub(super) use evaluations::save_workspace_recovery;

#[path = "workflow_storage/directs.rs"]
mod directs;
pub(super) use directs::clear_direct_pending_turn;
pub(super) use directs::direct_by_root;
pub(super) use directs::direct_by_stream;
pub(super) use directs::directs_for_ids;
#[cfg(test)]
use directs::lifecycle_direct_by_stream_sql;
pub(super) use directs::list_directs;
pub(super) use directs::load_direct;
pub(super) use directs::read_direct_state;
pub(super) use directs::refresh_queue_waits;
pub(super) use directs::save_direct;

mod deferred;
pub(super) use deferred::{
    delete_deferred_turn, purge_deferred_turn_inputs, query_deferred_turns, save_deferred_turn,
};
