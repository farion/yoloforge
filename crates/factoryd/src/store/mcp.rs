use super::*;
use factory_protocol::mcp::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn catalog(db: &Connection) -> Result<LocalMcpCatalog> {
    super::catalog_storage::load_local_mcp_catalog(db)
}

pub(super) fn project(db: &Connection, id: ProjectId) -> Result<ProjectLocalMcps> {
    super::catalog_storage::load_project_mcps(db, id)
}

fn clean(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn normalize_local_entries(entries: &mut [LocalMcp]) -> Result<BTreeSet<String>> {
    if entries.len() > 32 {
        return Err(StoreError::Invalid("Maximal 32 lokale MCP-Server"));
    }
    let mut ids = BTreeSet::new();
    for entry in entries {
        if !valid_repo_skill_id(&entry.id)
            || !ids.insert(entry.id.clone())
            || !clean(&entry.name, 80)
            || entry.command.is_empty()
            || entry.command.len() > 32
            || !factory_core::absolute_runner_path(&entry.command[0])
            || entry.command.iter().any(|arg| {
                arg.len() > 512 || arg.contains('{') || arg.chars().any(char::is_control)
            })
            || entry.runners.len() > 32
            || entry.excluded_runners.len() > 256
        {
            return Err(StoreError::Invalid(
                "Ungültiger MCP: eindeutige ID, Name und absoluter Programmpfad erforderlich",
            ));
        }
        entry.runners.sort_unstable();
        entry.runners.dedup();
        entry.excluded_runners.sort_unstable();
        entry.excluded_runners.dedup();
    }
    Ok(ids)
}

impl Store {
    pub fn local_mcp_catalog(&self) -> Result<LocalMcpCatalog> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        catalog(&db)
    }

    pub fn save_local_mcp_catalog(&self, input: SetLocalMcpCatalog) -> Result<LocalMcpCatalog> {
        self.mutate(input.request_id, "mcp.local.catalog", &input, |tx| {
            let current = catalog(tx)?;
            if input.catalog.revision != current.revision {
                return Err(StoreError::RevisionConflict(current.revision));
            }
            let mut saved = input.catalog.clone();
            let mut ids = normalize_local_entries(&mut saved.entries)?;
            let remote = super::remote_mcp::entries(tx)?;
            if remote.iter().any(|m| ids.contains(&m.reference.id)) {
                return Err(StoreError::Invalid("Diese MCP-ID ist bereits als Remote-MCP vergeben"));
            }
            ids.extend(remote.into_iter().map(|m| m.reference.id));
            let allowed_ids = ids.into_iter().collect::<Vec<_>>();
            let in_use: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM project_mcp_grants g JOIN active_projects p ON p.id=g.project_id
                 WHERE NOT (g.mcp_id=ANY($1::text[])))",
                [allowed_ids],
                |r| r.get(0),
            )?;
            if in_use {
                return Err(StoreError::Invalid("MCP zuerst in allen Projekten entfernen"));
            }
            saved.entries.sort_by(|a, b| a.id.cmp(&b.id));
            saved.revision.0 += 1;
            super::catalog_storage::save_local_mcp_catalog(tx, &saved)?;
            // Do not send commands or arguments through the general event feed.
            event(tx, "mcp.catalog", "local".into(), &saved.revision)?;
            Ok(saved)
        })
    }

    pub fn project_local_mcps(&self, id: ProjectId) -> Result<ProjectLocalMcps> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        super::skills::check_project(&db, id)?;
        project(&db, id)
    }

    pub fn save_project_local_mcps(
        &self,
        id: ProjectId,
        input: SetProjectLocalMcps,
    ) -> Result<ProjectLocalMcps> {
        self.mutate(
            input.request_id,
            &format!("project.mcp.local/{id}"),
            &input,
            |tx| {
                super::skills::check_project(tx, id)?;
                let current = project(tx, id)?;
                if input.settings.revision != current.revision {
                    return Err(StoreError::RevisionConflict(current.revision));
                }
                let mut saved = input.settings.clone();
                let available = catalog(tx)?;
                let remote = super::remote_mcp::entries(tx)?;
                saved.required.sort_unstable();
                saved.optional.sort_unstable();
                let wanted = saved
                    .required
                    .iter()
                    .chain(&saved.optional)
                    .collect::<Vec<_>>();
                if wanted.len() > 8
                    || wanted.iter().copied().collect::<BTreeSet<_>>().len() != wanted.len()
                    || wanted.iter().any(|id| {
                        !available.entries.iter().any(|e| &e.id == *id)
                            && !remote.iter().any(|e| &e.reference.id == *id)
                    })
                {
                    return Err(StoreError::Invalid(
                        "Maximal acht unterschiedliche MCPs aus dem Factory-Katalog wählen",
                    ));
                }
                saved.revision.0 += 1;
                super::catalog_storage::save_project_mcps(tx, id, &saved)?;
                event(tx, "project.mcp.local", id.to_string(), &saved)?;
                Ok(saved)
            },
        )
    }
}

