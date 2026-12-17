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

impl Store {
    pub fn local_mcp_catalog(&self) -> Result<LocalMcpCatalog> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        catalog(&db)
    }

    pub fn save_local_mcp_catalog(&self, input: SetLocalMcpCatalog) -> Result<LocalMcpCatalog> {
        self.mutate(input.request_id, "mcp.local.catalog", &input, |tx| {
            let current = catalog(tx)?;
            if input.catalog.revision != current.revision {
                return Err(StoreError::RevisionConflict(current.revision));
            }
            if input.catalog.entries.len() > 32 {
                return Err(StoreError::Invalid("Maximal 32 lokale MCP-Server"));
            }
            let mut saved = input.catalog.clone();
            let mut ids = BTreeSet::new();
            for entry in &mut saved.entries {
                if !valid_repo_skill_id(&entry.id) || !ids.insert(entry.id.clone())
                    || !clean(&entry.name, 80) || entry.command.is_empty() || entry.command.len() > 32
                    || !Path::new(&entry.command[0]).is_absolute()
                    || entry.command.iter().any(|arg| arg.len() > 512 || arg.contains('{') || arg.chars().any(char::is_control))
                    || entry.runners.len() > 32 || entry.excluded_runners.len() > 256
                {
                    return Err(StoreError::Invalid("Ungültiger MCP: eindeutige ID, Name und absoluter Programmpfad erforderlich"));
                }
                entry.runners.sort_unstable();
                entry.runners.dedup();
                entry.excluded_runners.sort_unstable();
                entry.excluded_runners.dedup();
            }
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
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        super::skills::check_project(&db, id)?;
        project(&db, id)
    }

    pub fn save_project_local_mcps(
        &self,
        id: ProjectId,
        input: SetProjectLocalMcps,
    ) -> Result<ProjectLocalMcps> {
        self.mutate(input.request_id, &format!("project.mcp.local/{id}"), &input, |tx| {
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
            let wanted = saved.required.iter().chain(&saved.optional).collect::<Vec<_>>();
            if wanted.len() > 8 || wanted.iter().copied().collect::<BTreeSet<_>>().len() != wanted.len()
                || wanted.iter().any(|id| !available.entries.iter().any(|e| &e.id == *id)
                   && !remote.iter().any(|e| &e.reference.id == *id))
            {
                return Err(StoreError::Invalid("Maximal acht unterschiedliche MCPs aus dem Factory-Katalog wählen"));
            }
            saved.revision.0 += 1;
            super::catalog_storage::save_project_mcps(tx, id, &saved)?;
            event(tx, "project.mcp.local", id.to_string(), &saved)?;
            Ok(saved)
        })
    }

    pub(crate) fn observe_mcp_runner(
        &self,
        id: RunnerId,
        available: bool,
        remote: bool,
    ) -> Result<()> {
        let mut connection = self.0.get().map_err(|_| StoreError::Internal)?;
        let db = connection.transaction()?;
        let now = super::super::unix_ms();
        db.execute(
            "DELETE FROM live_mcp_runners WHERE seen_ms < $1",
            [now.saturating_sub(60_000)],
        )?;
        if available {
            db.execute("INSERT INTO live_mcp_runners VALUES($1,$2,$3) ON CONFLICT(runner_id) DO UPDATE SET seen_ms=excluded.seen_ms,remote=excluded.remote",
                        params![id.to_string(), now, remote])?;
        } else {
            db.execute(
                "DELETE FROM live_mcp_runners WHERE runner_id=$1",
                [id.to_string()],
            )?;
        }
        db.commit()?;
        Ok(())
    }

    pub(crate) fn require_local_mcp_support(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        supported: bool,
    ) -> Result<()> {
        if !supported {
            let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
            let tx = db.read_transaction()?;
            let command = super::work::command(&tx, id, runner, epoch)?;
            if command
                .agent_spec
                .as_ref()
                .is_some_and(|s| !s.local_mcps.is_empty())
            {
                return Err(StoreError::WorkConflict);
            }
        }
        Ok(())
    }

    pub(crate) fn require_remote_mcp_support(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        supported: bool,
    ) -> Result<()> {
        if !supported {
            let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
            let tx = db.read_transaction()?;
            if super::work::command(&tx, id, runner, epoch)?
                .agent_spec
                .as_ref()
                .is_some_and(|s| !s.remote_mcps.is_empty())
            {
                return Err(StoreError::WorkConflict);
            }
        }
        Ok(())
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
        } else {
            return Err(StoreError::Internal);
        }
    }
    Ok(result)
}

