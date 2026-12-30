//! Typed relational storage and lossless migration for devices, knowledge,
//! notifications, releases, model settings, skills and MCP catalogs.
use super::*;
use factory_protocol::{
    mcp::{LocalMcpCatalog, ProjectLocalMcps, RemoteMcp, RemoteMcpAuth},
    models::{FactoryModelSettings, ModelAccess, ModelSelection, ModelTransport, ProjectModelSettings, RoleModels, TaskModels},
    releases::{Release, Status as ReleaseStatus, Values as ReleaseValues},
    skills::FactorySkillSummary,
};
use std::collections::BTreeMap;

fn num(row: &pg::Row, column: &str) -> pg::Result<u64> {
    row.get::<_, String>(column)?.parse().map_err(|_| pg::Error::Conversion)
}

fn id<T: std::str::FromStr>(row: &pg::Row, column: &str) -> pg::Result<T> {
    row.get::<_, String>(column)?.parse().map_err(|_| pg::Error::Conversion)
}

fn opt_id<T: std::str::FromStr>(row: &pg::Row, column: &str) -> pg::Result<Option<T>> {
    row.get::<_, Option<String>>(column)?
        .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
        .transpose()
}

// ---- Devices ----
const DEVICE_COLS: &str = "id,name,role,runner_id,created_ms::text AS created_ms,revoked<>0 AS is_revoked";

fn device_role_str(role: DeviceRole) -> &'static str {
    match role {
        DeviceRole::Admin => "admin",
        DeviceRole::Operator => "operator",
        DeviceRole::Runner => "runner",
    }
}

fn device_row(row: &pg::Row) -> pg::Result<Device> {
    Ok(Device {
        id: id(row, "id")?,
        name: row.get("name")?,
        role: match row.get::<_, String>("role")?.as_str() {
            "admin" => DeviceRole::Admin,
            "operator" => DeviceRole::Operator,
            "runner" => DeviceRole::Runner,
            _ => return Err(pg::Error::Conversion),
        },
        runner_id: opt_id(row, "runner_id")?,
        created_unix_ms: num(row, "created_ms")?,
        revoked: row.get("is_revoked")?,
    })
}

pub(super) fn device_by_token(db: &Connection, token_hash: &str) -> Result<Option<Device>> {
    Ok(db.query_row(
        &format!("SELECT {DEVICE_COLS} FROM devices WHERE token_hash=$1 AND revoked=0"),
        [token_hash],
        device_row,
    ).optional()?)
}

pub(super) fn device_by_id(db: &Connection, device_id: DeviceId) -> Result<Option<Device>> {
    Ok(db.query_row(
        &format!("SELECT {DEVICE_COLS} FROM devices WHERE id=$1"),
        [device_id.to_string()],
        device_row,
    ).optional()?)
}