pub(super) fn selected(db: &Connection, id: ProjectId) -> Result<McpProfile> {
    resolve(db, id, &[])
}

pub(super) fn resolve(db: &Connection, id: ProjectId, optional: &[String]) -> Result<McpProfile> {
    let grants = project(db, id)?;
    let wanted = selected_ids(&grants, optional)?;
    if wanted.is_empty() {
        return Ok(McpProfile::default());
    }
    let available = catalog(db)?;
    let remote = super::remote_mcp::entries(db)?;
    let mut result = McpProfile::default();
    for id in wanted {
        if let Some(m) = available.entries.iter().find(|e| e.id == id) {
            result.local.push(m.clone());
        } else if let Some(m) = remote.iter().find(|e| e.reference.id == id) {
            result.remote.push(m.reference.clone());
        }
    }
    Ok(result)
}

fn selected_ids(grants: &ProjectLocalMcps, optional: &[String]) -> Result<Vec<String>> {
    // Historical required entries are defaults, never execution requirements.
    // Stale or unauthorized selections are skipped without granting access.
    let mut wanted = grants.required.clone();
    wanted.extend(
        optional
            .iter()
            .filter(|id| grants.optional.contains(id) || grants.required.contains(id))
            .cloned(),
    );
    wanted.sort_unstable();
    wanted.dedup();
    Ok(wanted)
}

