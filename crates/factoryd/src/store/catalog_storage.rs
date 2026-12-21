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
fn release_status_str(status: ReleaseStatus) -> &'static str {
    match status {
        ReleaseStatus::Running => "running",
        ReleaseStatus::Succeeded => "succeeded",
        ReleaseStatus::Failed => "failed",
        ReleaseStatus::Cancelled => "cancelled",
    }
}

fn read_release_status(raw: &str) -> pg::Result<ReleaseStatus> {
    match raw {
        "running" => Ok(ReleaseStatus::Running),
        "succeeded" => Ok(ReleaseStatus::Succeeded),
        "failed" => Ok(ReleaseStatus::Failed),
        "cancelled" => Ok(ReleaseStatus::Cancelled),
        _ => Err(pg::Error::Conversion),
    }
}

fn write_release_attributes(tx: &Transaction<'_>, release_id: RequestId, attrs: &ReleaseValues) -> Result<()> {
    tx.execute("DELETE FROM project_release_attributes WHERE release_id=$1", [release_id.to_string()])?;
    for (key, value) in attrs {
        let (kind, b, i, u, f, t) = match value {
            serde_json::Value::Bool(v) => ("bool", Some(*v), None, None, None, None),
            serde_json::Value::Number(n) => {
                if let Some(v) = n.as_i64() {
                    ("int", None, Some(v), None, None, None)
                } else if let Some(v) = n.as_u64() {
                    ("uint", None, None, Some(v), None, None)
                } else if let Some(v) = n.as_f64() {
                    ("float", None, None, None, Some(v), None)
                } else {
                    return Err(StoreError::Invalid("Invalid release attribute number"));
                }
            }
            serde_json::Value::String(s) => ("text", None, None, None, None, Some(s.clone())),
            _ => return Err(StoreError::Invalid("Unsupported release attribute type")),
        };
        tx.execute(
            "INSERT INTO project_release_attributes(release_id,attr_key,value_kind,bool_value,int_value,uint_value,float_value,text_value)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            params![release_id.to_string(), key, kind, b, i, u, f, t],
        )?;
    }
    Ok(())
}

fn load_release_attributes(db: &Connection, ids: Vec<String>) -> Result<BTreeMap<String, ReleaseValues>> {
    let mut map = BTreeMap::<String, ReleaseValues>::new();
    if ids.is_empty() {
        return Ok(map);
    }
    let mut stmt = db.prepare(
        "SELECT release_id,attr_key,value_kind,bool_value,int_value,uint_value::text AS uint_value,float_value,text_value
         FROM project_release_attributes WHERE release_id=ANY($1::text[]) ORDER BY release_id,attr_key",
    )?;
    for row in stmt.query_map([ids], |row| {
        let val = match row.get::<_, String>("value_kind")?.as_str() {
            "bool" => serde_json::Value::Bool(row.get("bool_value")?),
            "int" => serde_json::Value::Number(row.get::<_, i64>("int_value")?.into()),
            "uint" => serde_json::Value::Number(num(row, "uint_value")?.into()),
            "float" => serde_json::Number::from_f64(row.get("float_value")?)
                .map(serde_json::Value::Number)
                .ok_or(pg::Error::Conversion)?,
            "text" => serde_json::Value::String(row.get("text_value")?),
            _ => return Err(pg::Error::Conversion),
        };
        Ok((row.get::<_, String>("release_id")?, row.get::<_, String>("attr_key")?, val))
    })? {
        let (rel, key, val) = row?;
        map.entry(rel).or_default().insert(key, val);
    }
    Ok(map)
}

pub(super) fn query_releases(db: &Connection, predicate: &str, values: impl pg::Params) -> Result<Vec<(Release, String, bool)>> {
    release_projection(db,predicate,values,true)
}

pub(super) fn release_metadata(db: &Connection, predicate: &str, values: impl pg::Params) -> Result<Vec<Release>> {
    Ok(release_projection(db,predicate,values,false)?.into_iter().map(|(release,_,_)|release).collect())
}

fn release_projection(db: &Connection, predicate: &str, values: impl pg::Params, detail: bool) -> Result<Vec<(Release, String, bool)>> {
    // Exact announcement contract, including matching RESUME_TAG and CRLF.
    // Evaluate only the bounded selected page; never transfer log bodies to Rust.
    let tag=if detail {"NULL::text"} else {
        r"substring(log from '(?n)^Release (v[0-9]+\.[0-9]+\.[0-9]+): Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=\1 wiederholen\.\r?$')"
    };
    let log=if detail {"log"} else {"''::text AS log"};
    let mut stmt = db.prepare(&format!(
        "SELECT id,project_id,runner_id,status,started_ms::text AS started_ms,finished_ms::text AS finished_ms,script,
            checkout_commit,checkout_dirty,{log},{tag} AS tag,active<>0 AS is_active,cancelled<>0 AS is_cancelled
         FROM project_releases {predicate}"
    ))?;
    let mut items = stmt.query_map(values, |row| {
        let status = read_release_status(&row.get::<_, String>("status")?)?;
        let active: bool = row.get("is_active")?;
        let cancelled: bool = row.get("is_cancelled")?;
        Ok((
            Release {
                id: id(row, "id")?,
                project: id(row, "project_id")?,
                runner: id(row, "runner_id")?,
                status,
                cancel_requested: status == ReleaseStatus::Running && active && cancelled,
                started_unix_ms: num(row, "started_ms")?,
                finished_unix_ms: opt_id(row, "finished_ms")?,
                script: row.get("script")?,
                checkout_commit: row.get("checkout_commit")?,
                checkout_dirty: row.get("checkout_dirty")?,
                tag: row.get("tag")?,
                attributes: BTreeMap::new(),
            },
            row.get::<_, String>("log")?,
            cancelled,
        ))
    })?.collect::<pg::Result<Vec<_>>>()?;
    let ids = items.iter().map(|(r, _, _)| r.id.to_string()).collect::<Vec<_>>();
    let mut attrs = load_release_attributes(db, ids)?;
    for (r, _, _) in &mut items {
        if let Some(a) = attrs.remove(&r.id.to_string()) {
            r.attributes = a;
        }
    }
    Ok(items)
}

pub(super) fn insert_release(tx: &Transaction<'_>, registration: RegistrationId, lease_until: u64, run: &Release) -> Result<()> {
    tx.execute(
        "INSERT INTO project_releases(id,project_id,registration,runner_id,status,active,cancelled,lease_until,started_ms,script,checkout_commit,checkout_dirty,log)
         VALUES($1,$2,$3,$4,$5,1,0,$6,$7,$8,$9,$10,'')",
        params![
            run.id.to_string(),
            run.project.to_string(),
            registration.to_string(),
            run.runner.to_string(),
            release_status_str(run.status),
            lease_until,
            run.started_unix_ms,
            run.script,
            run.checkout_commit,
            run.checkout_dirty,
        ],
    )?;
    write_release_attributes(tx, run.id, &run.attributes)
}