fn selected_ids(grants: &ProjectLocalMcps, optional: &[String]) -> Result<Vec<String>> {
    let allowed = optional.iter().collect::<BTreeSet<_>>();
    if allowed.len() != optional.len()
        || allowed.iter().any(|id| !grants.optional.contains(id) && !grants.required.contains(id))
    {
        return Err(StoreError::Invalid(
            "Nicht freigegebener MCP in der Aufgabenauswahl",
        ));
    }
    // A formerly optional MCP may now be required. Include it once, rather
    // than rejecting a still-authorized selection from an older client/draft.
    let mut wanted = grants.required.clone();
    wanted.extend(optional.iter().cloned());
    wanted.sort_unstable();
    wanted.dedup();
    Ok(wanted)
}

fn reconcile_optional(grants: &ProjectLocalMcps, requested: &[String], previous: &[String]) -> Result<Vec<String>> {
    // Only persisted selections may lose a revoked grant automatically. A new
    // request for an unrelated MCP must still fail validation.
    let current = requested.iter().filter(|id|
        grants.optional.contains(id) || grants.required.contains(id) || !previous.contains(id)
    ).cloned().collect::<Vec<_>>();
    selected_ids(grants, &current)?;
    Ok(current.into_iter().filter(|id| grants.optional.contains(id)).collect())
}

pub(super) fn submission_optional(
    db: &Connection,
    project_id: ProjectId,
    ticket: TicketId,
    requested: Option<&[String]>,
    new: bool,
) -> Result<Vec<String>> {
    let grants = project(db, project_id)?;
    let previous = if new { Vec::new() } else {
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

pub(super) fn for_ticket(
    db: &Connection,
    ticket: TicketId,
    project_id: ProjectId,
) -> Result<McpProfile> {
    let mut profile = match super::catalog_storage::load_task_mcps(db, ticket)? {
        Some((profile, _)) => profile,
        None => selected(db, project_id)?,
    };
    let inferred = inferred_ids(db, ticket)?;
    if !inferred.is_empty() {
        for entry in catalog(db)?.entries {
            if inferred.contains(&entry.id) && !profile.local.iter().any(|e| e.id == entry.id) {
                profile.local.push(entry);
            }
        }
        for entry in super::remote_mcp::entries(db)? {
            if inferred.contains(&entry.reference.id) && !profile.remote.iter().any(|e| e.id == entry.reference.id) {
                profile.remote.push(entry.reference);
            }
        }
        profile.local.sort_by(|a, b| a.id.cmp(&b.id));
        profile.remote.sort_by(|a, b| a.id.cmp(&b.id));
    }
    Ok(profile)
}

fn inferred_ids(db: &Connection, ticket: TicketId) -> Result<BTreeSet<String>> {
    Ok(db.prepare("SELECT mcp_id FROM intent_inferred_mcps WHERE ticket_id=$1")?
        .query_map([ticket.to_string()], |row| row.get(0))?.collect::<pg::Result<_>>()?)
}

pub(super) fn clear_inferred(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    tx.execute("DELETE FROM intent_inferred_mcps WHERE ticket_id=$1", [ticket.to_string()])?;
    Ok(())
}

pub(super) fn save_inferred(tx: &Transaction<'_>, ticket: TicketId, ids: BTreeSet<String>) -> Result<()> {
    clear_inferred(tx, ticket)?;
    for id in ids {
        tx.execute("INSERT INTO intent_inferred_mcps(ticket_id,mcp_id) VALUES($1,$2)", params![ticket.to_string(), id])?;
    }
    Ok(())
}

pub(super) fn title_choices(db: &Connection, project_id: ProjectId) -> Result<BTreeMap<String, String>> {
    let optional = project(db, project_id)?.optional;
    if optional.is_empty() { return Ok(BTreeMap::new()); }
    Ok(catalog(db)?.entries.into_iter().map(|e| (e.id, e.name))
        .chain(super::remote_mcp::entries(db)?.into_iter().map(|e| (e.reference.id, e.reference.name)))
        .filter(|(id, _)| optional.contains(id)).collect())
}

pub(super) fn allowed_for_ticket(db: &Connection, ticket: &Ticket, pinned: &McpProfile) -> Result<bool> {
    // Missing catalog entries must not disappear as hard requirements.
    let ids = inferred_ids(db, ticket.id)?;
    if ids.iter().any(|id| !pinned.local.iter().any(|e| &e.id == id) && !pinned.remote.iter().any(|e| &e.id == id)) {
        return Ok(false);
    }
    allowed(db, ticket.project_id, pinned)
}

pub(super) fn waiting_note(profile: &McpProfile) -> String {
    let names = profile.local.iter().map(|e| e.name.as_str())
        .chain(profile.remote.iter().map(|e| e.name.as_str())).collect::<Vec<_>>();
    format!("Wartet auf einen Runner mit den benötigten MCPs: {}.", names.join(", "))
}

pub(super) fn task_optional(db: &Connection, ticket: TicketId) -> Result<Vec<String>> {
    let project_id = db.query_row("SELECT project_id FROM tickets WHERE id=$1",
        [ticket.to_string()], |row| row.get::<_, String>(0))?;
    let project_id = project_id.parse().map_err(|_| StoreError::Internal)?;
    let grants = project(db, project_id)?;
    let previous = super::catalog_storage::load_task_mcps(db, ticket)?.map_or_else(Vec::new, |(_, opt)| opt);
    reconcile_optional(&grants, &previous, &previous)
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

pub(super) fn allowed(db: &Connection, id: ProjectId, pinned: &McpProfile) -> Result<bool> {
    if pinned.is_empty() {
        return Ok(true);
    }
    let grants = project(db, id)?;
    let active = catalog(db)?;
    let remote = super::remote_mcp::entries(db)?;
    Ok(pinned.local.iter().all(|e| {
        (grants.required.contains(&e.id) || grants.optional.contains(&e.id))
            && active.entries.contains(e)
    }) && pinned.remote.iter().all(|e| {
        (grants.required.contains(&e.id) || grants.optional.contains(&e.id))
            && remote.iter().any(|m| &m.reference == e)
    }))
}

pub(super) fn runner_ready(db: &Connection, runner: RunnerId, pinned: &McpProfile) -> Result<bool> {
    if pinned.is_empty() {
        return Ok(true);
    }
    if !local_mcps_enabled_on(pinned, runner) {
        return Ok(false);
    }
    if runner == super::factory_merger::actor() {
        // The Factory owns its native runtime; it has no Runner heartbeat.
        return Ok(true);
    }
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM live_mcp_runners WHERE runner_id=$1 AND seen_ms >= $2 AND (NOT $3 OR remote<>0))",
        params![
            runner.to_string(),
            super::super::unix_ms().saturating_sub(30_000),
            !pinned.remote.is_empty()
        ],
        |r| r.get(0),
    )?)
}

