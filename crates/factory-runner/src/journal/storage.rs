//! Legacy v1–18 migration codecs and typed standalone operation persistence.
//! The node writer is used only inside the uncommitted v12 upgrade (and old
//! fixture construction). Journal 19 normal reads/writes delegate to `records`;
//! neither the legacy tree nor its header projections survive the upgrade.
use super::Record;
use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use std::collections::BTreeSet;
use std::path::PathBuf;

pub(super) const SCHEMA_DDL: &str = "
CREATE TABLE IF NOT EXISTS identity (
    id INTEGER PRIMARY KEY CHECK(id=1),
    server TEXT NOT NULL,
    runner TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS commands (
    id TEXT PRIMARY KEY NOT NULL,
    stream_id TEXT NOT NULL,
    runner_id TEXT NOT NULL,
    ownership_epoch INTEGER NOT NULL,
    kind TEXT NOT NULL,
    state TEXT NOT NULL,
    reported INTEGER NOT NULL CHECK(reported IN (0,1)),
    has_result INTEGER NOT NULL CHECK(has_result IN (0,1)),
    inputs_purged INTEGER NOT NULL CHECK(inputs_purged IN (0,1)),
    recovery_required INTEGER NOT NULL CHECK(recovery_required IN (0,1)),
    target_git_started INTEGER NOT NULL CHECK(target_git_started IN (0,1)),
    target_git_started_known INTEGER NOT NULL CHECK(target_git_started_known IN (0,1)),
    agent_role TEXT,
    agent_read_only INTEGER,
    agent_discussion INTEGER,
    agent_defer_publication INTEGER,
    agent_reviewed_merger INTEGER,
    agent_direct_merge INTEGER,
    agent_has_files INTEGER,
    agent_workspace_path TEXT,
    agent_prompt_attempted INTEGER,
    agent_inputs_cleaned INTEGER,
    agent_has_input_prompt INTEGER,
    agent_has_input_batches INTEGER,
    agent_input_cleanup_after_ms INTEGER,
    result_agent_phase TEXT,
    result_pub_blocked INTEGER,
    result_pub_conflict INTEGER,
    archive_finished INTEGER NOT NULL CHECK(archive_finished IN (0,1)),
    archive_supplement_complete INTEGER NOT NULL CHECK(archive_supplement_complete IN (0,1)),
    archive_has_incomplete_blobs INTEGER NOT NULL CHECK(archive_has_incomplete_blobs IN (0,1)),
    archive_native_archived INTEGER NOT NULL CHECK(archive_native_archived IN (0,1)),
    archive_retry_after_ms INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS commands_unreported ON commands(reported, has_result);
CREATE INDEX IF NOT EXISTS commands_workspace ON commands(agent_workspace_path, inputs_purged);
CREATE INDEX IF NOT EXISTS commands_stream_git ON commands(stream_id, ownership_epoch, kind);
CREATE INDEX IF NOT EXISTS commands_backfill ON commands(reported, kind, inputs_purged, archive_retry_after_ms);

CREATE TABLE IF NOT EXISTS command_nodes (
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    node_id INTEGER NOT NULL,
    parent_id INTEGER,
    key_text TEXT,
    array_index INTEGER,
    value_kind TEXT NOT NULL CHECK(value_kind IN ('null','bool','int','uint','float','text','array','object')),
    bool_value INTEGER,
    int_value INTEGER,
    uint_value TEXT,
    float_value REAL,
    float_negative_zero INTEGER NOT NULL DEFAULT 0
        CHECK(float_negative_zero IN (0,1) AND
            (float_negative_zero=0 OR (value_kind='float' AND float_value IS NOT NULL AND float_value=0))),
    text_utf8 BLOB,
    PRIMARY KEY(command_id, node_id)
);

CREATE TABLE IF NOT EXISTS workspaces (
    stream_id TEXT PRIMARY KEY NOT NULL,
    repository TEXT NOT NULL,
    common_dir TEXT NOT NULL,
    path TEXT NOT NULL,
    commit_oid TEXT NOT NULL,
    ready INTEGER NOT NULL CHECK(ready IN (0,1)),
    project_id TEXT NOT NULL,
    branch TEXT NOT NULL,
    base_branch TEXT NOT NULL,
    checkpoint_command TEXT,
    checkpoint_commit TEXT,
    checkpoint_sha256 TEXT,
    checkpoint_bytes TEXT,
    setup_runner TEXT,
    setup_source TEXT,
    setup_path TEXT,
    setup_registration TEXT,
    setup_harness_enabled INTEGER,
    git_present INTEGER NOT NULL CHECK(git_present IN (0,1)),
    git_resume INTEGER,
    git_commit INTEGER,
    git_commit_message TEXT,
    git_tag_kind TEXT,
    git_tag_name TEXT,
    git_push INTEGER,
    git_remote TEXT
);

CREATE TABLE IF NOT EXISTS publications (
    command_id TEXT PRIMARY KEY NOT NULL,
    stream TEXT NOT NULL,
    epoch TEXT NOT NULL,
    target TEXT NOT NULL,
    repository TEXT NOT NULL,
    branch TEXT NOT NULL,
    parent TEXT NOT NULL,
    commit_oid TEXT NOT NULL,
    published INTEGER NOT NULL CHECK(published IN (0,1)),
    snapshot TEXT,
    merger_target TEXT,
    recovery_failed_at TEXT,
    recovery_reported INTEGER NOT NULL CHECK(recovery_reported IN (0,1)),
    preview_original_index TEXT,
    preview_original_work TEXT,
    preview_staged TEXT,
    preview_unstaged TEXT
);
CREATE INDEX IF NOT EXISTS publications_stream_epoch ON publications(stream, epoch, published);

CREATE TABLE IF NOT EXISTS target_git_executions (
    id TEXT PRIMARY KEY NOT NULL,
    path TEXT NOT NULL,
    before_oid TEXT NOT NULL,
    commit_oid TEXT,
    tag TEXT,
    push_remote TEXT,
    push_ref TEXT,
    push_url TEXT,
    expected TEXT,
    pub_state TEXT NOT NULL CHECK(pub_state IN ('unknown','fresh','retryable','blocked')),
    pub_baseline TEXT,
    project_id TEXT NOT NULL,
    branch TEXT NOT NULL,
    base_branch TEXT NOT NULL,
    checkpoint_command TEXT,
    checkpoint_commit TEXT,
    checkpoint_sha256 TEXT,
    checkpoint_bytes TEXT,
    setup_runner TEXT,
    setup_source TEXT,
    setup_path TEXT,
    setup_registration TEXT,
    setup_harness_enabled INTEGER,
    git_present INTEGER NOT NULL CHECK(git_present IN (0,1)),
    git_resume INTEGER,
    git_commit INTEGER,
    git_commit_message TEXT,
    git_tag_kind TEXT,
    git_tag_name TEXT,
    git_push INTEGER,
    git_remote TEXT
);

CREATE TABLE IF NOT EXISTS input_purge_receipts (
    request_id TEXT PRIMARY KEY NOT NULL,
    ticket_id TEXT NOT NULL,
    runner_id TEXT NOT NULL,
    complete INTEGER NOT NULL CHECK(complete IN (0,1))
);
CREATE TABLE IF NOT EXISTS input_purge_receipt_commands (
    request_id TEXT NOT NULL REFERENCES input_purge_receipts(request_id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    command_id TEXT NOT NULL,
    root_id TEXT NOT NULL,
    ownership_epoch TEXT NOT NULL,
    may_have_session INTEGER NOT NULL CHECK(may_have_session IN (0,1)),
    PRIMARY KEY(request_id, position)
);
CREATE TABLE IF NOT EXISTS input_purge_receipt_verified (
    request_id TEXT NOT NULL REFERENCES input_purge_receipts(request_id) ON DELETE CASCADE,
    root_id TEXT NOT NULL,
    PRIMARY KEY(request_id, root_id)
);
";

struct FlatNode {
    node_id: i32,
    parent_id: Option<i32>,
    key_text: Option<String>,
    array_index: Option<i32>,
    kind: &'static str,
    bool_value: Option<i64>,
    int_value: Option<i64>,
    uint_value: Option<String>,
    float_value: Option<f64>,
    text_utf8: Option<Vec<u8>>,
}

fn flatten_value(root: &serde_json::Value) -> Vec<FlatNode> {
    fn visit(
        value: &serde_json::Value,
        parent_id: Option<i32>,
        key_text: Option<String>,
        array_index: Option<i32>,
        out: &mut Vec<FlatNode>,
    ) {
        let node_id = out.len() as i32;
        match value {
            serde_json::Value::Null => out.push(FlatNode {
                node_id, parent_id, key_text, array_index, kind: "null",
                bool_value: None, int_value: None, uint_value: None, float_value: None, text_utf8: None,
            }),
            serde_json::Value::Bool(b) => out.push(FlatNode {
                node_id, parent_id, key_text, array_index, kind: "bool",
                bool_value: Some(i64::from(*b)), int_value: None, uint_value: None, float_value: None, text_utf8: None,
            }),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    out.push(FlatNode {
                        node_id, parent_id, key_text, array_index, kind: "int",
                        bool_value: None, int_value: Some(i), uint_value: None, float_value: None, text_utf8: None,
                    });
                } else if let Some(u) = n.as_u64() {
                    out.push(FlatNode {
                        node_id, parent_id, key_text, array_index, kind: "uint",
                        bool_value: None, int_value: None, uint_value: Some(u.to_string()), float_value: None, text_utf8: None,
                    });
                } else {
                    out.push(FlatNode {
                        node_id, parent_id, key_text, array_index, kind: "float",
                        bool_value: None, int_value: None, uint_value: None, float_value: n.as_f64(), text_utf8: None,
                    });
                }
            }
            serde_json::Value::String(s) => out.push(FlatNode {
                node_id, parent_id, key_text, array_index, kind: "text",
                bool_value: None, int_value: None, uint_value: None, float_value: None,
                text_utf8: Some(s.as_bytes().to_vec()),
            }),
            serde_json::Value::Array(items) => {
                out.push(FlatNode {
                    node_id, parent_id, key_text, array_index, kind: "array",
                    bool_value: None, int_value: None, uint_value: None, float_value: None, text_utf8: None,
                });
                for (idx, item) in items.iter().enumerate() {
                    visit(item, Some(node_id), None, Some(idx as i32), out);
                }
            }
            serde_json::Value::Object(map) => {
                out.push(FlatNode {
                    node_id, parent_id, key_text, array_index, kind: "object",
                    bool_value: None, int_value: None, uint_value: None, float_value: None, text_utf8: None,
                });
                for (k, v) in map {
                    visit(v, Some(node_id), Some(k.clone()), None, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    visit(root, None, None, None, &mut out);
    out
}

fn unflatten_nodes(nodes: &[FlatNode]) -> Result<serde_json::Value> {
    ensure!(!nodes.is_empty(), "Empty journal node tree");
    let len = nodes.len();
    let mut children: Vec<Vec<(Option<String>, serde_json::Value)>> = (0..len).map(|_| Vec::new()).collect();
    let mut root_val = None;
    for i in (0..len).rev() {
        let node = &nodes[i];
        ensure!(node.node_id as usize == i, "Discontiguous journal node ID");
        let val = match node.kind {
            "null" => serde_json::Value::Null,
            "bool" => serde_json::Value::Bool(node.bool_value.unwrap_or(0) != 0),
            "int" => serde_json::Value::Number(node.int_value.ok_or_else(|| anyhow::anyhow!("Missing int"))?.into()),
            "uint" => {
                let u: u64 = node.uint_value.as_deref().ok_or_else(|| anyhow::anyhow!("Missing uint"))?.parse()?;
                serde_json::Value::Number(u.into())
            }
            "float" => {
                let f = node.float_value.ok_or_else(|| anyhow::anyhow!("Missing float"))?;
                serde_json::Number::from_f64(f).map(serde_json::Value::Number).unwrap_or(serde_json::Value::Null)
            }
            "text" => {
                let b = node.text_utf8.as_ref().ok_or_else(|| anyhow::anyhow!("Missing text"))?;
                serde_json::Value::String(String::from_utf8(b.clone())?)
            }
            "array" => {
                let items = std::mem::take(&mut children[i]).into_iter().rev().map(|(_, v)| v).collect();
                serde_json::Value::Array(items)
            }
            "object" => {
                let mut map = serde_json::Map::new();
                for (k, v) in std::mem::take(&mut children[i]).into_iter().rev() {
                    map.insert(k.ok_or_else(|| anyhow::anyhow!("Missing object key"))?, v);
                }
                serde_json::Value::Object(map)
            }
            other => anyhow::bail!("Unknown journal node kind {other}"),
        };
        if i == 0 {
            root_val = Some(val);
        } else {
            let parent = node.parent_id.ok_or_else(|| anyhow::anyhow!("Missing parent"))? as usize;
            ensure!(parent < i, "Invalid parent order");
            children[parent].push((node.key_text.clone(), val));
        }
    }
    root_val.ok_or_else(|| anyhow::anyhow!("Missing root value"))
}

pub(super) fn kind_str(kind: CommandKind) -> &'static str {
    match kind {
        CommandKind::CheckOpenCode => "check_open_code",
        CommandKind::PrepareWorkspace => "prepare_workspace",
        CommandKind::RunAgent => "run_agent",
        CommandKind::Checkpoint => "checkpoint",
        CommandKind::ReviewCheckpoint => "review_checkpoint",
        CommandKind::IntegrateReview => "integrate_review",
        CommandKind::TargetGit => "target_git",
    }
}

pub(super) fn state_str(state: CommandState) -> &'static str {
    match state {
        CommandState::Pending => "pending",
        CommandState::Accepted => "accepted",
        CommandState::Succeeded => "succeeded",
        CommandState::Failed => "failed",
    }
}

fn phase_str(phase: AgentPhase) -> &'static str {
    match phase {
        AgentPhase::Starting => "starting",
        AgentPhase::Running => "running",
        AgentPhase::WaitingInput => "waiting_input",
        AgentPhase::Finalizing => "finalizing",
        AgentPhase::Unknown => "unknown",
        AgentPhase::Succeeded => "succeeded",
        AgentPhase::Failed => "failed",
        AgentPhase::Interrupted => "interrupted",
    }
}

// Require the transaction at the type boundary: header and detail replacement
// must never become separately committed states, including during migration.
pub(super) fn save_record_in(db: &Transaction<'_>, record: &Record, target_git_started_known: bool) -> Result<()> {
    super::records::save(db, record, target_git_started_known)
}

fn write_v12_migration_record(db: &Transaction<'_>, record: &Record, target_git_started_known: bool) -> Result<()> {
    let key = record.command.id.to_string();
    let spec = record.command.agent_spec.as_ref();
    let agent = record.agent.as_ref();
    let (result_agent_phase, result_pub_blocked, result_pub_conflict) = match &record.result {
        Some(CommandOutput::Agent { agent }) => (
            Some(phase_str(agent.phase)),
            Some(i64::from(publication_was_blocked(&agent.summary))),
            Some(i64::from(agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX))),
        ),
        _ => (None, None, None),
    };
    let has_incomplete_blobs = record.archive.blobs.iter().any(|b| b.offset < b.file.bytes);
    let retry_after = record.archive.retry_after_ms.min(i64::MAX as u64) as i64;
    let cleanup_after = agent.map(|a| a.input_cleanup_after_ms.min(i64::MAX as u64) as i64);

    let written = db.execute(
        "INSERT INTO commands(
            id,stream_id,runner_id,ownership_epoch,kind,state,reported,has_result,inputs_purged,
            recovery_required,target_git_started,target_git_started_known,agent_role,agent_read_only,
            agent_discussion,agent_defer_publication,agent_reviewed_merger,agent_direct_merge,
            agent_has_files,agent_workspace_path,agent_prompt_attempted,agent_inputs_cleaned,
            agent_has_input_prompt,agent_has_input_batches,agent_input_cleanup_after_ms,
            result_agent_phase,result_pub_blocked,result_pub_conflict,archive_finished,
            archive_supplement_complete,archive_has_incomplete_blobs,archive_native_archived,
            archive_retry_after_ms
         ) VALUES (
            ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33
         ) ON CONFLICT(id) DO UPDATE SET
            state=excluded.state,reported=excluded.reported,has_result=excluded.has_result,
            inputs_purged=excluded.inputs_purged,recovery_required=excluded.recovery_required,
            target_git_started=excluded.target_git_started,
            target_git_started_known=excluded.target_git_started_known,
            agent_role=excluded.agent_role,agent_read_only=excluded.agent_read_only,
            agent_discussion=excluded.agent_discussion,agent_defer_publication=excluded.agent_defer_publication,
            agent_reviewed_merger=excluded.agent_reviewed_merger,agent_direct_merge=excluded.agent_direct_merge,
            agent_has_files=excluded.agent_has_files,agent_workspace_path=excluded.agent_workspace_path,
            agent_prompt_attempted=excluded.agent_prompt_attempted,
            agent_inputs_cleaned=excluded.agent_inputs_cleaned,
            agent_has_input_prompt=excluded.agent_has_input_prompt,
            agent_has_input_batches=excluded.agent_has_input_batches,
            agent_input_cleanup_after_ms=excluded.agent_input_cleanup_after_ms,
            result_agent_phase=excluded.result_agent_phase,
            result_pub_blocked=excluded.result_pub_blocked,
            result_pub_conflict=excluded.result_pub_conflict,
            archive_finished=excluded.archive_finished,
            archive_supplement_complete=excluded.archive_supplement_complete,
            archive_has_incomplete_blobs=excluded.archive_has_incomplete_blobs,
            archive_native_archived=excluded.archive_native_archived,
            archive_retry_after_ms=excluded.archive_retry_after_ms
         WHERE commands.stream_id=excluded.stream_id
           AND commands.runner_id=excluded.runner_id
           AND commands.ownership_epoch=excluded.ownership_epoch
           AND commands.kind=excluded.kind",
        params![
            key,
            record.command.stream_id.to_string(),
            record.command.runner_id.to_string(),
            record.command.ownership_epoch as i64,
            kind_str(record.command.kind),
            state_str(record.command.state),
            i64::from(record.reported),
            i64::from(record.result.is_some()),
            i64::from(record.inputs_purged),
            i64::from(record.recovery_required),
            i64::from(record.target_git_started),
            i64::from(target_git_started_known),
            spec.map(|s| s.role.as_str()),
            spec.map(|s| i64::from(s.read_only)),
            spec.map(|s| i64::from(s.discussion)),
            spec.map(|s| i64::from(s.defer_publication)),
            spec.map(|_| i64::from(reviewed_merger(&record.command))),
            spec.map(|s| i64::from(s.prompt.starts_with(DIRECT_MERGE_PREFIX))),
            spec.map(|s| i64::from(!s.files.is_empty())),
            agent.map(|a| a.workspace.path.as_str()),
            agent.map(|a| i64::from(a.prompt_attempted)),
            agent.map(|a| i64::from(a.inputs_cleaned)),
            agent.map(|a| i64::from(a.input_prompt.is_some())),
            agent.map(|a| i64::from(!a.input_batches.is_empty())),
            cleanup_after,
            result_agent_phase,
            result_pub_blocked,
            result_pub_conflict,
            i64::from(record.archive.finished),
            i64::from(record.archive.supplement_scan_complete),
            i64::from(has_incomplete_blobs),
            i64::from(record.archive.native_archived),
            retry_after,
        ],
    )?;
    ensure!(written == 1, "command ID reused with different journal identity");

    replace_record_nodes(db, &key, &serde_json::to_value(record)?)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/journal/storage/support/save_legacy_record.rs"));

pub(super) fn replace_record_nodes(db: &Transaction<'_>, key: &str, value: &serde_json::Value) -> Result<()> {
    // Migration-only sign bit: SQLite REAL normalizes -0.0 on disk. Genuine
    // old trees have no marker; extend them transactionally before rewriting.
    // Journal 19 drops this entire transitional relation.
    if !legacy_float_marker(db)? {
        db.execute_batch("ALTER TABLE command_nodes ADD COLUMN float_negative_zero INTEGER NOT NULL DEFAULT 0
            CHECK(float_negative_zero IN (0,1) AND
                (float_negative_zero=0 OR (value_kind='float' AND float_value IS NOT NULL AND float_value=0)))")?;
    }
    db.execute("DELETE FROM command_nodes WHERE command_id=?1", [key])?;
    let nodes = flatten_value(value);
    let mut stmt = db.prepare_cached(
        "INSERT INTO command_nodes(command_id,node_id,parent_id,key_text,array_index,value_kind,bool_value,int_value,uint_value,float_value,text_utf8,float_negative_zero)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)"
    )?;
    for n in nodes {
        stmt.execute(params![
            key, n.node_id, n.parent_id, n.key_text, n.array_index, n.kind,
            n.bool_value, n.int_value, n.uint_value, n.float_value, n.text_utf8,
            n.float_value.is_some_and(|v| v == 0.0 && v.is_sign_negative()),
        ])?;
    }
    Ok(())
}

fn legacy_float_marker(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('command_nodes') WHERE name='float_negative_zero')",
        [], |r| r.get(0),
    )?)
}