pub(super) fn update_release_row(tx: &Transaction<'_>, active: bool, lease_until: u64, run: &Release, log: &str) -> Result<()> {
    tx.execute(
        "UPDATE project_releases SET active=$1,lease_until=$2,status=$3,checkout_commit=$4,checkout_dirty=$5,log=$6,finished_ms=COALESCE(finished_ms,$8) WHERE id=$7",
        params![
            i64::from(active),
            lease_until,
            release_status_str(run.status),
            run.checkout_commit,
            run.checkout_dirty,
            log,
            run.id.to_string(),
            run.finished_unix_ms,
        ],
    )?;
    write_release_attributes(tx, run.id, &run.attributes)
}

// ---- Model Settings ----
fn read_selection(row: &pg::Row, access_col: &str, model_col: &str) -> pg::Result<Option<ModelSelection>> {
    match row.get::<_, Option<String>>(access_col)? {
        Some(access_id) => Ok(Some(ModelSelection {
            access_id,
            model_id: row.get(model_col)?,
        })),
        None => Ok(None),
    }
}

fn read_roles(row: &pg::Row) -> pg::Result<RoleModels> {
    Ok(RoleModels {
        orchestrator: read_selection(row, "orchestrator_access_id", "orchestrator_model_id")?,
        implementer: read_selection(row, "implementer_access_id", "implementer_model_id")?,
        reviewer: read_selection(row, "reviewer_access_id", "reviewer_model_id")?,
        supervisor: read_selection(row, "supervisor_access_id", "supervisor_model_id")?,
        memorizer: read_selection(row, "memorizer_access_id", "memorizer_model_id")?,
        merger: read_selection(row, "merger_access_id", "merger_model_id")?,
    })
}

fn transport_str(t: ModelTransport) -> &'static str {
    match t {
        ModelTransport::Chat => "chat",
        ModelTransport::Responses => "responses",
        ModelTransport::Messages => "messages",
    }
}

fn read_transport(s: &str) -> pg::Result<ModelTransport> {
    match s {
        "chat" => Ok(ModelTransport::Chat),
        "responses" => Ok(ModelTransport::Responses),
        "messages" => Ok(ModelTransport::Messages),
        _ => Err(pg::Error::Conversion),
    }
}

pub(super) fn load_factory_models(db: &Connection) -> Result<Option<FactoryModelSettings>> {
    let header = db.query_row(
        "SELECT revision::text AS revision,default_access_id,default_model_id,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id
         FROM factory_model_settings WHERE id=1",
        [],
        |row| {
            Ok((
                Revision(num(row, "revision")?),
                read_selection(row, "default_access_id", "default_model_id")?,
                read_roles(row)?,
            ))
        },
    ).optional()?;
    let Some((revision, default_model, roles)) = header else { return Ok(None); };
    let mut stmt = db.prepare("SELECT access_id,name FROM factory_model_accesses ORDER BY position")?;
    let mut accesses = stmt.query_map([], |row| {
        Ok(ModelAccess {
            id: row.get(0)?,
            name: row.get(1)?,
            models: Vec::new(),
            transports: BTreeMap::new(),
        })
    })?.collect::<pg::Result<Vec<_>>>()?;
    let mut idx = BTreeMap::new();
    for (i, a) in accesses.iter().enumerate() {
        idx.insert(a.id.clone(), i);
    }
    let mut stmt = db.prepare(
        "SELECT access_id,model_id,transport FROM factory_model_access_models ORDER BY access_id,position",
    )?;
    for row in stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?.map(|t| read_transport(&t)).transpose()?,
        ))
    })? {
        let (access_id, model_id, transport) = row?;
        if let Some(&i) = idx.get(&access_id) {
            if let Some(t) = transport {
                accesses[i].transports.insert(model_id.clone(), t);
            }
            accesses[i].models.push(model_id);
        }
    }
    Ok(Some(FactoryModelSettings { revision, default_model, roles, accesses }))
}

pub(super) fn save_factory_models(tx: &Transaction<'_>, s: &FactoryModelSettings) -> Result<()> {
    let sel = |m: &Option<ModelSelection>| (m.as_ref().map(|x| x.access_id.clone()), m.as_ref().map(|x| x.model_id.clone()));
    let (da, dm) = sel(&s.default_model);
    let (oa, om) = sel(&s.roles.orchestrator);
    let (ia, im) = sel(&s.roles.implementer);
    let (ra, rm) = sel(&s.roles.reviewer);
    let (sa, sm) = sel(&s.roles.supervisor);
    let (ma, mm) = sel(&s.roles.memorizer);
    let (mga, mgm) = sel(&s.roles.merger);
    tx.execute(
        "INSERT INTO factory_model_settings(id,revision,default_access_id,default_model_id,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id)
         VALUES(1,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)
         ON CONFLICT(id) DO UPDATE SET revision=EXCLUDED.revision,
            default_access_id=EXCLUDED.default_access_id,default_model_id=EXCLUDED.default_model_id,
            orchestrator_access_id=EXCLUDED.orchestrator_access_id,orchestrator_model_id=EXCLUDED.orchestrator_model_id,
            implementer_access_id=EXCLUDED.implementer_access_id,implementer_model_id=EXCLUDED.implementer_model_id,
            reviewer_access_id=EXCLUDED.reviewer_access_id,reviewer_model_id=EXCLUDED.reviewer_model_id,
            supervisor_access_id=EXCLUDED.supervisor_access_id,supervisor_model_id=EXCLUDED.supervisor_model_id,
            memorizer_access_id=EXCLUDED.memorizer_access_id,memorizer_model_id=EXCLUDED.memorizer_model_id,
            merger_access_id=EXCLUDED.merger_access_id,merger_model_id=EXCLUDED.merger_model_id",
        params![s.revision.0, da, dm, oa, om, ia, im, ra, rm, sa, sm, ma, mm, mga, mgm],
    )?;
    tx.execute("DELETE FROM factory_model_accesses", [])?;
    for (pos, access) in s.accesses.iter().enumerate() {
        tx.execute(
            "INSERT INTO factory_model_accesses(position,access_id,name) VALUES($1,$2,$3)",
            params![pos, access.id, access.name],
        )?;
        for (mpos, model_id) in access.models.iter().enumerate() {
            let transport = access.transports.get(model_id).copied().map(transport_str);
            tx.execute(
                "INSERT INTO factory_model_access_models(access_id,position,model_id,transport) VALUES($1,$2,$3,$4)",
                params![access.id, mpos, model_id, transport],
            )?;
        }
    }
    Ok(())
}

pub(super) fn enable_factory_models(db: &Connection) -> Result<()> {
    db.execute(
        "INSERT INTO factory_model_settings(id,revision) VALUES(1,0) ON CONFLICT DO NOTHING",
        [],
    )?;
    Ok(())
}