fn local_mcps_enabled_on(profile: &McpProfile, runner: RunnerId) -> bool {
    profile.local.iter().all(|mcp| mcp.enabled_on(runner))
}

#[cfg(test)]
mod stateless_mcp_selection {
    use super::*;

    fn grants() -> ProjectLocalMcps {
        ProjectLocalMcps {
            revision: Revision(2),
            required: vec!["required".into()],
            optional: vec!["local".into(), "remote".into()],
        }
    }

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).into()).collect()
    }

    #[test]
    fn promoted_optional_is_required_exactly_once() {
        assert_eq!(selected_ids(&grants(), &ids(&["required", "remote"])).unwrap(),
            ids(&["remote", "required"]));
        assert_eq!(reconcile_optional(&grants(), &ids(&["required", "remote"]), &[]).unwrap(),
            ids(&["remote"]));
    }

    #[test]
    fn revoked_persisted_selection_does_not_block_saving() {
        let previous = ids(&["revoked", "required", "local"]);
        assert_eq!(reconcile_optional(&grants(), &previous, &previous).unwrap(), ids(&["local"]));
        assert_eq!(reconcile_optional(&grants(), &ids(&["revoked", "remote"]), &previous).unwrap(),
            ids(&["remote"]));
    }

    #[test]
    fn revoked_selection_is_not_replaced_by_new_optional_defaults() {
        let previous = ids(&["revoked"]);
        assert!(reconcile_optional(&grants(), &previous, &previous).unwrap().is_empty());
        assert!(reconcile_optional(&grants(), &[], &previous).unwrap().is_empty());
        assert_eq!(selected_ids(&grants(), &[]).unwrap(), ids(&["required"]));
    }

    #[test]
    fn unrelated_requested_mcp_stays_forbidden() {
        let previous = ids(&["revoked"]);
        assert!(matches!(reconcile_optional(&grants(), &ids(&["foreign"]), &previous),
            Err(StoreError::Invalid(_))));
        assert!(matches!(selected_ids(&grants(), &ids(&["foreign"])),
            Err(StoreError::Invalid(_))));
    }

    #[test]
    fn duplicate_authorized_selections_stay_invalid() {
        for id in ["required", "local"] {
            assert!(matches!(reconcile_optional(&grants(), &ids(&[id, id]), &[]),
                Err(StoreError::Invalid(_))));
        }
    }

    #[test]
    fn new_intent_keeps_all_optional_defaults() {
        let grants = grants();
        assert_eq!(reconcile_optional(&grants, &grants.optional, &[]).unwrap(), grants.optional);
    }
}