pub(super) fn revoke_runner_devices(tx: &Transaction<'_>, runner: RunnerId) -> Result<()> {
    let mut stmt = tx.prepare(&format!("UPDATE devices SET revoked=1
        WHERE runner_id=$1 AND role='runner' AND revoked=0 RETURNING {DEVICE_COLS}"))?;
    for device in stmt.query_map([runner.to_string()], device_row)?.collect::<pg::Result<Vec<_>>>()? {
        event(tx, "device.revoked", device.id.to_string(), &device)?;
    }
    Ok(())
}

pub(super) fn all_devices(db: &Connection) -> Result<Vec<Device>> {
    let mut stmt = db.prepare(&format!("SELECT {DEVICE_COLS} FROM devices ORDER BY rowid NULLS FIRST"))?;
    Ok(stmt.query_map([], device_row)?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn insert_device(tx: &Transaction<'_>, token_hash: &str, d: &Device) -> Result<()> {
    tx.execute(
        "INSERT INTO devices(id,token_hash,name,role,runner_id,created_ms,revoked) VALUES($1,$2,$3,$4,$5,$6,$7)",
        params![
            d.id.to_string(),
            token_hash,
            d.name,
            device_role_str(d.role),
            d.runner_id.map(|r| r.to_string()),
            d.created_unix_ms,
            i64::from(d.revoked),
        ],
    )?;
    Ok(())
}

// ---- Knowledge ----
pub(super) const KNOWLEDGE_COLS: &str = "id,project_id,ticket_id,revision::text AS revision,branch,
    supersedes,superseded_by,title,content,source,source_command,priority,retired<>0 AS is_retired,
    created_ms::text AS created_ms";

pub(super) fn knowledge_row(row: &pg::Row) -> pg::Result<KnowledgeNote> {
    let priority: i64 = row.get("priority")?;
    Ok(KnowledgeNote {
        id: id(row, "id")?,
        project_id: id(row, "project_id")?,
        ticket_id: opt_id(row, "ticket_id")?,
        revision: Revision(num(row, "revision")?),
        branch: row.get("branch")?,
        supersedes: opt_id(row, "supersedes")?,
        superseded_by: opt_id(row, "superseded_by")?,
        title: row.get("title")?,
        content: row.get("content")?,
        source: row.get("source")?,
        source_command: opt_id(row, "source_command")?,
        priority: u8::try_from(priority).map_err(|_| pg::Error::Conversion)?,
        retired: row.get("is_retired")?,
        created_unix_ms: num(row, "created_ms")?,
    })
}

pub(super) fn load_knowledge(db: &Connection, note_id: KnowledgeId) -> Result<Option<KnowledgeNote>> {
    Ok(db.query_row(
        &format!("SELECT {KNOWLEDGE_COLS} FROM knowledge WHERE id=$1"),
        [note_id.to_string()],
        knowledge_row,
    ).optional()?)
}

pub(super) fn query_knowledge(db: &Connection, predicate: &str, values: impl pg::Params) -> Result<Vec<KnowledgeNote>> {
    let mut stmt = db.prepare(&format!("SELECT {KNOWLEDGE_COLS} FROM knowledge k {predicate}"))?;
    Ok(stmt.query_map(values, knowledge_row)?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn save_knowledge(tx: &Transaction<'_>, n: &KnowledgeNote) -> Result<()> {
    tx.execute(
        "INSERT INTO knowledge(id,project_id,ticket_id,revision,branch,supersedes,superseded_by,
            title,content,source,source_command,priority,retired,created_ms)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         ON CONFLICT(id) DO UPDATE SET project_id=EXCLUDED.project_id,ticket_id=EXCLUDED.ticket_id,
            revision=EXCLUDED.revision,branch=EXCLUDED.branch,supersedes=EXCLUDED.supersedes,
            superseded_by=EXCLUDED.superseded_by,title=EXCLUDED.title,content=EXCLUDED.content,
            source=EXCLUDED.source,source_command=EXCLUDED.source_command,priority=EXCLUDED.priority,
            retired=EXCLUDED.retired,created_ms=EXCLUDED.created_ms",
        params![
            n.id.to_string(),
            n.project_id.to_string(),
            n.ticket_id.map(|t| t.to_string()),
            n.revision.0,
            n.branch,
            n.supersedes.map(|k| k.to_string()),
            n.superseded_by.map(|k| k.to_string()),
            n.title,
            n.content,
            n.source,
            n.source_command.map(|c| c.to_string()),
            n.priority,
            i64::from(n.retired),
            n.created_unix_ms,
        ],
    )?;
    Ok(())
}

// ---- Notifications ----
pub(super) fn notifications_filtered(db: &Connection, owner: &str, ceiling: u64, unread_only: bool) -> Result<Vec<Notification>> {
    let mut stmt = db.prepare(
        "SELECT n.id,n.project_id,n.command_id,n.question_id,n.ticket_id,n.title,n.kind,
            n.created_ms::text AS created_ms,
            EXISTS(SELECT 1 FROM notification_reads r WHERE r.owner=$1 AND r.notification_id=n.id) AS is_read
         FROM notifications n WHERE n.id<$2
            AND (NOT $3::boolean OR NOT EXISTS(SELECT 1 FROM notification_reads r
                WHERE r.owner=$1 AND r.notification_id=n.id))
         ORDER BY n.id DESC NULLS LAST LIMIT 101",
    )?;
    Ok(stmt.query_map(params![owner, ceiling, unread_only], |row| {
        Ok(Notification {
            id: row.get("id")?,
            project_id: opt_id(row, "project_id")?,
            command_id: opt_id(row, "command_id")?,
            question_id: opt_id(row, "question_id")?,
            ticket_id: opt_id(row, "ticket_id")?,
            title: row.get("title")?,
            kind: row.get("kind")?,
            created_unix_ms: num(row, "created_ms")?,
            read: row.get("is_read")?,
        })
    })?.collect::<pg::Result<Vec<_>>>()?)
}

// ---- Releases ----

// ---- Model Settings ----

pub(super) const TASK_MODEL_COLS: &str = "m.override_access_id,m.override_model_id,
    m.orchestrator_access_id,m.orchestrator_model_id,m.implementer_access_id,m.implementer_model_id,
    m.reviewer_access_id,m.reviewer_model_id,m.supervisor_access_id,m.supervisor_model_id,
    m.memorizer_access_id,m.memorizer_model_id";

// ---- Skills ----

// ---- MCP Catalogs & Grants ----

// ---- Remote MCPs ----
const REMOTE_MCP_COLS: &str = "id,revision::text AS revision,name,url,auth_kind,header_name,header_bearer,
    oauth_client_id,oauth_auth_url,oauth_token_url,oauth_redirect_uri,oauth_scope,has_key,sealed";

// ---- Migration ----

#[path = "catalog_storage/releases.rs"]
mod releases;
#[path = "catalog_storage/models.rs"]
mod models;
mod reasoning;
#[path = "catalog_storage/skills.rs"]
mod skills;
#[path = "catalog_storage/mcps.rs"]
mod mcps;
pub(super) use releases::query_releases;
pub(super) use releases::release_metadata;
pub(super) use releases::insert_release;
pub(super) use releases::update_release_row;
pub(super) use models::load_factory_models;
pub(super) use models::save_factory_models;
pub(super) use models::enable_factory_models;
pub(super) use models::load_project_models;
pub(super) use models::all_project_models;
pub(super) use models::save_project_models;
pub(super) use models::load_task_models;
pub(super) use models::save_task_models;
pub(super) use models::save_oauth_outcome;
pub(super) use models::load_oauth_outcome;
pub(super) use skills::load_project_skills;
pub(super) use skills::save_project_skills;
pub(super) use skills::load_task_skills;
pub(super) use skills::save_task_skills;
pub(super) use skills::factory_skill_catalog;
pub(super) use skills::factory_skill_bytes;
pub(super) use skills::insert_factory_skill;
pub(super) use skills::load_factory_skill_bundle;
pub(super) use mcps::load_local_mcp_catalog;
pub(super) use mcps::save_local_mcp_catalog;
pub(super) use mcps::load_project_mcps;
pub(super) use mcps::save_project_mcps;
pub(super) use mcps::load_task_mcps;
pub(super) use mcps::save_task_mcps;
pub(super) use mcps::active_remote_mcps;
pub(super) use mcps::load_remote_mcp;
pub(super) use mcps::remote_mcp_revision;
pub(super) use mcps::save_remote_mcp_row;
pub(super) use mcps::tombstone_remote_mcp;