pub(super) fn load_project_models(db: &Connection, project_id: ProjectId) -> Result<Option<ProjectModelSettings>> {
    Ok(db.query_row(
        "SELECT revision::text AS revision,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id
         FROM project_model_settings WHERE project_id=$1",
        [project_id.to_string()],
        |row| Ok(ProjectModelSettings { revision: Revision(num(row, "revision")?), roles: read_roles(row)? }),
    ).optional()?)
}

pub(super) fn all_project_models(db: &Connection) -> Result<Vec<(String, ProjectModelSettings)>> {
    let mut stmt = db.prepare(
        "SELECT project_id,revision::text AS revision,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id
         FROM project_model_settings ORDER BY project_id",
    )?;
    Ok(stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>("project_id")?,
            ProjectModelSettings { revision: Revision(num(row, "revision")?), roles: read_roles(row)? },
        ))
    })?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn save_project_models(db: &Connection, project_id: &str, s: &ProjectModelSettings) -> Result<()> {
    let sel = |m: &Option<ModelSelection>| (m.as_ref().map(|x| x.access_id.clone()), m.as_ref().map(|x| x.model_id.clone()));
    let (oa, om) = sel(&s.roles.orchestrator);
    let (ia, im) = sel(&s.roles.implementer);
    let (ra, rm) = sel(&s.roles.reviewer);
    let (sa, sm) = sel(&s.roles.supervisor);
    let (ma, mm) = sel(&s.roles.memorizer);
    let (mga, mgm) = sel(&s.roles.merger);
    db.execute(
        "INSERT INTO project_model_settings(project_id,revision,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision,
            orchestrator_access_id=EXCLUDED.orchestrator_access_id,orchestrator_model_id=EXCLUDED.orchestrator_model_id,
            implementer_access_id=EXCLUDED.implementer_access_id,implementer_model_id=EXCLUDED.implementer_model_id,
            reviewer_access_id=EXCLUDED.reviewer_access_id,reviewer_model_id=EXCLUDED.reviewer_model_id,
            supervisor_access_id=EXCLUDED.supervisor_access_id,supervisor_model_id=EXCLUDED.supervisor_model_id,
            memorizer_access_id=EXCLUDED.memorizer_access_id,memorizer_model_id=EXCLUDED.memorizer_model_id,
            merger_access_id=EXCLUDED.merger_access_id,merger_model_id=EXCLUDED.merger_model_id",
        params![project_id, s.revision.0, oa, om, ia, im, ra, rm, sa, sm, ma, mm, mga, mgm],
    )?;
    Ok(())
}

pub(super) const TASK_MODEL_COLS: &str = "m.override_access_id,m.override_model_id,
    m.orchestrator_access_id,m.orchestrator_model_id,m.implementer_access_id,m.implementer_model_id,
    m.reviewer_access_id,m.reviewer_model_id,m.supervisor_access_id,m.supervisor_model_id,
    m.memorizer_access_id,m.memorizer_model_id";

pub(super) fn task_models_row(row: &pg::Row) -> pg::Result<TaskModels> {
    Ok(TaskModels {
        implementer_override: read_selection(row, "override_access_id", "override_model_id")?,
        orchestrator: read_selection(row, "orchestrator_access_id", "orchestrator_model_id")?,
        implementer: read_selection(row, "implementer_access_id", "implementer_model_id")?,
        reviewer: read_selection(row, "reviewer_access_id", "reviewer_model_id")?,
        supervisor: read_selection(row, "supervisor_access_id", "supervisor_model_id")?,
        memorizer: read_selection(row, "memorizer_access_id", "memorizer_model_id")?,
    })
}

pub(super) fn load_task_models(db: &Connection, ticket_id: TicketId) -> Result<Option<TaskModels>> {
    Ok(db.query_row(
        &format!("SELECT {TASK_MODEL_COLS} FROM task_models m WHERE m.ticket_id=$1"),
        [ticket_id.to_string()],
        task_models_row,
    ).optional()?)
}

pub(super) fn save_task_models(db: &Connection, ticket_id: TicketId, m: &TaskModels) -> Result<()> {
    let sel = |s: &Option<ModelSelection>| (s.as_ref().map(|x| x.access_id.clone()), s.as_ref().map(|x| x.model_id.clone()));
    let (ova, ovm) = sel(&m.implementer_override);
    let (oa, om) = sel(&m.orchestrator);
    let (ia, im) = sel(&m.implementer);
    let (ra, rm) = sel(&m.reviewer);
    let (sa, sm) = sel(&m.supervisor);
    let (ma, mm) = sel(&m.memorizer);
    db.execute(
        "INSERT INTO task_models(ticket_id,override_access_id,override_model_id,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
         ON CONFLICT(ticket_id) DO UPDATE SET
            override_access_id=EXCLUDED.override_access_id,override_model_id=EXCLUDED.override_model_id,
            orchestrator_access_id=EXCLUDED.orchestrator_access_id,orchestrator_model_id=EXCLUDED.orchestrator_model_id,
            implementer_access_id=EXCLUDED.implementer_access_id,implementer_model_id=EXCLUDED.implementer_model_id,
            reviewer_access_id=EXCLUDED.reviewer_access_id,reviewer_model_id=EXCLUDED.reviewer_model_id,
            supervisor_access_id=EXCLUDED.supervisor_access_id,supervisor_model_id=EXCLUDED.supervisor_model_id,
            memorizer_access_id=EXCLUDED.memorizer_access_id,memorizer_model_id=EXCLUDED.memorizer_model_id",
        params![ticket_id.to_string(), ova, ovm, oa, om, ia, im, ra, rm, sa, sm, ma, mm],
    )?;
    Ok(())
}

pub(super) fn save_oauth_outcome(db: &Connection, access: &str, attempt: &str, result: &serde_json::Value) -> Result<()> {
    let (kind, state, def_access, def_model) = if result.get("cancelled") == Some(&serde_json::Value::Bool(true)) {
        ("cancelled", None, None, None)
    } else if let Some(s) = result.get("state").and_then(|v| v.as_str()) {
        ("state", Some(s.to_owned()), None, None)
    } else if result.get("connected") == Some(&serde_json::Value::Bool(true)) {
        if let Some(def) = result.get("automatic_default") {
            if def.is_null() {
                ("connected_new", None, None, None)
            } else {
                (
                    "connected_new",
                    None,
                    def.get("access_id").and_then(|v| v.as_str()).map(str::to_owned),
                    def.get("model_id").and_then(|v| v.as_str()).map(str::to_owned),
                )
            }
        } else {
            ("connected_rebound", None, None, None)
        }
    } else {
        return Err(StoreError::Invalid("Unsupported OAuth outcome"));
    };
    db.execute(
        "UPDATE model_oauth_completions SET outcome_kind=$3,outcome_state=$4,default_access_id=$5,default_model_id=$6
         WHERE access_id=$1 AND attempt_id=$2 AND outcome_kind IS NULL",
        params![access, attempt, kind, state, def_access, def_model],
    )?;
    Ok(())
}