#[test]
fn stateless_required_local_mcps_must_all_be_enabled_on_the_same_runner() {
    let windows = RunnerId::new();
    let remote = RunnerId::new();
    let mut profile = McpProfile { local: vec![LocalMcp {
        id: "blender".into(), name: "Blender".into(), command: vec![], all_runners: false,
        runners: vec![windows], excluded_runners: vec![],
    }], remote: vec![] };
    assert!(local_mcps_enabled_on(&profile, windows));
    assert!(!local_mcps_enabled_on(&profile, remote));
    profile.local.push(LocalMcp {
        id: "other".into(), name: "Other".into(), command: vec![], all_runners: true,
        runners: vec![], excluded_runners: vec![windows],
    });
    assert!(!local_mcps_enabled_on(&profile, windows));
    assert!(!local_mcps_enabled_on(&profile, remote));
}

#[cfg(test)]
mod tests {
    use super::*;
    use factory_protocol::models::SubmitTaskWithModel;

    fn fixture_program() -> String {
        std::env::current_exe().unwrap().into_os_string().into_string().unwrap()
    }

    #[test]
    fn catalog_defaults_to_all_runners_and_persists_explicit_exclusions() {
        let store = Store::open_test(Path::new(":memory:")).unwrap();
        let first = RunnerId::new();
        let future = RunnerId::new();
        let old = serde_json::json!({
            "revision": 0,
            "entries": [{"id":"test","name":"Test","command":[fixture_program()],"runners":[first]}]
        });
        let mut val = old.clone();
        val["entries"][0]["all_runners"] = serde_json::json!(true);
        let legacy_upgraded: LocalMcpCatalog = serde_json::from_value(val).unwrap();
        {
            let mut db = store.0.get().unwrap();
            let tx = db.transaction().unwrap();
            super::super::catalog_storage::save_local_mcp_catalog(&tx, &legacy_upgraded).unwrap();
            tx.commit().unwrap();
        }
        let mut catalog = store.local_mcp_catalog().unwrap();
        assert!(catalog.entries[0].enabled_on(first));
        assert!(catalog.entries[0].enabled_on(future));
        catalog.entries[0].excluded_runners = vec![first, first];
        store.save_local_mcp_catalog(SetLocalMcpCatalog {
            request_id: RequestId::new(), catalog,
        }).unwrap();
        let restored = store.local_mcp_catalog().unwrap();
        assert_eq!(restored.entries[0].excluded_runners, vec![first]);
        assert!(!restored.entries[0].enabled_on(first));
        assert!(restored.entries[0].enabled_on(future));
        assert!(restored.entries[0].enabled_on(RunnerId::new()));
        // Old immutable execution profiles keep their original allowlist.
        let pinned: LocalMcp = serde_json::from_value(old["entries"][0].clone()).unwrap();
        assert!(pinned.enabled_on(first));
        assert!(!pinned.enabled_on(future));
    }

    #[test]
    fn automatic_runner_policy_is_used_by_scheduling_and_respects_explicit_exclusions() {
        let store = Store::open_test(Path::new(":memory:")).unwrap();
        let runner = RunnerId::new();
        store.observe_mcp_runner(runner, true, false).unwrap();
        let mut pinned = McpProfile {
            local: vec![LocalMcp {
                id: "test".into(), name: "Test".into(), command: vec![fixture_program()],
                runners: vec![], all_runners: true, excluded_runners: vec![],
            }],
            ..Default::default()
        };
        let db = store.0.get().unwrap();
        assert!(runner_ready(&db, runner, &pinned).unwrap());
        pinned.local[0].excluded_runners.push(runner);
        assert!(!runner_ready(&db, runner, &pinned).unwrap());
    }

