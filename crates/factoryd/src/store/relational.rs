//! Relational record access. These routines bind individual values; they never
//! serialize a record into a database column or assemble JSON in SQL.
//!
//! The migration and all callers must switch together. Do not deploy a mixed
//! writer set: a legacy JSON writer cannot keep relational records consistent.
use super::*;
use base64::Engine;
use sha2::{Digest, Sha256};

/// Collect only explicitly released binary inputs, after checking every
/// relational input owner. This is not a historical/global blob sweep.
pub(super) fn collect_input_blobs(tx: &Transaction<'_>,digests: Vec<String>) -> Result<()> {
    if digests.is_empty() {return Ok(());}
    tx.execute("DELETE FROM input_blobs b WHERE b.digest=ANY($1::text[])
        AND NOT EXISTS(SELECT 1 FROM ticket_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM command_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM direct_pending_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM session_prompt_queue_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM question_answer_images a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM deferred_turn_attachments a WHERE a.blob_digest=b.digest)
        AND NOT EXISTS(SELECT 1 FROM projects p WHERE p.logo_digest=b.digest)",[digests])?;
    Ok(())
}

/// One-time migration only. Runtime readers never inspect a serialized record.
/// Unknown fields abort the enclosing transaction instead of disappearing
/// through serde's forward-compatible defaults.
fn legacy_project(raw: &str) -> anyhow::Result<Project> {
    fn fields(value: &serde_json::Value, allowed: &[&str]) -> anyhow::Result<()> {
        let object = value
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Expected a legacy project object"))?;
        anyhow::ensure!(
            object.keys().all(|key| allowed.contains(&key.as_str())),
            "Legacy project contains unmodeled fields; add typed columns before migrating"
        );
        Ok(())
    }
    let value: serde_json::Value = serde_json::from_str(raw)?;
    fields(
        &value,
        &[
            "id",
            "revision",
            "key",
            "name",
            "repository",
            "base_branch",
            "created_unix_ms",
            "deleted",
            "paused",
            "max_sessions",
            "runner_mapping",
            "runner_bindings",
            "mirrors",
            "setup",
            "profile",
            "logo",
        ],
    )?;
    for (name, allowed) in [
        (
            "runner_bindings",
            &["repository_path", "service_registration"][..],
        ),
        ("mirrors", &["path"][..]),
    ] {
        if let Some(map) = value.get(name) {
            for entry in map
                .as_object()
                .ok_or_else(|| anyhow::anyhow!("Invalid project relationship"))?
                .values()
            {
                fields(entry, allowed)?;
            }
        }
    }
    if let Some(logo) = value.get("logo").filter(|v| !v.is_null()) {
        fields(logo, &["png_base64"])?;
    }
    if let Some(setup) = value.get("setup").filter(|v| !v.is_null()) {
        fields(
            setup,
            &[
                "repository_source",
                "runner_id",
                "repository_path",
                "service_registration",
                "harness",
            ],
        )?;
    }
    // ExecutionProfile and ContextPlanning already deny unknown fields.
    Ok(serde_json::from_value(value)?)
}

pub(super) fn migrate_projects(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/relational_binary.sql"))?;
    tx.execute_batch(include_str!("../../postgres/071_relational_projects.sql"))?;
    tx.execute_batch(include_str!("../../postgres/074_project_harness.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after = 0_u64;
    loop {
        let mut statement = tx
            .prepare("SELECT rowid,id,data FROM projects WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows = statement
            .query_map([after], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {
            break;
        }
        for (rowid, key, raw) in rows {
            let project = legacy_project(&raw).map_err(|error| {
                anyhow::anyhow!("Project migration blocked at row {rowid}: {error}")
            })?;
            anyhow::ensure!(
                project.id.to_string() == key,
                "Project migration blocked: record identity mismatch at row {rowid}"
            );
            save_project(tx, &project).map_err(|error| {
                anyhow::anyhow!("Project migration blocked at row {rowid}: {error:?}")
            })?;
            let restored = query_projects(tx, "WHERE p.id=$1", [key]).map_err(|error| {
                anyhow::anyhow!("Project migration readback failed at row {rowid}: {error:?}")
            })?;
            anyhow::ensure!(
                restored == vec![project],
                "Project migration blocked: relational round-trip differs at row {rowid}"
            );
            after = rowid;
        }
    }
    refresh_legacy_project_views(tx)?;
    tx.execute_batch("ALTER TABLE projects
        ALTER COLUMN revision SET NOT NULL,ALTER COLUMN key SET NOT NULL,
        ALTER COLUMN name SET NOT NULL,ALTER COLUMN repository SET NOT NULL,
        ALTER COLUMN base_branch SET NOT NULL,ALTER COLUMN created_ms SET NOT NULL,
        ALTER COLUMN deleted SET NOT NULL,ALTER COLUMN paused SET NOT NULL,
        ALTER COLUMN max_sessions SET NOT NULL,ALTER COLUMN profile_toolchain SET NOT NULL,
        ALTER COLUMN profile_start_command SET NOT NULL,ALTER COLUMN profile_test_command SET NOT NULL,
        ALTER COLUMN profile_provider_id SET NOT NULL,ALTER COLUMN profile_model_id SET NOT NULL,
        DROP COLUMN data;
        CREATE UNIQUE INDEX projects_ticket_key ON projects(key) WHERE key<>''")?;
    Ok(())
}

/// Crash leftovers can retain the old instance-local view even after a Factory
/// process is stopped. Refresh only those existing, strictly identified views;
/// never CASCADE into user objects, drop schemas, or add parallel read views.
fn factory_project_view(schema: &str, name: &str, default_grants: bool) -> bool {
    default_grants
        && name == "active_projects"
        && schema.strip_prefix("factory_runtime_").is_some_and(|tail| {
            let parts = tail.split('_').collect::<Vec<_>>();
            parts.len() == 3
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        })
}

fn refresh_legacy_project_views(tx: &Transaction<'_>) -> anyhow::Result<()> {
    let mut statement = tx.prepare(
        "SELECT DISTINCT n.nspname,c.relname,c.relacl IS NULL
        FROM pg_depend d
        JOIN pg_attribute a ON a.attrelid=d.refobjid AND a.attnum=d.refobjsubid
        JOIN pg_rewrite r ON r.oid=d.objid
        JOIN pg_class c ON c.oid=r.ev_class JOIN pg_namespace n ON n.oid=c.relnamespace
        WHERE d.classid='pg_rewrite'::regclass AND d.refclassid='pg_class'::regclass
            AND d.refobjid='projects'::regclass AND a.attname='data' AND c.relkind IN ('v','m')",
    )?;
    let views = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    for (schema, name, default_grants) in views {
        anyhow::ensure!(factory_project_view(&schema,&name,default_grants),
            "Project migration blocked by a custom dependent view: {schema}.{name}; adapt this view and its grants explicitly before removing projects.data");
        // Identifiers have just been restricted to the Factory-owned numeric
        // runtime naming convention; no arbitrary identifier is interpolated.
        tx.execute_batch(&format!(
            "DROP VIEW \"{schema}\".\"active_projects\";
            CREATE VIEW \"{schema}\".\"active_projects\" AS
            SELECT id,rowid,revision,key,name,repository,base_branch,created_ms,deleted,
                paused,max_sessions,mapping_kind,mapping_runner FROM projects WHERE NOT deleted"
        ))?;
    }
    Ok(())
}

const TICKET_COLUMNS: &str = "id,project_id,revision,key,draft,status,title,
    intent_title,intent_title_requested_ms,prompt,description,acceptance_criteria,
    priority,execution_command,requested_session,session_prompt_request,routing_note,
    created_ms,updated_ms,state_changed_ms,requested_runner";

fn legacy_ticket(raw: &str) -> anyhow::Result<Ticket> {
    let mut value: serde_json::Value = serde_json::from_str(raw)?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Expected a legacy intent object"))?;
    let allowed = [
        "id",
        "project_id",
        "revision",
        "key",
        "draft",
        "status",
        "title",
        "intent_title",
        "intent_title_requested_unix_ms",
        "prompt",
        "description",
        "acceptance_criteria",
        "priority",
        "execution_command",
        "requested_session",
        "session_prompt_request",
        "routing_note",
        "created_unix_ms",
        "updated_unix_ms",
        "state_changed_unix_ms",
        "depends_on",
        "images",
        "files",
    ];
    anyhow::ensure!(
        object.keys().all(|key| allowed.contains(&key.as_str())),
        "Legacy intent contains unmodeled fields; add typed columns before migrating"
    );
    for kind in ["images", "files"] {
        if let Some(inputs) = value.get(kind) {
            for input in inputs
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("Invalid ordered intent inputs"))?
            {
                let fields = input
                    .as_object()
                    .ok_or_else(|| anyhow::anyhow!("Invalid intent input"))?;
                anyhow::ensure!(
                    fields
                        .keys()
                        .all(|key| ["name", "mime", "data"].contains(&key.as_str())),
                    "Legacy intent input contains unmodeled fields; preserve them before migrating"
                );
            }
        }
    }
    // Migration input only: removed states are never admitted by runtime parsers.
    if value["status"].as_str() == Some("blocked") {
        value["status"] = serde_json::json!(TicketState::RecoveryQueued);
    }
    Ok(serde_json::from_value(value)?)
}

/// This migration is deliberately not registered while legacy intent readers
/// and writers still exist. Preparing a parallel projection is not a rollout.
pub(super) fn migrate_tickets(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_tickets.sql"))?;
    tx.execute_batch(include_str!("../../postgres/095_intent_runner_ticket.sql"))?;
    tx.execute_batch("ALTER TABLE tickets ADD COLUMN IF NOT EXISTS state_changed_ms bigint NOT NULL DEFAULT 0 CHECK(state_changed_ms>=0)")?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after = 0_u64;
    loop {
        let mut statement = tx.prepare(
            "SELECT rowid,id,project_id,revision,data FROM tickets
            WHERE rowid>$1 ORDER BY rowid LIMIT 32",
        )?;
        let rows = statement
            .query_map([after], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, u64>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {
            break;
        }
        for (rowid, key, project, revision, raw) in rows {
            let mut ticket = legacy_ticket(&raw).map_err(|error| {
                anyhow::anyhow!("Intent migration blocked at row {rowid}: {error}")
            })?;
            anyhow::ensure!(
                ticket.id.to_string() == key
                    && ticket.project_id.to_string() == project
                    && ticket.revision.0 == revision,
                "Intent migration blocked: identity or revision mismatch at row {rowid}"
            );
            // This is the one-time pre-canonical conversion: retain the old
            // draft flag until schema86 classifies its single business state.
            upsert_ticket_header(tx, &mut ticket).and_then(|()|
                replace_ticket_dependencies(tx,&ticket)).and_then(|()|
                replace_ticket_attachments(tx,&ticket)).map_err(|error| {
                anyhow::anyhow!("Intent migration blocked at row {rowid}: {error:?}")
            })?;
            let restored = load_ticket(tx, ticket.id).map_err(|error| {
                anyhow::anyhow!("Intent migration readback failed at row {rowid}: {error:?}")
            })?;
            anyhow::ensure!(
                restored == ticket,
                "Intent migration blocked: relational round-trip differs at row {rowid}"
            );
            after = rowid;
        }
    }
    let archive: bool = tx.query_row(
        "SELECT to_regclass('archived_intents') IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    if archive {
        tx.execute_batch(include_str!("../../postgres/071_ticket_archive.sql"))?;
    }
    tx.execute_batch("ALTER TABLE tickets
        ALTER COLUMN key SET NOT NULL,ALTER COLUMN draft SET NOT NULL,ALTER COLUMN status SET NOT NULL,
        ALTER COLUMN title SET NOT NULL,ALTER COLUMN description SET NOT NULL,
        ALTER COLUMN acceptance_criteria SET NOT NULL,ALTER COLUMN priority SET NOT NULL,
        ALTER COLUMN routing_note SET NOT NULL,ALTER COLUMN created_ms SET NOT NULL,ALTER COLUMN updated_ms SET NOT NULL,
        DROP COLUMN IF EXISTS archive_metadata,DROP COLUMN IF EXISTS desktop_metadata,
        DROP COLUMN IF EXISTS input_hashes,DROP COLUMN data;
        CREATE UNIQUE INDEX tickets_human_key ON tickets(key) WHERE key<>''")?;
    Ok(())
}

fn id<T: std::str::FromStr>(raw: String) -> Result<T> {
    raw.parse().map_err(|_| StoreError::Internal)
}

fn ticket_status(status: TicketState) -> &'static str {
    status.code()
}

pub(super) fn read_status(raw: &str) -> Result<TicketState> {
    TicketState::parse(raw).ok_or(StoreError::Internal)
}

fn ticket_row(row: &pg::Row) -> pg::Result<Ticket> {
    let parse = |raw: String| raw.parse().map_err(|_| pg::Error::Conversion);
    Ok(Ticket {
        state_changed_unix_ms: row.get("state_changed_ms")?,
        id: parse(row.get("id")?)?,
        project_id: row
            .get::<_, String>("project_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        revision: Revision(row.get("revision")?),
        key: row.get("key")?,
        draft: row.get("draft")?,
        status: read_status(&row.get::<_, String>("status")?).map_err(|_| pg::Error::Conversion)?,
        title: row.get("title")?,
        intent_title: row.get("intent_title")?,
        intent_title_requested_unix_ms: row.get("intent_title_requested_ms")?,
        prompt: row.get("prompt")?,
        description: row.get("description")?,
        acceptance_criteria: row.get("acceptance_criteria")?,
        priority: row.get("priority")?,
        execution_command: row
            .get::<_, Option<String>>("execution_command")?
            .map(|v| v.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        requested_runner: row.get::<_, Option<String>>("requested_runner")?
            .map(|v| v.parse().map_err(|_| pg::Error::Conversion)).transpose()?,
        requested_session: row
            .get::<_, Option<String>>("requested_session")?
            .map(|v| v.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        session_prompt_request: row
            .get::<_, Option<String>>("session_prompt_request")?
            .map(|v| v.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        routing_note: row.get("routing_note")?,
        created_unix_ms: row.get("created_ms")?,
        updated_unix_ms: row.get("updated_ms")?,
        depends_on: vec![],
        images: vec![],
        files: vec![],
    })
}

/// Full input is loaded only for a selected detail or an actual execution.
/// Lists use their own explicit columns and never join attachment contents.
pub(super) fn load_visible_ticket(db: &Connection, ticket: TicketId) -> Result<Ticket> {
    let visible: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM tickets t WHERE t.id=$1
        AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id))",
        [ticket.to_string()],
        |row| row.get(0),
    )?;
    if !visible {
        return Err(StoreError::NotFound);
    }
    load_ticket(db, ticket)
}

pub(super) fn load_ticket(db: &Connection, ticket: TicketId) -> Result<Ticket> {
    tickets_for_ids(db,&[ticket])?.pop().ok_or(StoreError::NotFound)
}

/// Full records for a caller-selected execution/detail set, never for a normal
/// REST list. All relationships are fetched set-wise, not one query per ticket.
pub(super) fn tickets_for_ids(db: &Connection, ids: &[TicketId]) -> Result<Vec<Ticket>> {
    let requested=ids.to_vec();
    let ids=ids.iter().copied().collect::<std::collections::BTreeSet<_>>();
    if ids.is_empty() {return Ok(Vec::new());}
    let values=params![ids.iter().map(ToString::to_string).collect::<Vec<_>>()];
    let columns=TICKET_COLUMNS.split(',').map(|c|format!("t.{}",c.trim())).collect::<Vec<_>>().join(",");
    let mut statement=db.prepare(&format!("SELECT {columns} FROM tickets t
        WHERE t.id=ANY($1::text[]) ORDER BY t.rowid,t.id"))?;
    let mut tickets=statement.query_map(values.clone(),ticket_row)?.collect::<pg::Result<Vec<_>>>()?;
    let positions=tickets.iter().enumerate().map(|(i,t)|(t.id.to_string(),i))
        .collect::<std::collections::BTreeMap<_,_>>();
    let mut statement=db.prepare("SELECT ticket_id,dependency_id FROM ticket_dependencies
        WHERE ticket_id=ANY($1::text[]) ORDER BY ticket_id,position")?;
    for row in statement.query_map(values.clone(),|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))? {
        let (ticket,dependency)=row?;
        tickets[*positions.get(&ticket).ok_or(StoreError::Internal)?].depends_on.push(id(dependency)?);
    }
    let mut statement=db.prepare("SELECT a.ticket_id,a.kind,a.name,a.mime,b.content
        FROM ticket_attachments a JOIN input_blobs b ON b.digest=a.blob_digest
        WHERE a.ticket_id=ANY($1::text[]) ORDER BY a.ticket_id,a.kind,a.position")?;
    for row in statement.query_map(values, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Vec<u8>>(4)?,
        ))
    })? {
        let (ticket,kind, name, mime, bytes) = row?;
        let value=&mut tickets[*positions.get(&ticket).ok_or(StoreError::Internal)?];
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        match kind.as_str() {
            "image" => value.images.push(PromptImage { name, mime, data }),
            "file" => value.files.push(PromptFile { name, mime, data }),
            _ => return Err(StoreError::Internal),
        }
    }
    ordered_tickets(tickets,&requested)
}

/// Ticket records with ordered attachment metadata (`name`, `mime`, `data=""`)
/// without detoasting or decoding binary `input_blobs` content.
pub(super) fn tickets_without_blobs(db: &Connection, ids: &[TicketId]) -> Result<Vec<Ticket>> {
    let requested = ids.to_vec();
    let ids = ids.iter().copied().collect::<std::collections::BTreeSet<_>>();
    if ids.is_empty() { return Ok(Vec::new()); }
    let values = params![ids.iter().map(ToString::to_string).collect::<Vec<_>>()];
    let columns = TICKET_COLUMNS.split(',').map(|c| format!("t.{}", c.trim())).collect::<Vec<_>>().join(",");
    let mut statement = db.prepare(&format!("SELECT {columns} FROM tickets t
        WHERE t.id=ANY($1::text[]) ORDER BY t.rowid,t.id"))?;
    let mut tickets = statement.query_map(values.clone(), ticket_row)?.collect::<pg::Result<Vec<_>>>()?;
    let positions = tickets.iter().enumerate().map(|(i, t)| (t.id.to_string(), i))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut statement = db.prepare("SELECT ticket_id,dependency_id FROM ticket_dependencies
        WHERE ticket_id=ANY($1::text[]) ORDER BY ticket_id,position")?;
    for row in statement.query_map(values.clone(), |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (ticket, dependency) = row?;
        tickets[*positions.get(&ticket).ok_or(StoreError::Internal)?].depends_on.push(id(dependency)?);
    }
    let mut statement = db.prepare("SELECT a.ticket_id,a.kind,a.name,a.mime
        FROM ticket_attachments a WHERE a.ticket_id=ANY($1::text[])
        ORDER BY a.ticket_id,a.kind,a.position")?;
    for row in statement.query_map(values, |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
    })? {
        let (ticket, kind, name, mime) = row?;
        let value = &mut tickets[*positions.get(&ticket).ok_or(StoreError::Internal)?];
        match kind.as_str() {
            "image" => value.images.push(PromptImage { name, mime, data: String::new() }),
            "file" => value.files.push(PromptFile { name, mime, data: String::new() }),
            _ => return Err(StoreError::Internal),
        }
    }
    ordered_tickets(tickets, &requested)
}

pub(super) fn select_tickets_without_blobs(db: &Connection, sql: &str, values: impl pg::Params) -> Result<Vec<Ticket>> {
    let mut statement = db.prepare(sql)?;
    let ids = statement.query_map(values, |row| row.get::<_, String>(0))?
        .map(|raw| id(raw?)).collect::<Result<Vec<TicketId>>>()?;
    tickets_without_blobs(db, &ids)
}

fn ordered_tickets(tickets: Vec<Ticket>,requested: &[TicketId]) -> Result<Vec<Ticket>> {
    let tickets=tickets.into_iter().map(|ticket|(ticket.id,ticket)).collect::<std::collections::BTreeMap<_,_>>();
    requested.iter().map(|id|tickets.get(id).cloned().ok_or(StoreError::NotFound)).collect()
}

/// The ID query owns filtering, ordering and any required page limit. Preserve
/// its order (including duplicate associations), while batching record reads.
pub(super) fn select_tickets(db: &Connection,sql: &str,values: impl pg::Params) -> Result<Vec<Ticket>> {
    let mut statement=db.prepare(sql)?;
    let ids=statement.query_map(values,|row|row.get::<_,String>(0))?
        .map(|raw|id(raw?)).collect::<Result<Vec<TicketId>>>()?;
    tickets_for_ids(db,&ids)
}

/// Restrict an already-owned, ordered execution set with a static SQL
/// predicate. Neither file bytes nor unrelated intents participate in filtering.
pub(super) fn related_tickets(db: &Connection,ids: &[TicketId],predicate: &str,mut values: Vec<pg::Value>) -> Result<Vec<Ticket>> {
    if ids.is_empty() {return Ok(Vec::new());}
    let slot=values.len()+1;
    values.push(pg::ToValue::to_value(&ids.iter().map(ToString::to_string).collect::<Vec<_>>()));
    select_tickets(db,&format!("SELECT t.id FROM unnest(${slot}::text[]) WITH ORDINALITY AS wanted(id,ordinal)
        JOIN tickets t ON t.id=wanted.id WHERE {predicate} ORDER BY wanted.ordinal"),values)
}

/// One transaction owns the record and all its ordered relationships.
pub(super) fn save_ticket(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    save_ticket_header(tx, ticket)?;
    replace_ticket_dependencies(tx, ticket)?;
    replace_ticket_attachments(tx, ticket)?;
    Ok(())
}

/// State/title/routing updates must never replace deferred or unloaded inputs.
pub(super) fn save_ticket_header(tx: &Transaction<'_>, ticket: &mut Ticket) -> Result<()> {
    ticket.draft=ticket.status==TicketState::Draft;
    upsert_ticket_header(tx,ticket)
}

fn upsert_ticket_header(tx:&Transaction<'_>,ticket:&mut Ticket)->Result<()> {
    ticket.state_changed_unix_ms=tx.query_row("INSERT INTO tickets(id,project_id,revision,key,draft,status,title,
        intent_title,intent_title_requested_ms,prompt,description,acceptance_criteria,
         priority,execution_command,requested_session,session_prompt_request,routing_note,created_ms,updated_ms,requested_runner,state_changed_ms)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)
        ON CONFLICT(id) DO UPDATE SET project_id=EXCLUDED.project_id,revision=EXCLUDED.revision,
            key=EXCLUDED.key,draft=EXCLUDED.draft,status=EXCLUDED.status,title=EXCLUDED.title,
            intent_title=EXCLUDED.intent_title,intent_title_requested_ms=EXCLUDED.intent_title_requested_ms,
            prompt=EXCLUDED.prompt,description=EXCLUDED.description,
            acceptance_criteria=EXCLUDED.acceptance_criteria,priority=EXCLUDED.priority,
            execution_command=EXCLUDED.execution_command,requested_session=EXCLUDED.requested_session,
            session_prompt_request=EXCLUDED.session_prompt_request,routing_note=EXCLUDED.routing_note,
             created_ms=EXCLUDED.created_ms,updated_ms=EXCLUDED.updated_ms,requested_runner=EXCLUDED.requested_runner,
            state_changed_ms=CASE WHEN tickets.status IS DISTINCT FROM EXCLUDED.status
                THEN EXCLUDED.updated_ms ELSE tickets.state_changed_ms END RETURNING state_changed_ms",
        ticket_header_values(ticket),|r|r.get(0))?;
    Ok(())
}

fn ticket_header_values(ticket: &Ticket) -> Vec<pg::Value> {
    params![
        ticket.id.to_string(),
        ticket.project_id.to_string(),
        ticket.revision.0,
        ticket.key,
        ticket.draft,
        ticket_status(ticket.status),
        ticket.title,
        ticket.intent_title,
        ticket.intent_title_requested_unix_ms,
        ticket.prompt,
        ticket.description,
        ticket.acceptance_criteria,
        ticket.priority,
        ticket.execution_command.map(|v| v.to_string()),
        ticket.requested_session.map(|v| v.to_string()),
        ticket.session_prompt_request.map(|v| v.to_string()),
        ticket.routing_note,
        ticket.created_unix_ms,
        ticket.updated_unix_ms,
        ticket.requested_runner.map(|v| v.to_string()),
        ticket.state_changed_unix_ms
    ]
}

/// Keep optimistic revision fencing in the SQL write, not just in the caller's
/// earlier read. This deliberately does not touch dependency or input rows.
pub(super) fn update_ticket_header(
    tx: &Transaction<'_>,
    ticket: &mut Ticket,
    expected: Revision,
) -> Result<usize> {
    ticket.draft=ticket.status==TicketState::Draft;
    let mut values = ticket_header_values(ticket);
    values.pop(); // state time is derived atomically, never client-supplied
    values.push(pg::ToValue::to_value(&expected.0));
    let updated=tx.query_row("UPDATE tickets SET project_id=$2,revision=$3,key=$4,draft=$5,status=$6,title=$7,
        intent_title=$8,intent_title_requested_ms=$9,prompt=$10,description=$11,acceptance_criteria=$12,
        priority=$13,execution_command=$14,requested_session=$15,session_prompt_request=$16,routing_note=$17,
         created_ms=$18,updated_ms=$19,requested_runner=$20,state_changed_ms=CASE WHEN status IS DISTINCT FROM $6
            THEN $19 ELSE state_changed_ms END
         WHERE id=$1 AND revision=$21 RETURNING state_changed_ms",values,|r|r.get::<_,u64>(0)).optional()?;
    if let Some(changed)=updated {
        ticket.state_changed_unix_ms=changed;
        Ok(1)
    } else {Ok(0)}
}

pub(super) fn replace_ticket_dependencies(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    tx.execute(
        "DELETE FROM ticket_dependencies WHERE ticket_id=$1",
        [ticket.id.to_string()],
    )?;
    for (position, dependency) in ticket.depends_on.iter().enumerate() {
        tx.execute(
            "INSERT INTO ticket_dependencies(ticket_id,position,dependency_id) VALUES($1,$2,$3)",
            params![ticket.id.to_string(), position, dependency.to_string()],
        )?;
    }
    Ok(())
}

fn replace_ticket_attachments(tx: &Transaction<'_>, ticket: &Ticket) -> Result<()> {
    tx.execute(
        "DELETE FROM ticket_attachments WHERE ticket_id=$1",
        [ticket.id.to_string()],
    )?;
    for (position, image) in ticket.images.iter().enumerate() {
        save_attachment(
            tx,
            ticket.id,
            "image",
            position,
            &image.name,
            &image.mime,
            &image.data,
        )?;
    }
    for (position, file) in ticket.files.iter().enumerate() {
        save_attachment(
            tx, ticket.id, "file", position, &file.name, &file.mime, &file.data,
        )?;
    }
    Ok(())
}

fn save_attachment(
    tx: &Transaction<'_>,
    ticket: TicketId,
    kind: &str,
    position: usize,
    name: &str,
    mime: &str,
    data: &str,
) -> Result<()> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| StoreError::Invalid("Invalid attachment encoding"))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let encoded_sha256=format!("{:x}",Sha256::digest(data.as_bytes()));
    tx.execute(
        "INSERT INTO input_blobs(digest,content) VALUES($1,$2) ON CONFLICT(digest) DO NOTHING",
        params![digest, bytes],
    )?;
    tx.execute(
        "INSERT INTO ticket_attachments(ticket_id,kind,position,name,mime,blob_digest,encoded_sha256)
        VALUES($1,$2,$3,$4,$5,$6,$7)",
        params![ticket.to_string(), kind, position, name, mime, digest,encoded_sha256],
    )?;
    Ok(())
}

fn tokenizer(value: ContextTokenizer) -> &'static str {
    match value {
        ContextTokenizer::Cl100kBase => "cl100k_base",
        ContextTokenizer::O200kBase => "o200k_base",
        ContextTokenizer::P50kBase => "p50k_base",
    }
}
fn read_tokenizer(value: &str) -> Result<ContextTokenizer> {
    match value {
        "cl100k_base" => Ok(ContextTokenizer::Cl100kBase),
        "o200k_base" => Ok(ContextTokenizer::O200kBase),
        "p50k_base" => Ok(ContextTokenizer::P50kBase),
        _ => Err(StoreError::Internal),
    }
}

pub(super) fn save_project(tx: &Transaction<'_>, project: &Project) -> Result<()> {
    // Unknown native config must not be hidden in a generic value/blob table.
    // Existing unsupported values must stop migration before changing sources.
    let harness=super::harness_storage::parse(project.setup.as_ref().and_then(|s|s.harness.as_ref()))?;
    let harness_enabled=harness.is_some();
    let logo = project
        .logo
        .as_ref()
        .map(|logo| logo.png_bytes().map_err(StoreError::Invalid))
        .transpose()?;
    let logo_digest = logo
        .as_ref()
        .map(|bytes| format!("{:x}", Sha256::digest(bytes)));
    if let (Some(digest), Some(bytes)) = (&logo_digest, &logo) {
        tx.execute(
            "INSERT INTO input_blobs(digest,content) VALUES($1,$2) ON CONFLICT(digest) DO NOTHING",
            params![digest, bytes],
        )?;
    }
    // Historical migrations must round-trip the original record before schema
    // 129 retires this field. Current schemas only permit Automatic.
    let (mapping_kind, mapping_runner) = match project.runner_mapping {
        None => (None, None),
        Some(ProjectRunnerMapping::Automatic) => (Some("automatic"), None),
        Some(ProjectRunnerMapping::Runner(runner)) => (Some("runner"), Some(runner.to_string())),
    };
    tx.execute("INSERT INTO projects(id,revision,key,name,repository,base_branch,created_ms,deleted,
        paused,max_sessions,mapping_kind,mapping_runner,logo_digest,profile_toolchain,
        profile_start_command,profile_test_command,profile_provider_id,profile_model_id,
        context_tokenizer,context_knowledge_tokens)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)
        ON CONFLICT(id) DO UPDATE SET revision=EXCLUDED.revision,key=EXCLUDED.key,name=EXCLUDED.name,
            repository=EXCLUDED.repository,base_branch=EXCLUDED.base_branch,created_ms=EXCLUDED.created_ms,
            deleted=EXCLUDED.deleted,paused=EXCLUDED.paused,max_sessions=EXCLUDED.max_sessions,
            mapping_kind=EXCLUDED.mapping_kind,mapping_runner=EXCLUDED.mapping_runner,logo_digest=EXCLUDED.logo_digest,
            profile_toolchain=EXCLUDED.profile_toolchain,profile_start_command=EXCLUDED.profile_start_command,
            profile_test_command=EXCLUDED.profile_test_command,profile_provider_id=EXCLUDED.profile_provider_id,
            profile_model_id=EXCLUDED.profile_model_id,context_tokenizer=EXCLUDED.context_tokenizer,
            context_knowledge_tokens=EXCLUDED.context_knowledge_tokens",
        params![project.id.to_string(),project.revision.0,project.key,project.name,project.repository,
            project.base_branch,project.created_unix_ms,project.deleted,project.paused,project.max_sessions,
            mapping_kind,mapping_runner,logo_digest,project.profile.toolchain,project.profile.start_command,
            project.profile.test_command,project.profile.provider_id,project.profile.model_id,
            project.profile.context_planning.as_ref().map(|c|tokenizer(c.tokenizer)),
            project.profile.context_planning.as_ref().map(|c|c.knowledge_tokens)])?;
    tx.execute(
        "DELETE FROM project_runner_bindings WHERE project_id=$1",
        [project.id.to_string()],
    )?;
    for (runner, location) in &project.runner_bindings {
        tx.execute("INSERT INTO project_runner_bindings(project_id,runner_id,repository_path,service_registration)
            VALUES($1,$2,$3,$4)",params![project.id.to_string(),runner.to_string(),
            location.repository_path,location.service_registration])?;
    }
    tx.execute(
        "DELETE FROM project_mirrors WHERE project_id=$1",
        [project.id.to_string()],
    )?;
    for (runner, mirror) in &project.mirrors {
        tx.execute(
            "INSERT INTO project_mirrors(project_id,runner_id,path) VALUES($1,$2,$3)",
            params![project.id.to_string(), runner.to_string(), mirror.path],
        )?;
    }
    tx.execute(
        "DELETE FROM project_setups WHERE project_id=$1",
        [project.id.to_string()],
    )?;
    if let Some(setup) = &project.setup {
        tx.execute(
            "INSERT INTO project_setups(project_id,runner_id,repository_source,repository_path,
            service_registration,harness_enabled) VALUES($1,$2,$3,$4,$5,$6)",
            params![
                project.id.to_string(),
                setup.runner_id.to_string(),
                setup.repository_source,
                setup.repository_path,
                setup.service_registration,
                harness_enabled
            ],
        )?;
        super::harness_storage::save(tx,super::harness_storage::Owner::Project,
            &project.id.to_string(),harness.as_ref())?;
    }
    Ok(())
}

pub(super) fn load_project(db: &Connection, project: ProjectId) -> Result<Project> {
    query_projects(db, "WHERE NOT p.deleted AND p.id=$1", [project.to_string()])?
        .pop()
        .ok_or(StoreError::NotFound)
}

/// The caller supplies only static SQL structure and bound values. Fetch all
/// relationships for exactly the selected projects, not one query per record.
pub(super) fn query_projects(
    db: &Connection,
    suffix: &str,
    values: impl pg::Params,
) -> Result<Vec<Project>> {
    let columns="p.id,p.revision,p.key,p.name,p.repository,p.base_branch,p.created_ms,p.deleted,p.paused,
        p.max_sessions,p.mapping_kind,p.mapping_runner,p.profile_toolchain,p.profile_start_command,p.profile_test_command,
        p.profile_provider_id,p.profile_model_id,p.context_tokenizer,p.context_knowledge_tokens,b.content AS logo_bytes";
    let mut statement = db.prepare(&format!(
        "SELECT {columns}
        FROM projects p LEFT JOIN input_blobs b ON b.digest=p.logo_digest {suffix}"
    ))?;
    let mut projects = statement
        .query_map(values, |r| {
            let mapping = match r.get::<_, Option<String>>("mapping_kind")?.as_deref() {
                None => None,
                Some("automatic") => Some(ProjectRunnerMapping::Automatic),
                Some("runner") => Some(ProjectRunnerMapping::Runner(
                    r.get::<_, String>("mapping_runner")?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                )),
                _ => return Err(pg::Error::Conversion),
            };
            let context_planning = match r.get::<_, Option<String>>("context_tokenizer")? {
                Some(kind) => Some(ContextPlanning {
                    tokenizer: read_tokenizer(&kind).map_err(|_| pg::Error::Conversion)?,
                    knowledge_tokens: r.get("context_knowledge_tokens")?,
                }),
                None => None,
            };
            Ok(Project {
                id: r
                    .get::<_, String>("id")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                revision: Revision(r.get("revision")?),
                key: r.get("key")?,
                name: r.get("name")?,
                repository: r.get("repository")?,
                base_branch: r.get("base_branch")?,
                created_unix_ms: r.get("created_ms")?,
                deleted: r.get("deleted")?,
                paused: r.get("paused")?,
                max_sessions: r.get("max_sessions")?,
                runner_mapping: mapping,
                logo: r
                    .get::<_, Option<Vec<u8>>>("logo_bytes")?
                    .map(|bytes| ProjectLogo {
                        png_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
                    }),
                runner_bindings: Default::default(),
                mirrors: Default::default(),
                setup: None,
                profile: ExecutionProfile {
                    toolchain: r.get("profile_toolchain")?,
                    start_command: r.get("profile_start_command")?,
                    test_command: r.get("profile_test_command")?,
                    provider_id: r.get("profile_provider_id")?,
                    model_id: r.get("profile_model_id")?,
                    context_planning,
                },
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    if projects.is_empty() {
        return Ok(projects);
    }
    let positions = projects
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.to_string(), i))
        .collect::<std::collections::BTreeMap<_, _>>();
    let placeholders = (1..=projects.len())
        .map(|i| format!("${i}"))
        .collect::<Vec<_>>()
        .join(",");
    let values = projects
        .iter()
        .map(|p| pg::ToValue::to_value(&p.id.to_string()))
        .collect::<Vec<_>>();
    let mut statement = db.prepare(
        &format!("SELECT project_id,runner_id,repository_path,service_registration
        FROM project_runner_bindings WHERE project_id IN ({placeholders}) ORDER BY project_id,runner_id"),
    )?;
    for row in statement.query_map(values.clone(), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })? {
        let (project, runner, path, registration) = row?;
        let value = &mut projects[*positions.get(&project).ok_or(StoreError::Internal)?];
        value.runner_bindings.insert(
            id(runner)?,
            ProjectLocation {
                repository_path: path,
                service_registration: registration,
            },
        );
    }
    let mut statement = db.prepare(&format!(
        "SELECT project_id,runner_id,path FROM project_mirrors WHERE project_id IN ({placeholders})
            ORDER BY project_id,runner_id"
    ))?;
    for row in statement.query_map(values.clone(), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (project, runner, path) = row?;
        let value = &mut projects[*positions.get(&project).ok_or(StoreError::Internal)?];
        value.mirrors.insert(id(runner)?, ProjectMirror { path });
    }
    let mut statement = db.prepare(&format!(
        "SELECT runner_id,repository_source,repository_path,service_registration,harness_enabled,
        project_id FROM project_setups WHERE project_id IN ({placeholders}) ORDER BY project_id"
    ))?;
    for row in statement.query_map(values, |r| {
        Ok((
            r.get::<_, String>(5)?,
            ProjectSetup {
                runner_id: r
                    .get::<_, String>(0)?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                repository_source: r.get(1)?,
                repository_path: r.get(2)?,
                service_registration: r.get(3)?,
                harness: if r.get::<_, bool>(4)? {
                    Some(serde_json::Value::Object(Default::default()))
                } else {
                    None
                },
            },
        ))
    })? {
        let (project, setup) = row?;
        projects[*positions.get(&project).ok_or(StoreError::Internal)?].setup = Some(setup);
    }
    let mut harnesses=super::harness_storage::load(db,super::harness_storage::Owner::Project,
        projects.iter().map(|p|p.id.to_string()).collect())?;
    for project in &mut projects {
        if let Some(setup)=&mut project.setup {
            setup.harness=harnesses.remove(&project.id.to_string());
        }
    }
    Ok(projects)
}

pub(super) fn stream_status(value: StreamState) -> &'static str {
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
pub(super) fn read_stream_status(value: &str) -> Result<StreamState> {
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

pub(super) fn save_stream(tx: &Transaction<'_>, stream: &Workstream) -> Result<()> {
    tx.execute("INSERT INTO streams(id,project_id,revision,goal,runner_id,ownership_epoch,branch,status,created_ms,
        checkpoint_command,checkpoint_commit,checkpoint_sha256,checkpoint_bytes)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
        ON CONFLICT(id) DO UPDATE SET project_id=EXCLUDED.project_id,revision=EXCLUDED.revision,
            goal=EXCLUDED.goal,runner_id=EXCLUDED.runner_id,ownership_epoch=EXCLUDED.ownership_epoch,
            branch=EXCLUDED.branch,status=EXCLUDED.status,created_ms=EXCLUDED.created_ms,
            checkpoint_command=EXCLUDED.checkpoint_command,checkpoint_commit=EXCLUDED.checkpoint_commit,
            checkpoint_sha256=EXCLUDED.checkpoint_sha256,checkpoint_bytes=EXCLUDED.checkpoint_bytes",
        params![stream.id.to_string(),stream.project_id.to_string(),stream.revision.0,stream.goal,
            stream.runner_id.to_string(),stream.ownership_epoch,stream.branch,stream_status(stream.status),stream.created_unix_ms,
            stream.checkpoint.as_ref().map(|c|c.command_id.to_string()),stream.checkpoint.as_ref().map(|c|&c.commit),
            stream.checkpoint.as_ref().map(|c|&c.bundle_sha256),stream.checkpoint.as_ref().map(|c|c.bundle_bytes)])?;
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

pub(super) fn load_stream(db: &Connection, stream: StreamId) -> Result<Workstream> {
    query_streams(db, "WHERE s.id=$1", [stream.to_string()])?
        .pop()
        .ok_or(StoreError::NotFound)
}

pub(super) fn streams_for_ids(db: &Connection, streams: &[StreamId]) -> Result<Vec<Workstream>> {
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
pub(super) fn query_streams(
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

fn legacy_stream(raw: &str) -> anyhow::Result<Workstream> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let object = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Expected a legacy stream object"))?;
    let allowed = [
        "id",
        "project_id",
        "revision",
        "goal",
        "runner_id",
        "ownership_epoch",
        "branch",
        "ticket_ids",
        "status",
        "created_unix_ms",
        "checkpoint",
    ];
    anyhow::ensure!(
        object.keys().all(|key| allowed.contains(&key.as_str())),
        "Legacy stream contains unmodeled fields; add typed columns before migrating"
    );
    if let Some(checkpoint) = value.get("checkpoint").filter(|v| !v.is_null()) {
        let checkpoint = checkpoint
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Invalid legacy stream checkpoint"))?;
        anyhow::ensure!(
            checkpoint.keys().all(
                |key| ["command_id", "commit", "bundle_sha256", "bundle_bytes"]
                    .contains(&key.as_str())
            ),
            "Legacy stream checkpoint contains unmodeled fields"
        );
    }
    Ok(serde_json::from_value(value)?)
}

pub(super) fn migrate_streams(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_streams.sql"))?;
    // Migration preserves parent identities. Check FKs as rows are written so
    // deferred trigger events cannot block this or a later table's ALTER.
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after = 0_u64;
    loop {
        let mut statement = tx.prepare(
            "SELECT rowid,id,project_id,data FROM streams WHERE rowid>$1 ORDER BY rowid LIMIT 64",
        )?;
        let rows = statement
            .query_map([after], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {
            break;
        }
        for (rowid, key, project, raw) in rows {
            let stream = legacy_stream(&raw).map_err(|error| {
                anyhow::anyhow!("Stream migration blocked at row {rowid}: {error}")
            })?;
            anyhow::ensure!(
                stream.id.to_string() == key && stream.project_id.to_string() == project,
                "Stream migration blocked: identity mismatch at row {rowid}"
            );
            save_stream(tx, &stream).map_err(|error| {
                anyhow::anyhow!("Stream migration blocked at row {rowid}: {error:?}")
            })?;
            let restored = load_stream(tx, stream.id).map_err(|error| {
                anyhow::anyhow!("Stream migration readback failed at row {rowid}: {error:?}")
            })?;
            anyhow::ensure!(
                restored == stream,
                "Stream migration blocked: relational round-trip differs at row {rowid}"
            );
            after = rowid;
        }
    }
    let archive: bool = tx.query_row(
        "SELECT to_regclass('archived_intents') IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    if archive {
        tx.execute_batch(include_str!("../../postgres/071_stream_archive.sql"))?;
    }
    tx.execute_batch(
        "ALTER TABLE streams
        ALTER COLUMN revision SET NOT NULL,ALTER COLUMN goal SET NOT NULL,
        ALTER COLUMN runner_id SET NOT NULL,ALTER COLUMN ownership_epoch SET NOT NULL,
        ALTER COLUMN branch SET NOT NULL,ALTER COLUMN status SET NOT NULL,
        ALTER COLUMN created_ms SET NOT NULL,DROP COLUMN data",
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/relational/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/unit/store/relational/migration_tests.rs"]
mod migration_tests;