pub(super) fn load_record_by_str(db: &Connection, id: &str) -> Result<Option<Record>> {
    if db.is_autocommit() {
        let tx=db.unchecked_transaction()?;
        let record=super::records::load(&tx,id)?;
        tx.commit()?;
        Ok(record)
    }else{
        super::records::load(db,id)
    }
}

pub(super) fn load_legacy_v18_record(db: &Connection, id: &str) -> Result<Option<Record>> {
    let Some(mut value) = load_record_value(db, id)? else { return Ok(None); };
    ensure!(["checkpoint","repository","container_actions","removals","compactions","excerpt"].iter()
        .all(|field|value.get(field).is_none()),
        "Legacy domain subtrees remain in schema 18; restore the original journal and migrate");
    value["checkpoint"] = serde_json::to_value(super::checkpoints::load(db, id.parse()?)?)?;
    value["repository"] = serde_json::to_value(super::repositories::load_for_command(db, id.parse()?)?)?;
    let receipts=super::operations::load(db,id.parse()?)?;
    value["container_actions"]=serde_json::to_value(receipts.controls)?;
    value["removals"]=serde_json::to_value(receipts.removals)?;
    value["compactions"]=serde_json::to_value(receipts.compactions)?;
    value["excerpt"]=serde_json::to_value(super::observations::load(db,id.parse()?)?)?;
    Ok(Some(legacy_decode(&value,&format!("command/{id}"))?))
}