pub(super) fn load_oauth_outcome(db: &Connection, access: &str, attempt: &str) -> Result<Option<Option<serde_json::Value>>> {
    let row = db.query_row(
        "SELECT outcome_kind,outcome_state,default_access_id,default_model_id
         FROM model_oauth_completions WHERE access_id=$1 AND attempt_id=$2",
        params![access, attempt],
        |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        },
    ).optional()?;
    let Some((kind, state, def_access, def_model)) = row else { return Ok(None); };
    let Some(kind) = kind else { return Ok(Some(None)); };
    let val = match kind.as_str() {
        "cancelled" => serde_json::json!({"cancelled": true}),
        "state" => serde_json::json!({"state": state.ok_or(StoreError::Internal)?}),
        "connected_rebound" => serde_json::json!({"connected": true}),
        "connected_new" => {
            let def = match (def_access, def_model) {
                (Some(access_id), Some(model_id)) => serde_json::json!({"access_id": access_id, "model_id": model_id}),
                _ => serde_json::Value::Null,
            };
            serde_json::json!({"connected": true, "automatic_default": def})
        }
        _ => return Err(StoreError::Internal),
    };
    Ok(Some(Some(val)))
}

// ---- Skills ----
pub(super) fn load_project_skills(db: &Connection, project_id: ProjectId) -> Result<Option<ProjectSkills>> {
    let rev = db.query_row(
        "SELECT revision::text AS revision FROM project_skills WHERE project_id=$1",
        [project_id.to_string()],
        |row| Ok(Revision(num(row, "revision")?)),
    ).optional()?;
    let Some(revision) = rev else { return Ok(None); };
    let mut stmt = db.prepare("SELECT skill_id FROM project_repo_skills WHERE project_id=$1 ORDER BY position")?;
    let repo_skills = stmt.query_map([project_id.to_string()], |r| r.get(0))?.collect::<pg::Result<Vec<_>>>()?;
    let mut stmt = db.prepare("SELECT skill_id,version FROM project_factory_skills WHERE project_id=$1 ORDER BY position")?;
    let factory_skills = stmt.query_map([project_id.to_string()], |r| {
        Ok(FactorySkillRef { id: r.get(0)?, version: r.get(1)? })
    })?.collect::<pg::Result<Vec<_>>>()?;
    Ok(Some(ProjectSkills { revision, repo_skills, factory_skills }))
}

pub(super) fn save_project_skills(tx: &Transaction<'_>, project_id: ProjectId, s: &ProjectSkills) -> Result<()> {
    tx.execute(
        "INSERT INTO project_skills(project_id,revision) VALUES($1,$2)
         ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision",
        params![project_id.to_string(), s.revision.0],
    )?;
    tx.execute("DELETE FROM project_repo_skills WHERE project_id=$1", [project_id.to_string()])?;
    tx.execute("DELETE FROM project_factory_skills WHERE project_id=$1", [project_id.to_string()])?;
    for (pos, skill) in s.repo_skills.iter().enumerate() {
        tx.execute(
            "INSERT INTO project_repo_skills(project_id,position,skill_id) VALUES($1,$2,$3)",
            params![project_id.to_string(), pos, skill],
        )?;
    }
    for (pos, skill) in s.factory_skills.iter().enumerate() {
        tx.execute(
            "INSERT INTO project_factory_skills(project_id,position,skill_id,version) VALUES($1,$2,$3,$4)",
            params![project_id.to_string(), pos, skill.id, skill.version],
        )?;
    }
    Ok(())
}

pub(super) fn load_task_skills(db: &Connection, ticket_id: TicketId) -> Result<Option<super::skills::SkillProfile>> {
    let selected: Option<bool> = db.query_row(
        "SELECT repo_selected FROM task_skills WHERE ticket_id=$1",
        [ticket_id.to_string()],
        |r| r.get(0),
    ).optional()?;
    let Some(repo_selected) = selected else { return Ok(None); };
    let repo = if repo_selected {
        let mut stmt = db.prepare("SELECT skill_id FROM task_repo_skills WHERE ticket_id=$1 ORDER BY position")?;
        Some(stmt.query_map([ticket_id.to_string()], |r| r.get(0))?.collect::<pg::Result<Vec<_>>>()?)
    } else {
        None
    };
    let mut stmt = db.prepare("SELECT skill_id,version FROM task_factory_skills WHERE ticket_id=$1 ORDER BY position")?;
    let factory = stmt.query_map([ticket_id.to_string()], |r| {
        Ok(FactorySkillRef { id: r.get(0)?, version: r.get(1)? })
    })?.collect::<pg::Result<Vec<_>>>()?;
    Ok(Some(super::skills::SkillProfile { repo, factory }))
}

pub(super) fn save_task_skills(tx: &Transaction<'_>, ticket_id: TicketId, s: &super::skills::SkillProfile) -> Result<()> {
    tx.execute(
        "INSERT INTO task_skills(ticket_id,repo_selected) VALUES($1,$2)
         ON CONFLICT(ticket_id) DO UPDATE SET repo_selected=EXCLUDED.repo_selected",
        params![ticket_id.to_string(), s.repo.is_some()],
    )?;
    tx.execute("DELETE FROM task_repo_skills WHERE ticket_id=$1", [ticket_id.to_string()])?;
    tx.execute("DELETE FROM task_factory_skills WHERE ticket_id=$1", [ticket_id.to_string()])?;
    for (pos, skill) in s.repo.as_deref().unwrap_or_default().iter().enumerate() {
        tx.execute(
            "INSERT INTO task_repo_skills(ticket_id,position,skill_id) VALUES($1,$2,$3)",
            params![ticket_id.to_string(), pos, skill],
        )?;
    }
    for (pos, skill) in s.factory.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_factory_skills(ticket_id,position,skill_id,version) VALUES($1,$2,$3,$4)",
            params![ticket_id.to_string(), pos, skill.id, skill.version],
        )?;
    }
    Ok(())
}

pub(super) fn factory_skill_catalog(db: &Connection) -> Result<Vec<FactorySkillSummary>> {
    let mut stmt = db.prepare(
        "SELECT id,version,name,description FROM factory_skill_versions ORDER BY id NULLS FIRST,version DESC NULLS LAST",
    )?;
    let mut items = stmt.query_map([], |r| {
        Ok(FactorySkillSummary {
            reference: FactorySkillRef { id: r.get(0)?, version: r.get(1)? },
            name: r.get(2)?,
            description: r.get(3)?,
            files: Vec::new(),
        })
    })?.collect::<pg::Result<Vec<_>>>()?;
    let mut idx = BTreeMap::new();
    for (i, item) in items.iter().enumerate() {
        idx.insert((item.reference.id.clone(), item.reference.version), i);
    }
    let mut stmt = db.prepare("SELECT skill_id,version,path FROM factory_skill_files ORDER BY skill_id,version,position")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?, r.get::<_, String>(2)?)))? {
        let (sid, ver, path) = row?;
        if let Some(&i) = idx.get(&(sid, ver)) {
            items[i].files.push(path);
        }
    }
    Ok(items)
}