    #[test]
    fn optional_mcp_selection_stays_draft_scoped_and_waits_for_its_runner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let store = Store::open_test(&path).unwrap();
        let project = store
            .create_project(CreateProject {
                logo: None,
                request_id: RequestId::new(),
                name: "Assets".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
                runner_mapping: None,
                key: None,
            })
            .unwrap();
        store
            .update_profile(
                project.id,
                UpdateProfile {
                    request_id: RequestId::new(),
                    expected_revision: project.revision,
                    profile: ExecutionProfile {
                        provider_id: "fixture".into(),
                        model_id: "test".into(),
                        ..project.profile
                    },
                },
            )
            .unwrap();
        let runner = RunnerId::new();
        let another = RunnerId::new();
        let blender = LocalMcp {
            all_runners: false, excluded_runners: vec![],
            id: "blender".into(),
            name: "Blender".into(),
            command: vec![fixture_program()],
            runners: vec![runner],
        };
        let catalog = store
            .save_local_mcp_catalog(SetLocalMcpCatalog {
                request_id: RequestId::new(),
                catalog: LocalMcpCatalog {
                    revision: Revision(0),
                    entries: vec![blender.clone()],
                },
            })
            .unwrap();
        store
            .save_project_local_mcps(
                project.id,
                SetProjectLocalMcps {
                    request_id: RequestId::new(),
                    settings: ProjectLocalMcps {
                        revision: Revision(0),
                        required: vec![],
                        optional: vec!["blender".into()],
                    },
                },
            )
            .unwrap();
        assert!(matches!(
            store.save_local_mcp_catalog(SetLocalMcpCatalog {
                request_id: RequestId::new(),
                catalog: LocalMcpCatalog {
                    revision: catalog.revision,
                    entries: vec![]
                },
            }),
            Err(StoreError::Invalid(_))
        ));