pub(super) fn load_record_value(db: &Connection, id: &str) -> Result<Option<serde_json::Value>> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM commands WHERE id=?1)",
        [id],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    let marker = if legacy_float_marker(db)? { "float_negative_zero" } else { "0" };
    let mut stmt = db.prepare_cached(&format!(
        "SELECT node_id,parent_id,key_text,array_index,value_kind,bool_value,int_value,uint_value,float_value,text_utf8,{marker}
         FROM command_nodes WHERE command_id=?1 ORDER BY node_id"
    ))?;
    let nodes = stmt.query_map([id], |r| {
        let kind_s: String = r.get(4)?;
        let kind: &'static str = match kind_s.as_str() {
            "null" => "null",
            "bool" => "bool",
            "int" => "int",
            "uint" => "uint",
            "float" => "float",
            "text" => "text",
            "array" => "array",
            "object" => "object",
            _ => return Err(rusqlite::Error::InvalidQuery),
        };
        Ok(FlatNode {
            node_id: r.get(0)?,
            parent_id: r.get(1)?,
            key_text: r.get(2)?,
            array_index: r.get(3)?,
            kind,
            bool_value: r.get(5)?,
            int_value: r.get(6)?,
            uint_value: r.get(7)?,
            float_value: if r.get::<_, bool>(10)? {
                if kind != "float" || r.get::<_, Option<f64>>(8)? != Some(0.0) {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                Some(-0.0)
            } else { r.get(8)? },
            text_utf8: r.get(9)?,
        })
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let val = unflatten_nodes(&nodes)?;
    Ok(Some(val))
}

// ============================================================================
// WorkspaceSpec helper for `workspaces` and `target_git_executions`
// ============================================================================

struct SpecCols {
    project_id: String,
    branch: String,
    base_branch: String,
    checkpoint_command: Option<String>,
    checkpoint_commit: Option<String>,
    checkpoint_sha256: Option<String>,
    checkpoint_bytes: Option<String>,
    setup_runner: Option<String>,
    setup_source: Option<String>,
    setup_path: Option<String>,
    setup_registration: Option<String>,
    setup_harness_enabled: Option<i64>,
    git_present: i64,
    git_resume: Option<i64>,
    git_commit: Option<i64>,
    git_commit_message: Option<String>,
    git_tag_kind: Option<&'static str>,
    git_tag_name: Option<String>,
    git_push: Option<i64>,
    git_remote: Option<String>,
}

// ============================================================================
// Workspaces
// ============================================================================

// ============================================================================
// Publications
// ============================================================================

// ============================================================================
// Target Git Executions
// ============================================================================

// ============================================================================
// Input Purge Receipts
// ============================================================================

pub(super) fn save_purge_receipt(db: &Transaction<'_>, receipt: &crate::input_purges::Receipt) -> Result<()> {
    let key = receipt.job.request_id.to_string();
    if let Some(previous) = load_purge_receipt(db, receipt.job.request_id)? {
        ensure!(
            previous.job == receipt.job,
            "input purge request ID reused with a different immutable manifest"
        );
    }
    db.execute(
        "INSERT INTO input_purge_receipts(request_id,ticket_id,runner_id,complete)
         VALUES(?1,?2,?3,?4)
         ON CONFLICT(request_id) DO UPDATE SET complete=excluded.complete",
        params![
            key,
            receipt.job.ticket_id.to_string(),
            receipt.job.runner_id.to_string(),
            i64::from(receipt.complete),
        ],
    )?;
    db.execute("DELETE FROM input_purge_receipt_commands WHERE request_id=?1", [&key])?;
    for (pos, cmd) in receipt.job.commands.iter().enumerate() {
        db.execute(
            "INSERT INTO input_purge_receipt_commands(request_id,position,command_id,root_id,ownership_epoch,may_have_session)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                key,
                pos as i64,
                cmd.id.to_string(),
                cmd.root.to_string(),
                cmd.ownership_epoch.to_string(),
                i64::from(cmd.may_have_session),
            ],
        )?;
    }
    db.execute("DELETE FROM input_purge_receipt_verified WHERE request_id=?1", [&key])?;
    for root in &receipt.verified_roots {
        db.execute(
            "INSERT INTO input_purge_receipt_verified(request_id,root_id) VALUES(?1,?2)",
            params![key, root.to_string()],
        )?;
    }
    Ok(())
}