pub(super) fn factory_skill_bytes(db: &Connection) -> Result<u64> {
    Ok(db.query_row(
        "SELECT COALESCE(SUM(octet_length(content_utf8)+octet_length(path)),0)::bigint FROM factory_skill_files",
        [],
        |r| r.get(0),
    )?)
}

pub(super) fn insert_factory_skill(
    tx: &Transaction<'_>,
    summary: &FactorySkillSummary,
    files: &BTreeMap<String, String>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO factory_skill_versions(id,version,name,description) VALUES($1,$2,$3,$4)",
        params![summary.reference.id, summary.reference.version, summary.name, summary.description],
    )?;
    for (pos, (path, content)) in files.iter().enumerate() {
        tx.execute(
            "INSERT INTO factory_skill_files(skill_id,version,position,path,content_utf8) VALUES($1,$2,$3,$4,$5)",
            params![summary.reference.id, summary.reference.version, pos, path, content.as_bytes()],
        )?;
    }
    Ok(())
}

pub(super) fn load_factory_skill_bundle(
    db: &Connection,
    skill: FactorySkillRef,
) -> Result<Option<factory_protocol::skills::FactorySkillBundle>> {
    let header: Option<(String, String)> = db.query_row(
        "SELECT name,description FROM factory_skill_versions WHERE id=$1 AND version=$2",
        params![skill.id, skill.version],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?;
    let Some((name, description)) = header else { return Ok(None); };
    let mut stmt = db.prepare(
        "SELECT path,content_utf8 FROM factory_skill_files WHERE skill_id=$1 AND version=$2 ORDER BY position",
    )?;
    let mut files = BTreeMap::new();
    for row in stmt.query_map(params![skill.id, skill.version], |r| {
        let text = String::from_utf8(r.get::<_, Vec<u8>>(1)?).map_err(|_| pg::Error::Conversion)?;
        Ok((r.get::<_, String>(0)?, text))
    })? {
        let (path, text) = row?;
        files.insert(path, text);
    }
    Ok(Some(factory_protocol::skills::FactorySkillBundle { reference: skill, name, description, files }))
}

// ---- MCP Catalogs & Grants ----
pub(super) fn load_local_mcp_catalog(db: &Connection) -> Result<LocalMcpCatalog> {
    let rev = db.query_row(
        "SELECT revision::text AS revision FROM local_mcp_catalog WHERE id=1",
        [],
        |r| Ok(Revision(num(r, "revision")?)),
    ).optional()?;
    let Some(revision) = rev else {
        return Ok(LocalMcpCatalog { revision: Revision(0), entries: Vec::new() });
    };
    let mut stmt = db.prepare("SELECT mcp_id,name,all_runners FROM local_mcp_entries ORDER BY position")?;
    let mut entries = stmt.query_map([], |r| {
        Ok(LocalMcp {
            id: r.get(0)?,
            name: r.get(1)?,
            all_runners: r.get(2)?,
            command: Vec::new(),
            runners: Vec::new(),
            excluded_runners: Vec::new(),
        })
    })?.collect::<pg::Result<Vec<_>>>()?;
    let mut idx = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        idx.insert(e.id.clone(), i);
    }
    let mut stmt = db.prepare("SELECT mcp_id,argument FROM local_mcp_arguments ORDER BY mcp_id,position")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (mcp_id, arg) = row?;
        if let Some(&i) = idx.get(&mcp_id) {
            entries[i].command.push(arg);
        }
    }
    let mut stmt = db.prepare("SELECT mcp_id,excluded,runner_id FROM local_mcp_runners ORDER BY mcp_id,excluded,position")?;
    for row in stmt.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, id::<RunnerId>(r, "runner_id")?))
    })? {
        let (mcp_id, excluded, runner) = row?;
        if let Some(&i) = idx.get(&mcp_id) {
            if excluded {
                entries[i].excluded_runners.push(runner);
            } else {
                entries[i].runners.push(runner);
            }
        }
    }
    Ok(LocalMcpCatalog { revision, entries })
}