pub(super) fn reconcile_optional(
    grants: &ProjectLocalMcps,
    requested: &[String],
    _previous: &[String],
) -> Result<Vec<String>> {
    Ok(requested
        .iter()
        .filter(|id| grants.optional.contains(id))
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

pub(super) fn submission_optional(
    db: &Connection,
    project_id: ProjectId,
    ticket: TicketId,
    requested: Option<&[String]>,
    new: bool,
) -> Result<Vec<String>> {
    let grants = project(db, project_id)?;
    let previous = if new {
        Vec::new()
    } else {
        super::catalog_storage::load_task_mcps(db, ticket)?.map_or_else(Vec::new, |(_, ids)| ids)
    };
    let selected = requested.unwrap_or_else(|| if new { &grants.optional } else { &previous });
    reconcile_optional(&grants, selected, &previous)
}

pub(super) fn pin(
    tx: &Transaction<'_>,
    ticket: TicketId,
    profile: McpProfile,
    optional: Vec<String>,
) -> Result<()> {
    super::catalog_storage::save_task_mcps(tx, ticket, &profile, &optional)
}

pub(super) fn omit(profile: &mut McpProfile, id: &str) {
    profile.local.retain(|mcp| mcp.id != id);
    profile.remote.retain(|mcp| mcp.id != id);
}

pub(super) fn for_ticket(
    db: &Connection,
    ticket: TicketId,
    project_id: ProjectId,
) -> Result<McpProfile> {
    ticket_profile(db, ticket, project_id, &inferred_ids(db, ticket)?)
}

fn ticket_profile(
    db: &Connection,
    ticket: TicketId,
    project_id: ProjectId,
    inferred: &BTreeSet<String>,
) -> Result<McpProfile> {
    let mut profile = match super::catalog_storage::load_task_mcps(db, ticket)? {
        Some((profile, _)) => profile,
        None => selected(db, project_id)?,
    };
    if !inferred.is_empty() {
        for entry in catalog(db)?.entries {
            if inferred.contains(&entry.id) && !profile.local.iter().any(|e| e.id == entry.id) {
                profile.local.push(entry);
            }
        }
        for entry in super::remote_mcp::entries(db)? {
            if inferred.contains(&entry.reference.id)
                && !profile.remote.iter().any(|e| e.id == entry.reference.id)
            {
                profile.remote.push(entry.reference);
            }
        }
        profile.local.sort_by(|a, b| a.id.cmp(&b.id));
        profile.remote.sort_by(|a, b| a.id.cmp(&b.id));
    }
    Ok(profile)
}

fn inferred_ids(db: &Connection, ticket: TicketId) -> Result<BTreeSet<String>> {
    Ok(db
        .prepare("SELECT mcp_id FROM intent_inferred_mcps WHERE ticket_id=$1")?
        .query_map([ticket.to_string()], |row| row.get(0))?
        .collect::<pg::Result<_>>()?)
}

pub(super) fn clear_inferred(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    tx.execute(
        "DELETE FROM intent_inferred_mcps WHERE ticket_id=$1",
        [ticket.to_string()],
    )?;
    Ok(())
}

pub(super) fn save_inferred(
    tx: &Transaction<'_>,
    ticket: TicketId,
    ids: BTreeSet<String>,
) -> Result<()> {
    clear_inferred(tx, ticket)?;
    for id in ids {
        tx.execute(
            "INSERT INTO intent_inferred_mcps(ticket_id,mcp_id) VALUES($1,$2)",
            params![ticket.to_string(), id],
        )?;
    }
    Ok(())
}

pub(super) fn title_choices(
    db: &Connection,
    project_id: ProjectId,
) -> Result<BTreeMap<String, String>> {
    let optional = project(db, project_id)?.optional;
    if optional.is_empty() {
        return Ok(BTreeMap::new());
    }
    Ok(catalog(db)?
        .entries
        .into_iter()
        .map(|e| (e.id, e.name))
        .chain(
            super::remote_mcp::entries(db)?
                .into_iter()
                .map(|e| (e.reference.id, e.reference.name)),
        )
        .filter(|(id, _)| optional.contains(id))
        .collect())
}

// Same sorted intersection as reconcile_optional, without hydrating executable
// configuration, arguments or runner permissions for an ID-only selection.
pub(super) const TASK_OPTIONAL_IDS: &str = "ARRAY(
    SELECT DISTINCT o.mcp_id COLLATE \"C\" AS selected
    FROM task_optional_mcps o JOIN project_mcp_grants g ON g.mcp_id=o.mcp_id
    WHERE o.ticket_id=t.id AND g.project_id=t.project_id AND NOT g.required
    ORDER BY selected)";

pub(super) fn task_optional(db: &Connection, ticket: TicketId) -> Result<Vec<String>> {
    Ok(db.query_row(
        &format!("SELECT {TASK_OPTIONAL_IDS} FROM tickets t WHERE t.id=$1"),
        [ticket.to_string()],
        |r| r.get(0),
    )?)
}

pub(super) fn default_optional(db: &Connection, project_id: ProjectId) -> Result<Vec<String>> {
    Ok(project(db, project_id)?.optional)
}

pub(super) fn granted(db: &Connection, project_id: ProjectId, id: &str) -> Result<bool> {
    let grants = project(db, project_id)?;
    Ok(grants
        .required
        .iter()
        .chain(&grants.optional)
        .any(|entry| entry == id))
}

pub(super) fn runtime_profile(
    db: &Connection,
    id: ProjectId,
    runner: RunnerId,
    pinned: &McpProfile,
) -> Result<McpProfile> {
    if pinned.is_empty() {
        return Ok(McpProfile::default());
    }
    let grants = project(db, id)?;
    let active = catalog(db)?;
    let remote = super::remote_mcp::entries(db)?;
    Ok(filter_runtime_profile(
        pinned, &grants, &active, &remote, runner,
    ))
}

/// Whether any local MCP is enabled on some runners only. Without one, no runner can be preferred.
fn bound_to_runners(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_mcp_runners)",
        [],
        |row| row.get(0),
    )?)
}