pub(super) fn load_purge_receipt(db: &Connection, request_id: RequestId) -> Result<Option<crate::input_purges::Receipt>> {
    let key = request_id.to_string();
    let header: Option<(String, String, i64)> = db.query_row(
        "SELECT ticket_id,runner_id,complete FROM input_purge_receipts WHERE request_id=?1",
        [&key],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).optional()?;
    let Some((ticket_id, runner_id, complete)) = header else { return Ok(None); };

    let mut commands = Vec::new();
    {
        let mut stmt = db.prepare(
            "SELECT command_id,root_id,ownership_epoch,may_have_session FROM input_purge_receipt_commands
             WHERE request_id=?1 ORDER BY position"
        )?;
        for row in stmt.query_map([&key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)))? {
            let (cid, root, epoch, may_have) = row?;
            commands.push(factory_protocol::input_purges::InputPurgeCommand {
                id: cid.parse()?,
                root: root.parse()?,
                ownership_epoch: epoch.parse()?,
                may_have_session: may_have != 0,
            });
        }
    }

    let mut verified_roots = BTreeSet::new();
    {
        let mut stmt = db.prepare(
            "SELECT root_id FROM input_purge_receipt_verified WHERE request_id=?1 ORDER BY root_id"
        )?;
        for row in stmt.query_map([&key], |r| r.get::<_, String>(0))? {
            verified_roots.insert(row?.parse()?);
        }
    }

    Ok(Some(crate::input_purges::Receipt {
        job: factory_protocol::input_purges::InputPurgeJob {
            request_id,
            ticket_id: ticket_id.parse()?,
            runner_id: runner_id.parse()?,
            commands,
        },
        verified_roots,
        complete: complete != 0,
    }))
}