pub(super) fn save_local_mcp_catalog(tx: &Transaction<'_>, c: &LocalMcpCatalog) -> Result<()> {
    tx.execute(
        "INSERT INTO local_mcp_catalog(id,revision) VALUES(1,$1)
         ON CONFLICT(id) DO UPDATE SET revision=EXCLUDED.revision",
        [c.revision.0],
    )?;
    tx.execute("DELETE FROM local_mcp_entries", [])?;
    for (pos, e) in c.entries.iter().enumerate() {
        tx.execute(
            "INSERT INTO local_mcp_entries(position,mcp_id,name,all_runners) VALUES($1,$2,$3,$4)",
            params![pos, e.id, e.name, e.all_runners],
        )?;
        for (apos, arg) in e.command.iter().enumerate() {
            tx.execute(
                "INSERT INTO local_mcp_arguments(mcp_id,position,argument) VALUES($1,$2,$3)",
                params![e.id, apos, arg],
            )?;
        }
        for (excluded, runners) in [(false, &e.runners), (true, &e.excluded_runners)] {
            for (rpos, runner) in runners.iter().enumerate() {
                tx.execute(
                    "INSERT INTO local_mcp_runners(mcp_id,excluded,position,runner_id) VALUES($1,$2,$3,$4)",
                    params![e.id, excluded, rpos, runner.to_string()],
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn load_project_mcps(db: &Connection, project_id: ProjectId) -> Result<ProjectLocalMcps> {
    let rev = db.query_row(
        "SELECT revision::text AS revision FROM project_local_mcps WHERE project_id=$1",
        [project_id.to_string()],
        |r| Ok(Revision(num(r, "revision")?)),
    ).optional()?;
    let Some(revision) = rev else {
        return Ok(ProjectLocalMcps { revision: Revision(0), required: Vec::new(), optional: Vec::new() });
    };
    let mut required = Vec::new();
    let mut optional = Vec::new();
    let mut stmt = db.prepare(
        "SELECT required,mcp_id FROM project_mcp_grants WHERE project_id=$1 ORDER BY required DESC,position",
    )?;
    for row in stmt.query_map([project_id.to_string()], |r| Ok((r.get::<_, bool>(0)?, r.get::<_, String>(1)?)))? {
        let (req, mcp_id) = row?;
        if req { required.push(mcp_id); } else { optional.push(mcp_id); }
    }
    Ok(ProjectLocalMcps { revision, required, optional })
}

pub(super) fn save_project_mcps(tx: &Transaction<'_>, project_id: ProjectId, s: &ProjectLocalMcps) -> Result<()> {
    tx.execute(
        "INSERT INTO project_local_mcps(project_id,revision) VALUES($1,$2)
         ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision",
        params![project_id.to_string(), s.revision.0],
    )?;
    tx.execute("DELETE FROM project_mcp_grants WHERE project_id=$1", [project_id.to_string()])?;
    for (req, list) in [(true, &s.required), (false, &s.optional)] {
        for (pos, mcp_id) in list.iter().enumerate() {
            tx.execute(
                "INSERT INTO project_mcp_grants(project_id,required,position,mcp_id) VALUES($1,$2,$3,$4)",
                params![project_id.to_string(), req, pos, mcp_id],
            )?;
        }
    }
    Ok(())
}

pub(super) fn load_task_mcps(db: &Connection, ticket_id: TicketId) -> Result<Option<(McpProfile, Vec<String>)>> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_local_mcps WHERE ticket_id=$1)",
        [ticket_id.to_string()],
        |r| r.get(0),
    )?;
    if !exists { return Ok(None); }
    let key = ticket_id.to_string();
    let mut stmt = db.prepare("SELECT position,mcp_id,name,all_runners FROM task_mcp_entries WHERE ticket_id=$1 ORDER BY position")?;
    let mut local = Vec::new();
    let mut idx = BTreeMap::new();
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
        let (pos, mcp) = row?;
        idx.insert(pos, local.len());
        local.push(mcp);
    }
    let mut stmt = db.prepare("SELECT mcp_position,argument FROM task_mcp_arguments WHERE ticket_id=$1 ORDER BY mcp_position,position")?;
    for row in stmt.query_map([&key], |r| Ok((r.get::<_, usize>(0)?, r.get::<_, String>(1)?)))? {
        let (pos, arg) = row?;
        if let Some(&i) = idx.get(&pos) { local[i].command.push(arg); }
    }
    let mut stmt = db.prepare("SELECT mcp_position,excluded,runner_id FROM task_mcp_runners WHERE ticket_id=$1 ORDER BY mcp_position,excluded,position")?;
    for row in stmt.query_map([&key], |r| Ok((r.get::<_, usize>(0)?, r.get::<_, bool>(1)?, id::<RunnerId>(r, "runner_id")?)))? {
        let (pos, excluded, runner) = row?;
        if let Some(&i) = idx.get(&pos) {
            if excluded { local[i].excluded_runners.push(runner); } else { local[i].runners.push(runner); }
        }
    }
    let mut stmt = db.prepare("SELECT mcp_id,name,revision::text AS revision FROM task_remote_mcps WHERE ticket_id=$1 ORDER BY position")?;
    let remote = stmt.query_map([&key], |r| {
        Ok(RemoteMcpRef { id: r.get(0)?, name: r.get(1)?, revision: Revision(num(r, "revision")?) })
    })?.collect::<pg::Result<Vec<_>>>()?;
    let mut stmt = db.prepare("SELECT mcp_id FROM task_optional_mcps WHERE ticket_id=$1 ORDER BY position")?;
    let optional = stmt.query_map([&key], |r| r.get(0))?.collect::<pg::Result<Vec<_>>>()?;
    Ok(Some((McpProfile { local, remote }, optional)))
}

pub(super) fn save_task_mcps(tx: &Transaction<'_>, ticket_id: TicketId, profile: &McpProfile, optional: &[String]) -> Result<()> {
    let key = ticket_id.to_string();
    tx.execute("INSERT INTO task_local_mcps(ticket_id) VALUES($1) ON CONFLICT DO NOTHING", [&key])?;
    for table in ["task_mcp_entries", "task_remote_mcps", "task_optional_mcps"] {
        tx.execute(&format!("DELETE FROM {table} WHERE ticket_id=$1"), [&key])?;
    }
    for (pos, e) in profile.local.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_mcp_entries(ticket_id,position,mcp_id,name,all_runners) VALUES($1,$2,$3,$4,$5)",
            params![key, pos, e.id, e.name, e.all_runners],
        )?;
        for (apos, arg) in e.command.iter().enumerate() {
            tx.execute(
                "INSERT INTO task_mcp_arguments(ticket_id,mcp_position,position,argument) VALUES($1,$2,$3,$4)",
                params![key, pos, apos, arg],
            )?;
        }
        for (excluded, runners) in [(false, &e.runners), (true, &e.excluded_runners)] {
            for (rpos, runner) in runners.iter().enumerate() {
                tx.execute(
                    "INSERT INTO task_mcp_runners(ticket_id,mcp_position,excluded,position,runner_id) VALUES($1,$2,$3,$4,$5)",
                    params![key, pos, excluded, rpos, runner.to_string()],
                )?;
            }
        }
    }
    for (pos, r) in profile.remote.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_remote_mcps(ticket_id,position,mcp_id,name,revision) VALUES($1,$2,$3,$4,$5)",
            params![key, pos, r.id, r.name, r.revision.0],
        )?;
    }
    for (pos, mcp_id) in optional.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_optional_mcps(ticket_id,position,mcp_id) VALUES($1,$2,$3)",
            params![key, pos, mcp_id],
        )?;
    }
    Ok(())
}

// ---- Remote MCPs ----
const REMOTE_MCP_COLS: &str = "id,revision::text AS revision,name,url,auth_kind,header_name,header_bearer,
    oauth_client_id,oauth_auth_url,oauth_token_url,oauth_redirect_uri,oauth_scope,has_key,sealed";

fn remote_mcp_row(row: &pg::Row) -> pg::Result<(RemoteMcp, Option<Vec<u8>>)> {
    let auth = match row.get::<_, String>("auth_kind")?.as_str() {
        "none" => RemoteMcpAuth::None,
        "header" => RemoteMcpAuth::Header {
            name: row.get("header_name")?,
            bearer: row.get("header_bearer")?,
        },
        "oauth" => RemoteMcpAuth::OAuth {
            client_id: row.get("oauth_client_id")?,
            authorization_url: row.get("oauth_auth_url")?,
            token_url: row.get("oauth_token_url")?,
            redirect_uri: row.get("oauth_redirect_uri")?,
            scope: row.get("oauth_scope")?,
        },
        _ => return Err(pg::Error::Conversion),
    };
    Ok((
        RemoteMcp {
            reference: RemoteMcpRef {
                id: row.get("id")?,
                name: row.get("name")?,
                revision: Revision(num(row, "revision")?),
            },
            url: row.get("url")?,
            auth,
            has_key: row.get("has_key")?,
        },
        row.get("sealed")?,
    ))
}