/// Per runner, how many of the local MCPs the Intent needs it would start without.
/// MCPs never hold an Intent back; the scheduler only prefers a runner that has them.
pub(super) fn missing_on(
    db: &Connection,
    ticket: &Ticket,
    runners: &[RunnerId],
) -> Result<BTreeMap<RunnerId, usize>> {
    if runners.len() < 2 || !bound_to_runners(db)? {
        return Ok(BTreeMap::new());
    }
    let inferred = inferred_ids(db, ticket.id)?;
    let mut pinned = ticket_profile(db, ticket.id, ticket.project_id, &inferred)?;
    if pinned.local.is_empty() {
        return Ok(BTreeMap::new());
    }
    let grants = project(db, ticket.project_id)?;
    let resolved_input: Option<String> = db
        .query_row(
            "SELECT input FROM task_title_runs WHERE ticket_id=$1 AND resolved",
            [ticket.id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    keep_needed(
        &mut pinned,
        &grants,
        title_inference(
            ticket.intent_title.as_deref(),
            resolved_input.as_deref(),
            &inferred,
        ),
        ticket.prompt.as_deref().unwrap_or(&ticket.description),
    );
    Ok(missing(&pinned, &grants, &catalog(db)?, runners))
}

// A chat can supply a title without asking the Orchestrator about MCPs.
fn title_inference<'a>(
    title: Option<&str>,
    resolved_input: Option<&str>,
    ids: &'a BTreeSet<String>,
) -> Option<&'a BTreeSet<String>> {
    (title.is_some()
        && resolved_input.is_some_and(|input| input.starts_with(super::routing::MCP_TITLE_PREFIX)))
    .then_some(ids)
}

/// An Intent gets every MCP of its project by default, so having one says nothing
/// about needing it. The Orchestrator decides which optional ones it needs; until it
/// has answered, and for historical required ones, those the text names.
fn keep_needed(
    pinned: &mut McpProfile,
    grants: &ProjectLocalMcps,
    inferred: Option<&BTreeSet<String>>,
    text: &str,
) {
    let text = words(text);
    pinned.local.retain(|entry| match inferred {
        Some(ids) if grants.optional.contains(&entry.id) => ids.contains(&entry.id),
        _ => [&entry.id, &entry.name]
            .into_iter()
            .any(|name| names(&text, name)),
    });
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// "Blender MCP" is named by the word "Blender".
fn names(text: &[String], name: &str) -> bool {
    let name = words(name)
        .into_iter()
        .filter(|word| word != "mcp" && word != "server")
        .collect::<Vec<_>>();
    !name.is_empty() && text.windows(name.len()).any(|part| part == name)
}

fn missing(
    pinned: &McpProfile,
    grants: &ProjectLocalMcps,
    active: &LocalMcpCatalog,
    runners: &[RunnerId],
) -> BTreeMap<RunnerId, usize> {
    runners
        .iter()
        .map(|&runner| {
            (
                runner,
                pinned.local.len()
                    - filter_runtime_profile(pinned, grants, active, &[], runner)
                        .local
                        .len(),
            )
        })
        .collect()
}

fn filter_runtime_profile(
    pinned: &McpProfile,
    grants: &ProjectLocalMcps,
    active: &LocalMcpCatalog,
    remote: &[RemoteMcp],
    runner: RunnerId,
) -> McpProfile {
    McpProfile {
        local: pinned
            .local
            .iter()
            .filter(|e| {
                (grants.required.contains(&e.id) || grants.optional.contains(&e.id))
                    && active.entries.contains(e)
                    && e.enabled_on(runner)
            })
            .cloned()
            .collect(),
        remote: pinned
            .remote
            .iter()
            .filter(|e| grants.required.contains(&e.id) || grants.optional.contains(&e.id))
            .filter_map(|selected| {
                // Resolve the granted ID when creating a NEW command. Existing leases
                // remain bound to the exact revision recorded on their own command.
                remote
                    .iter()
                    .find(|m| m.reference.id == selected.id)
                    .map(|m| m.reference.clone())
            })
            .collect(),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/mcp/stateless_mcp_selection.rs"]
mod stateless_mcp_selection;

#[cfg(test)]
#[path = "../../tests/unit/store/mcp/tests.rs"]
mod tests;