// ============================================================================
// Migration from legacy user_version 1..11 -> 12
// ============================================================================

fn table_has_data_column(tx: &Transaction<'_>, table: &str) -> Result<bool> {
    let mut stmt = tx.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(cols.iter().any(|c| c == "data"))
}

// Migration only. Serde normally ignores unknown fields on many historical
// types. Refuse conversion if any supplied value would disappear or change.
// Newly materialized defaults are allowed; original fields are not discarded.
fn legacy_decode<T: serde::de::DeserializeOwned + serde::Serialize>(
    value: &serde_json::Value, identity: &str,
) -> Result<T> {
    fn check(source: &serde_json::Value, target: &serde_json::Value, path: &str) -> Result<()> {
        match (source, target) {
            (serde_json::Value::Object(source), serde_json::Value::Object(target)) => {
                for (key, value) in source {
                    let next = format!("{path}.{key}");
                    let other = target.get(key).ok_or_else(|| anyhow::anyhow!(
                        "Unmodeled legacy attribute at {next}; add a lossless typed adapter before retrying"
                    ))?;
                    check(value, other, &next)?;
                }
            }
            (serde_json::Value::Array(source), serde_json::Value::Array(target)) => {
                ensure!(source.len() == target.len(), "Legacy list length changed at {path}");
                for (index, (a, b)) in source.iter().zip(target).enumerate() {
                    check(a, b, &format!("{path}[{index}]"))?;
                }
            }
            _ => ensure!(source == target,
                "Unmodeled legacy value at {path}; add a lossless typed adapter before retrying"),
        }
        Ok(())
    }
    let decoded: T = serde_json::from_value(value.clone())?;
    check(value, &serde_json::to_value(&decoded)?, identity)?;
    Ok(decoded)
}