pub(super) fn active_remote_mcps(db: &Connection) -> Result<Vec<RemoteMcp>> {
    let mut stmt = db.prepare(&format!(
        "SELECT {REMOTE_MCP_COLS} FROM remote_mcps WHERE NOT deleted ORDER BY id NULLS FIRST"
    ))?;
    Ok(stmt.query_map([], |r| Ok(remote_mcp_row(r)?.0))?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn load_remote_mcp(db: &Connection, id: &str) -> Result<Option<(RemoteMcp, Option<Vec<u8>>)>> {
    Ok(db.query_row(
        &format!("SELECT {REMOTE_MCP_COLS} FROM remote_mcps WHERE id=$1 AND NOT deleted"),
        [id],
        remote_mcp_row,
    ).optional()?)
}

pub(super) fn remote_mcp_revision(db: &Connection, id: &str) -> Result<Option<u64>> {
    Ok(db.query_row(
        "SELECT revision::text AS revision FROM remote_mcps WHERE id=$1",
        [id],
        |r| num(r, "revision"),
    ).optional()?)
}

pub(super) fn save_remote_mcp_row(tx: &Transaction<'_>, meta: &RemoteMcp, sealed: Option<Vec<u8>>) -> Result<()> {
    let (kind, h_name, h_bearer, c_id, a_url, t_url, r_uri, scope) = match &meta.auth {
        RemoteMcpAuth::None => ("none", None, None, None, None, None, None, None),
        RemoteMcpAuth::Header { name, bearer } => ("header", Some(name.clone()), Some(*bearer), None, None, None, None, None),
        RemoteMcpAuth::OAuth { client_id, authorization_url, token_url, redirect_uri, scope } => (
            "oauth",
            None,
            None,
            Some(client_id.clone()),
            Some(authorization_url.clone()),
            Some(token_url.clone()),
            Some(redirect_uri.clone()),
            Some(scope.clone()),
        ),
    };
    tx.execute(
        "INSERT INTO remote_mcps(id,revision,deleted,name,url,auth_kind,header_name,header_bearer,
            oauth_client_id,oauth_auth_url,oauth_token_url,oauth_redirect_uri,oauth_scope,has_key,sealed)
         VALUES($1,$2,false,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         ON CONFLICT(id) DO UPDATE SET revision=EXCLUDED.revision,deleted=false,name=EXCLUDED.name,
            url=EXCLUDED.url,auth_kind=EXCLUDED.auth_kind,header_name=EXCLUDED.header_name,
            header_bearer=EXCLUDED.header_bearer,oauth_client_id=EXCLUDED.oauth_client_id,
            oauth_auth_url=EXCLUDED.oauth_auth_url,oauth_token_url=EXCLUDED.oauth_token_url,
            oauth_redirect_uri=EXCLUDED.oauth_redirect_uri,oauth_scope=EXCLUDED.oauth_scope,
            has_key=EXCLUDED.has_key,sealed=EXCLUDED.sealed",
        params![
            meta.reference.id,
            meta.reference.revision.0,
            meta.reference.name,
            meta.url,
            kind,
            h_name,
            h_bearer,
            c_id,
            a_url,
            t_url,
            r_uri,
            scope,
            meta.has_key,
            sealed,
        ],
    )?;
    Ok(())
}

pub(super) fn tombstone_remote_mcp(tx: &Transaction<'_>, id: &str, revision: Revision) -> Result<()> {
    tx.execute(
        "UPDATE remote_mcps SET revision=$2,deleted=true,name=NULL,url=NULL,auth_kind=NULL,
            header_name=NULL,header_bearer=NULL,oauth_client_id=NULL,oauth_auth_url=NULL,
            oauth_token_url=NULL,oauth_redirect_uri=NULL,oauth_scope=NULL,has_key=NULL,sealed=NULL
         WHERE id=$1",
        params![id, revision.0],
    )?;
    Ok(())
}

// ---- Migration ----
pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_catalogs.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;

    // Devices
    {
        let mut stmt = tx.prepare("SELECT id,revoked<>0,data FROM devices ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get::<_, String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, revoked, raw) in rows {
            let d: Device = serde_json::from_str(&raw)?;
            anyhow::ensure!(d.id.to_string() == id && d.revoked == revoked, "Device mismatch for {id}");
            tx.execute(
                "UPDATE devices SET name=$2,role=$3,runner_id=$4,created_ms=$5 WHERE id=$1",
                params![id, d.name, device_role_str(d.role), d.runner_id.map(|r| r.to_string()), d.created_unix_ms],
            )?;
        }
    }

    // Knowledge
    {
        let mut stmt = tx.prepare("SELECT id,data FROM knowledge ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, raw) in rows {
            let n: KnowledgeNote = serde_json::from_str(&raw)?;
            anyhow::ensure!(n.id.to_string() == id, "Knowledge ID mismatch for {id}");
            save_knowledge(tx, &n).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Notifications
    {
        let mut stmt = tx.prepare("SELECT id,data FROM notifications ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, raw) in rows {
            let n: Notification = serde_json::from_str(&raw)?;
            anyhow::ensure!(n.id == id, "Notification ID mismatch for {id}");
            tx.execute(
                "UPDATE notifications SET project_id=$2,command_id=$3,question_id=$4,ticket_id=$5,title=$6,kind=$7,created_ms=$8 WHERE id=$1",
                params![
                    id,
                    n.project_id.map(|v| v.to_string()),
                    n.command_id.map(|v| v.to_string()),
                    n.question_id.map(|v| v.to_string()),
                    n.ticket_id.map(|v| v.to_string()),
                    n.title,
                    n.kind,
                    n.created_unix_ms,
                ],
            )?;
        }
    }

    // Project releases
    {
        let mut stmt = tx.prepare("SELECT id,project_id,data FROM project_releases ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, project_id, raw) in rows {
            let r: Release = serde_json::from_str(&raw)?;
            anyhow::ensure!(r.id.to_string() == id && r.project.to_string() == project_id, "Release mismatch for {id}");
            tx.execute(
                "UPDATE project_releases SET runner_id=$2,status=$3,started_ms=$4,script=$5,checkout_commit=$6,checkout_dirty=$7 WHERE id=$1",
                params![id, r.runner.to_string(), release_status_str(r.status), r.started_unix_ms, r.script, r.checkout_commit, r.checkout_dirty],
            )?;
            write_release_attributes(tx, r.id, &r.attributes).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Factory model settings
    if let Some(raw) = tx.query_row("SELECT data FROM factory_model_settings WHERE id=1", [], |r| r.get::<_, String>(0)).optional()? {
        let s: FactoryModelSettings = serde_json::from_str(&raw)?;
        save_factory_models(tx, &s).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    }

    // Project model settings
    {
        let mut stmt = tx.prepare("SELECT project_id,data FROM project_model_settings ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project_id, raw) in rows {
            let s: ProjectModelSettings = serde_json::from_str(&raw)?;
            save_project_models(tx, &project_id, &s).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Task models
    {
        let mut stmt = tx.prepare("SELECT ticket_id,data FROM task_models ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (ticket_id, raw) in rows {
            let m: TaskModels = serde_json::from_str(&raw)?;
            let tid: TicketId = ticket_id.parse().map_err(|_| anyhow::anyhow!("Invalid ticket_id {ticket_id}"))?;
            save_task_models(tx, tid, &m).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Model OAuth completions
    {
        let mut stmt = tx.prepare("SELECT access_id,attempt_id,result FROM model_oauth_completions WHERE result IS NOT NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (access, attempt, raw) in rows {
            let val: serde_json::Value = serde_json::from_str(&raw)?;
            save_oauth_outcome(tx, &access, &attempt, &val).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Project skills
    {
        let mut stmt = tx.prepare("SELECT project_id,data FROM project_skills ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project_id, raw) in rows {
            let s: ProjectSkills = serde_json::from_str(&raw)?;
            let pid: ProjectId = project_id.parse().map_err(|_| anyhow::anyhow!("Invalid project_id"))?;
            save_project_skills(tx, pid, &s).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Task skills
    {
        let mut stmt = tx.prepare("SELECT ticket_id,data FROM task_skills ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (ticket_id, raw) in rows {
            let profile = if raw.starts_with('{') {
                serde_json::from_str::<super::skills::SkillProfile>(&raw)?
            } else {
                super::skills::SkillProfile { repo: serde_json::from_str(&raw)?, factory: Vec::new() }
            };
            let tid: TicketId = ticket_id.parse().map_err(|_| anyhow::anyhow!("Invalid ticket_id"))?;
            save_task_skills(tx, tid, &profile).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Factory skill versions
    {
        let mut stmt = tx.prepare("SELECT id,version,summary,files FROM factory_skill_versions ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, version, sum_raw, files_raw) in rows {
            let sum: FactorySkillSummary = serde_json::from_str(&sum_raw)?;
            let files: BTreeMap<String, String> = serde_json::from_str(&files_raw)?;
            anyhow::ensure!(sum.reference.id == id && sum.reference.version == version, "Factory skill mismatch");
            tx.execute("UPDATE factory_skill_versions SET name=$3,description=$4 WHERE id=$1 AND version=$2",
                params![id, version, sum.name, sum.description])?;
            for (pos, (path, content)) in files.iter().enumerate() {
                tx.execute(
                    "INSERT INTO factory_skill_files(skill_id,version,position,path,content_utf8) VALUES($1,$2,$3,$4,$5)",
                    params![id, version, pos, path, content.as_bytes()],
                )?;
            }
        }
    }

    // Local MCP catalog
    if let Some(raw) = tx.query_row("SELECT data FROM local_mcp_catalog WHERE id=1", [], |r| r.get::<_, String>(0)).optional()? {
        let mut val: serde_json::Value = serde_json::from_str(&raw)?;
        if let Some(entries) = val["entries"].as_array_mut() {
            for e in entries {
                if e.get("all_runners").is_none() {
                    e["all_runners"] = serde_json::json!(true);
                }
            }
        }
        let catalog: LocalMcpCatalog = serde_json::from_value(val)?;
        save_local_mcp_catalog(tx, &catalog).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    }

    // Project local MCPs
    {
        let mut stmt = tx.prepare("SELECT project_id,data FROM project_local_mcps ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (project_id, raw) in rows {
            let s: ProjectLocalMcps = serde_json::from_str(&raw)?;
            let pid: ProjectId = project_id.parse().map_err(|_| anyhow::anyhow!("Invalid project_id"))?;
            save_project_mcps(tx, pid, &s).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Task local MCPs
    {
        #[derive(serde::Deserialize)]
        struct LegacyTaskMcps {
            entries: Vec<LocalMcp>,
            #[serde(default)]
            remote: Vec<RemoteMcpRef>,
            optional: Vec<String>,
        }
        let mut stmt = tx.prepare("SELECT ticket_id,data FROM task_local_mcps ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (ticket_id, raw) in rows {
            let m: LegacyTaskMcps = serde_json::from_str(&raw)?;
            let tid: TicketId = ticket_id.parse().map_err(|_| anyhow::anyhow!("Invalid ticket_id"))?;
            save_task_mcps(tx, tid, &McpProfile { local: m.entries, remote: m.remote }, &m.optional)
                .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Remote MCPs
    {
        let mut stmt = tx.prepare("SELECT id,data,sealed FROM remote_mcps ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<Vec<u8>>>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, raw, sealed) in rows {
            let val: serde_json::Value = serde_json::from_str(&raw)?;
            if val.get("deleted") == Some(&serde_json::Value::Bool(true)) {
                let rev = val["revision"].as_u64().ok_or_else(|| anyhow::anyhow!("Missing revision on deleted remote_mcp {id}"))?;
                tombstone_remote_mcp(tx, &id, Revision(rev)).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            } else {
                let meta: RemoteMcp = serde_json::from_value(val)?;
                anyhow::ensure!(meta.reference.id == id, "RemoteMcp ID mismatch for {id}");
                save_remote_mcp_row(tx, &meta, sealed).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            }
        }
    }

    tx.execute_batch("
        ALTER TABLE devices DROP COLUMN data,
            ALTER COLUMN name SET NOT NULL, ALTER COLUMN role SET NOT NULL, ALTER COLUMN created_ms SET NOT NULL;
        ALTER TABLE knowledge DROP COLUMN data,
            ALTER COLUMN revision SET NOT NULL, ALTER COLUMN title SET NOT NULL,
            ALTER COLUMN content SET NOT NULL, ALTER COLUMN source SET NOT NULL, ALTER COLUMN created_ms SET NOT NULL;
        ALTER TABLE notifications DROP COLUMN data,
            ALTER COLUMN title SET NOT NULL, ALTER COLUMN kind SET NOT NULL, ALTER COLUMN created_ms SET NOT NULL;
        ALTER TABLE project_releases DROP COLUMN data,
            ALTER COLUMN runner_id SET NOT NULL, ALTER COLUMN status SET NOT NULL,
            ALTER COLUMN started_ms SET NOT NULL, ALTER COLUMN script SET NOT NULL;
        ALTER TABLE factory_model_settings DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE project_model_settings DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE task_models DROP COLUMN data;
        ALTER TABLE model_oauth_completions DROP COLUMN result;
        ALTER TABLE project_skills DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE task_skills DROP COLUMN data, ALTER COLUMN repo_selected SET NOT NULL;
        ALTER TABLE factory_skill_versions DROP COLUMN summary, DROP COLUMN files,
            ALTER COLUMN name SET NOT NULL, ALTER COLUMN description SET NOT NULL;
        ALTER TABLE local_mcp_catalog DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE project_local_mcps DROP COLUMN data, ALTER COLUMN revision SET NOT NULL;
        ALTER TABLE task_local_mcps DROP COLUMN data;
        ALTER TABLE remote_mcps DROP COLUMN data,
            ALTER COLUMN revision SET NOT NULL, ALTER COLUMN deleted SET NOT NULL,
            ADD CONSTRAINT remote_mcps_active_complete CHECK(
                deleted OR (name IS NOT NULL AND url IS NOT NULL AND auth_kind IS NOT NULL AND has_key IS NOT NULL));
    ")?;
    Ok(())
}