        let save = |ticket: Option<&Ticket>, token, draft, local_mcps| {
            store.submit_task_with_model(SubmitTaskWithModel {
                submission: SubmitTask {
                    runner_selection: None,
                    include_project_knowledge: Some(false),
                    grill_me: None,
                    edit_token: token,
                    draft,
                    files: vec![],
                    task: SaveTask {
                        request_id: RequestId::new(),
                        id: ticket.map(|t| t.id),
                        project_id: project.id,
                        expected_revision: ticket.map_or(Revision(0), |t| t.revision),
                        prompt: "Render".into(),
                        images: vec![],
                        requested_session: None,
                    },
                },
                implementer: None,
                local_mcps,
            })
        };
        assert!(matches!(
            save(None, None, false, Some(vec!["not-allowed".into()])),
            Err(StoreError::Invalid(_))
        ));
        let default_draft = save(None, None, true, None).unwrap();
        let empty_draft = save(None, None, true, Some(vec![])).unwrap();
        {
            let db = store.0.get().unwrap();
            assert_eq!(task_optional(&db, default_draft.id).unwrap(), ["blender"]);
            assert_eq!(for_ticket(&db, default_draft.id, project.id).unwrap().local, [blender.clone()]);
            assert!(for_ticket(&db, empty_draft.id, project.id).unwrap().is_empty(),
                "An explicit deselection must not be replaced by the defaults");
        }
        let draft = save(None, None, true, Some(vec!["blender".into()])).unwrap();
        let edit = store
            .begin_task_edit(
                draft.id,
                BeginTaskEdit {
                    keep_queued: false,
                    request_id: RequestId::new(),
                    expected_revision: draft.revision,
                    edit_token: None,
                },
            )
            .unwrap();
        assert_eq!(edit.local_mcps, ["blender"]);
        let task = save(Some(&edit.ticket), Some(edit.edit_token), false, None).unwrap();
        {
            let db = store.0.get().unwrap();
            assert!(selected(&db, project.id).unwrap().is_empty());
            assert_eq!(
                for_ticket(&db, task.id, project.id).unwrap(),
                McpProfile {
                    local: vec![blender.clone()],
                    remote: vec![]
                }
            );
            assert!(!runner_ready(
                &db,
                runner,
                &McpProfile {
                    local: vec![blender.clone()],
                    remote: vec![]
                }
            )
            .unwrap());
        }
        // Naming is tested separately. These saved drafts already have titles
        // so the pending workspace below belongs to the MCP-selected intent.
        store.0.get().unwrap().execute("UPDATE tickets SET intent_title=title
            WHERE project_id=$1",[project.id.to_string()]).unwrap();
        store.autostart_runner(runner).unwrap();
        store.autostart_runner(another).unwrap();
        store.observe_mcp_runner(another, true, false).unwrap();
        store.scheduler_tick().unwrap();
        assert_eq!(store
            .snapshot()
            .unwrap()
            .tickets
            .iter()
            .find(|t| t.id == task.id)
            .unwrap()
            .status,TicketState::WaitingRunner);
        assert!(store.pending(another).unwrap().is_empty());
        store.observe_mcp_runner(runner, true, false).unwrap();
        store.scheduler_tick().unwrap();
        let complete = |store: &Store, command: &RunnerCommand, result| {
            store
                .acknowledge(
                    command.runner_id,
                    command.id,
                    AckCommand {
                        request_id: RequestId::new(),
                        ownership_epoch: command.ownership_epoch,
                    },
                )
                .unwrap();
            store
                .complete(
                    command.runner_id,
                    command.id,
                    CommandResult {
                        request_id: RequestId::new(),
                        ownership_epoch: command.ownership_epoch,
                        result,
                    },
                )
                .unwrap();
        };
        let prepare = |command: &RunnerCommand| {
            complete(
                &store,
                command,
                CommandOutput::Workspace {
                    workspace: Workspace {
                        path: format!("/fixture/{}", command.stream_id),
                        branch: command.workspace_spec.as_ref().unwrap().branch.clone(),
                        base_commit: "a".repeat(40),
                    },
                },
            );
        };
        // The MCP-compatible runner receives the intent's own workspace directly.
        let prep = store
            .pending(runner)
            .unwrap()
            .into_iter()
            .find(|c| c.kind == CommandKind::PrepareWorkspace)
            .unwrap();
        prepare(&prep);
        store.scheduler_tick().unwrap();
        let command = store
            .pending(runner)
            .unwrap()
            .into_iter()
            .find(|c| c.kind == CommandKind::RunAgent && c.stream_id == prep.stream_id)
            .unwrap();
        assert_eq!(
            command.agent_spec.as_ref().unwrap().local_mcps,
            [blender.clone()]
        );
        assert!(store
            .require_local_mcp_support(runner, command.id, command.ownership_epoch, false)
            .is_err());
        assert!(store.pending(another).unwrap().is_empty());
        complete(&store, &command, CommandOutput::Agent { agent: AgentProgress {
            session_id: command.session_id(), message_id: agent_message_id(command.id),
            phase: AgentPhase::Failed, summary: format!("{MCP_EXECUTABLE_BLOCKER}blender"),
        }});
        drop(store);
        let store = Store::open_test(&path).unwrap();
        let db = store.0.get().unwrap();
        let profile = McpProfile {
            local: vec![blender],
            remote: vec![],
        };
        assert!(!runner_ready(&db, runner, &profile).unwrap());
        assert_eq!(for_ticket(&db, task.id, project.id).unwrap(), profile);
        drop(db);
        let snapshot = store.snapshot().unwrap();
        let problem = snapshot.intent_problems.iter().find(|p| p.ticket_id == task.id).unwrap();
        assert!(problem.reason.contains("Blender"));
        assert!(problem.mcp.as_ref().unwrap().optional);
        let blocked = store.task_payload(task.id).unwrap();
        let request = SkipBlockedMcp { request_id: RequestId::new(), expected_revision: blocked.revision,
            previous_command: command.id, mcp_id: "blender".into() };
        let mut grants = store.project_local_mcps(project.id).unwrap();
        grants.optional.clear();
        grants.required.push("blender".into());
        let mut grants = store.save_project_local_mcps(project.id, SetProjectLocalMcps { request_id: RequestId::new(), settings: grants }).unwrap();
        assert!(store.skip_blocked_mcp(task.id, request.clone()).is_err());
        grants.required.clear();
        grants.optional.push("blender".into());
        store.save_project_local_mcps(project.id, SetProjectLocalMcps { request_id: RequestId::new(), settings: grants }).unwrap();
        let queued = store.skip_blocked_mcp(task.id, request.clone()).unwrap();
        assert_eq!(queued.status, TicketState::Backlog);
        assert!(queued.execution_command.is_none());
        assert_eq!(store.skip_blocked_mcp(task.id, request).unwrap().revision, queued.revision);
        assert!(for_ticket(&store.0.get().unwrap(), task.id, project.id).unwrap().is_empty());
    }
}