pub(super) fn migrate_v12(tx: &Transaction<'_>) -> Result<()> {
    let legacy_commands: Vec<(String, String)> = if table_has_data_column(tx, "commands")? {
        let mut stmt = tx.prepare("SELECT id,data FROM commands ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        tx.execute_batch("DROP TABLE commands;")?;
        rows
    } else {
        Vec::new()
    };

    let legacy_workspaces: Vec<(String, String)> = if table_has_data_column(tx, "workspaces")? {
        let mut stmt = tx.prepare("SELECT stream_id,data FROM workspaces ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        tx.execute_batch("DROP TABLE workspaces;")?;
        rows
    } else {
        Vec::new()
    };

    let legacy_publications: Vec<(String, String)> = if table_has_data_column(tx, "publications")? {
        let mut stmt = tx.prepare("SELECT command_id,data FROM publications ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        tx.execute_batch("DROP TABLE publications;")?;
        rows
    } else {
        Vec::new()
    };

    let legacy_target_git: Vec<(String, String)> = if table_has_data_column(tx, "target_git_executions")? {
        let mut stmt = tx.prepare("SELECT id,data FROM target_git_executions ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        tx.execute_batch("DROP TABLE target_git_executions;")?;
        rows
    } else {
        Vec::new()
    };

    let legacy_purges: Vec<(String, String)> = if table_has_data_column(tx, "input_purge_receipts")? {
        let mut stmt = tx.prepare("SELECT request_id,data FROM input_purge_receipts ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        tx.execute_batch("DROP TABLE input_purge_receipts;")?;
        rows
    } else {
        Vec::new()
    };

    tx.execute_batch(SCHEMA_DDL)?;
    tx.execute_batch(super::harnesses::DDL)?;

    for (id, raw) in legacy_commands {
        let val: serde_json::Value = serde_json::from_str(&raw)?;
        let known = val.get("target_git_started").and_then(|v| v.as_bool()).is_some();
        let rec: Record = legacy_decode(&val, &format!("command/{id}"))?;
        if let Some(checkpoint) = val.get("checkpoint").filter(|v| !v.is_null()) {
            ensure!(*checkpoint == serde_json::to_value(&rec.checkpoint)?,
                "Unsupported legacy checkpoint fields in command {id}; add a typed adapter before retrying");
        }
        ensure!(rec.command.id.to_string() == id, "Legacy runner command ID mismatch");
        write_v12_migration_record(tx, &rec, known)?;
    }

    for (stream_key, raw) in legacy_workspaces {
        let plan: crate::workspace::Plan = legacy_decode(&serde_json::from_str(&raw)?, &format!("workspace/{stream_key}"))?;
        save_workspace(tx, &stream_key, &plan)?;
    }

    for (id_str, raw) in legacy_publications {
        let id: CommandId = id_str.parse()?;
        let plan: crate::publication::Plan = legacy_decode(&serde_json::from_str(&raw)?, &format!("publication/{id_str}"))?;
        save_publication(tx, id, &plan, false)?;
    }

    for (key, raw) in legacy_target_git {
        let state: crate::target_git::Execution = legacy_decode(&serde_json::from_str(&raw)?, &format!("target-git/{key}"))?;
        save_target_git(tx, &key, &state)?;
    }

    for (req_str, raw) in legacy_purges {
        let receipt: crate::input_purges::Receipt = legacy_decode(&serde_json::from_str(&raw)?, &format!("purge/{req_str}"))?;
        ensure!(receipt.job.request_id.to_string() == req_str, "Legacy purge receipt ID mismatch");
        save_purge_receipt(tx, &receipt)?;
    }

    tx.execute_batch("PRAGMA user_version=12;")?;
    Ok(())
}

#[path = "storage/workspaces.rs"]
mod workspaces;
#[path = "storage/publication_git.rs"]
mod publication_git;
use workspaces::encode_spec;
use workspaces::decode_spec;
use workspaces::schema_version;
pub(super) use workspaces::save_workspace;
pub(super) use workspaces::load_workspace;
pub(super) use workspaces::load_workspace_v19;
pub(super) use workspaces::save_workspace_legacy;
pub(super) use workspaces::load_workspace_legacy;
pub(super) use publication_git::save_publication;
pub(super) use publication_git::load_publication_by_str;
pub(super) use publication_git::save_target_git;
pub(super) use publication_git::load_target_git;
pub(super) use publication_git::load_target_git_v19;
pub(super) use publication_git::save_target_git_legacy;
pub(super) use publication_git::load_target_git_legacy;
