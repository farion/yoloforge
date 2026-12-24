use super::*;
use factory_protocol::models::*;
use std::collections::HashSet;

fn rename_model_access(settings: &mut FactoryModelSettings, alias: &str, name: &str) -> Result<()> {
    if !crate::valid_text(name, 120) {
        return Err(StoreError::Invalid("Ungültiger Name für den Modellzugang."));
    }
    if settings.accesses.iter().any(|a| a.id != alias && a.name.trim().to_lowercase() == name.to_lowercase()) {
        return Err(StoreError::Invalid("Dieser Name ist bereits vergeben."));
    }
    settings.accesses.iter_mut().find(|a| a.id == alias).ok_or(StoreError::NotFound)?.name = name.into();
    Ok(())
}

#[test]
fn stateless_provider_rename_preserves_models_and_defaults_and_rejects_duplicate_names() {
    let model = ModelSelection { access_id: "one".into(), model_id: "model".into() };
    let mut settings = FactoryModelSettings {
        revision: Revision(7), default_model: Some(model.clone()), roles: RoleModels::default(),
        accesses: vec![
            ModelAccess { id: "one".into(), name: "Arbeit".into(), models: vec!["model".into()], transports: Default::default() },
            ModelAccess { id: "two".into(), name: "Privat".into(), models: vec!["other".into()], transports: Default::default() },
        ],
    };
    let before = settings.clone();
    rename_model_access(&mut settings, "one", "Arbeit").unwrap();
    assert_eq!(settings, before);
    rename_model_access(&mut settings, "one", "Neuer Name").unwrap();
    let mut expected = before;
    expected.accesses[0].name = "Neuer Name".into();
    assert_eq!(settings, expected);
    assert!(rename_model_access(&mut settings, "one", "pRiVaT").is_err());
    assert!(rename_model_access(&mut settings, "missing", "Name").is_err());
    assert!(rename_model_access(&mut settings, "one", "").is_err());
    assert_eq!(settings, expected);
}

pub(super) fn factory(db: &Connection) -> Result<Option<FactoryModelSettings>> {
    let mut settings = super::catalog_storage::load_factory_models(db)?;
    if let Some(access) = settings.as_mut().and_then(|s| s.accesses.iter_mut().find(|a| a.id == CLAUDE_AGENT_ACCESS)) {
        if let Some(runner) = claude_runner(db)? {
            access.models = claude_models(db, runner)?;
        }
    }
    Ok(settings)
}

fn save_factory(tx: &Transaction<'_>, settings: &FactoryModelSettings) -> Result<()> {
    let mut stored = settings.clone();
    if let Some(access) = stored.accesses.iter_mut().find(|a| a.id == CLAUDE_AGENT_ACCESS) {
        access.models.clear(); // The bound runner's catalog is the sole source of IDs.
    }
    super::catalog_storage::save_factory_models(tx, &stored)
}

fn claude_models(db: &Connection, runner: RunnerId) -> Result<Vec<String>> {
    let mut stmt = db.prepare("SELECT model_id FROM claude_runner_models WHERE runner_id=$1 ORDER BY model_id COLLATE \"C\"")?;
    Ok(stmt.query_map([runner.to_string()], |row| row.get(0))?.collect::<pg::Result<Vec<_>>>()?)
}

fn claude_runner(db: &Connection) -> Result<Option<RunnerId>> {
    db.query_row("SELECT claude_runner_id FROM factory_model_settings WHERE id=1", [],
        |r| r.get::<_, Option<String>>(0)).optional()?.flatten()
        .map(|id| id.parse().map_err(|_| StoreError::Internal)).transpose()
}

fn bind_pending_claude_catalog(settings: &FactoryModelSettings, selected: Option<RunnerId>, eligible: bool) -> bool {
    selected.is_none() && eligible && settings.accesses.iter().any(|access| access.id == CLAUDE_AGENT_ACCESS)
}

#[test]
fn stateless_claude_pending_provider_binds_only_its_first_eligible_catalog() {
    let mut settings = FactoryModelSettings {
        revision: Revision(0), accesses: vec![], roles: RoleModels::default(), default_model: None,
    };
    assert!(!bind_pending_claude_catalog(&settings, None, true));
    settings.accesses.push(ModelAccess { id: CLAUDE_AGENT_ACCESS.into(), name: "Arbeit".into(),
        models: vec![], transports: Default::default() });
    assert!(!bind_pending_claude_catalog(&settings, None, false));
    assert!(bind_pending_claude_catalog(&settings, None, true));
    assert!(!bind_pending_claude_catalog(&settings, Some(RunnerId::new()), true));
}

pub(super) fn fresh_after() -> u64 { super::super::unix_ms().saturating_sub(30_000) }

fn claude_catalog_ready(db: &Connection, runner: RunnerId) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM claude_runner_catalogs WHERE runner_id=$1 AND verified_ms >= $2)",
        params![runner.to_string(), fresh_after()], |r| r.get(0))?)
}

fn project(db: &Connection, id: ProjectId) -> Result<ProjectModelSettings> {
    Ok(super::catalog_storage::load_project_models(db, id)?.unwrap_or(ProjectModelSettings {
        revision: Revision(0),
        roles: RoleModels::default(),
    }))
}

pub(super) fn ticket(db: &Connection, id: TicketId) -> Result<Option<TaskModels>> {
    super::catalog_storage::load_task_models(db, id)
}

pub(super) fn for_command(db: &Connection, command: &RunnerCommand) -> Result<Option<TaskModels>> {
    Ok(db
        .query_row(
            &format!(
                "SELECT {} FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
         JOIN task_models m ON m.ticket_id=t.id WHERE st.stream_id=$1
         AND (t.execution_command=$2 OR EXISTS(
             SELECT 1 FROM validations v WHERE v.ticket_id=t.id AND v.source_id=$2 AND v.retired=0))
         LIMIT 1",
                super::catalog_storage::TASK_MODEL_COLS
            ),
            params![command.stream_id.to_string(), command.id.to_string()],
            super::catalog_storage::task_models_row,
        )
        .optional()?)
}

fn verify_project(db: &Connection, id: ProjectId) -> Result<()> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
        [id.to_string()],
        |r| r.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(StoreError::NotFound)
    }
}

fn check_selection(catalog: &FactoryModelSettings, selection: &ModelSelection) -> Result<()> {
    if catalog
        .accesses
        .iter()
        .any(|a| a.id == selection.access_id && a.models.contains(&selection.model_id))
    {
        Ok(())
    } else {
        Err(StoreError::Invalid(
            "Der gewählte Modellzugang oder das Modell ist nicht im Factory-Katalog",
        ))
    }
}

fn check_roles(catalog: &FactoryModelSettings, roles: &RoleModels, previous: Option<&RoleModels>) -> Result<()> {
    for role in ["orchestrator", "implementer", "supervisor", "memorizer", MERGER_ROLE, "reviewer"] {
        let Some(model) = self::role(roles, role) else { continue; };
        // A catalog update must not force a change to an unrelated role setting.
        if model.access_id == CLAUDE_AGENT_ACCESS && previous.and_then(|r| self::role(r, role)) == Some(model.clone()) {
            continue;
        }
        check_selection(catalog, &model)?;
    }
    Ok(())
}

#[test]
fn claude_agent_serves_every_role_and_the_default() {
    let selected = ModelSelection { access_id: CLAUDE_AGENT_ACCESS.into(), model_id: "opus".into() };
    let roles = RoleModels {
        orchestrator: Some(selected.clone()), implementer: Some(selected.clone()),
        reviewer: Some(selected.clone()), supervisor: Some(selected.clone()),
        memorizer: Some(selected.clone()), merger: None,
    };
    let factory = FactoryModelSettings {
        revision: Revision(0), default_model: None, roles: RoleModels::default(),
        accesses: vec![ModelAccess { id: selected.access_id.clone(), name: "Claude Agent".into(),
            models: vec![selected.model_id.clone()], transports: Default::default() }],
    };
    assert!(check_roles(&factory, &roles, None).is_ok());
    for role in ["orchestrator", "orchestrator-question", "orchestrator-memory", "implementer", "reviewer", "supervisor", "memorizer"] {
        assert_eq!(resolve(&factory, &roles, role), Some(selected.clone()));
    }
    assert!(check_roles(&factory, &RoleModels { merger: Some(selected.clone()), ..roles.clone() }, None).is_ok());
    let default = FactoryModelSettings { default_model: Some(selected.clone()), ..factory.clone() };
    assert_eq!(resolve(&default, &RoleModels::default(), MERGER_ROLE), Some(selected));
    let mut changed_catalog = factory;
    changed_catalog.accesses[0].models.clear();
    assert!(check_roles(&changed_catalog, &roles, Some(&roles)).is_ok());
    assert!(check_roles(&changed_catalog, &roles, None).is_err());
}

pub(super) fn local_runner(db: &Connection, runner: RunnerId) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM live_automatic_runners WHERE runner_id=$1
        AND server_runner=0 AND seen_ms >= $2)",
        params![runner.to_string(), super::super::unix_ms().saturating_sub(30_000)], |r| r.get(0))?)
}

static FACTORY_CLAUDE_AGENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Set once at startup when factoryd runs its own OpenCode with a Claude Code login.
pub fn enable_factory_claude_agent() {
    FACTORY_CLAUDE_AGENT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Merger and the default model also run in the Factory's own OpenCode.
fn check_factory_claude_agent(default: Option<&ModelSelection>, merger: Option<&ModelSelection>,
    previous: (Option<&ModelSelection>, Option<&ModelSelection>), enabled: bool) -> Result<()> {
    let added = |next: Option<&ModelSelection>, old: Option<&ModelSelection>|
        next.is_some_and(|m| m.access_id == CLAUDE_AGENT_ACCESS) && next != old;
    if !enabled && (added(default, previous.0) || added(merger, previous.1)) {
        return Err(StoreError::Invalid(
            "Claude Agent als Merger oder Standardmodell: factoryd lokal mit --claude-agent-config-dir starten"));
    }
    Ok(())
}

#[test]
fn factory_claude_agent_requires_the_local_login_flag() {
    let claude = ModelSelection { access_id: CLAUDE_AGENT_ACCESS.into(), model_id: "haiku".into() };
    let other = ModelSelection { access_id: "factory-x".into(), model_id: "m".into() };
    assert!(check_factory_claude_agent(Some(&claude), None, (None, None), false).is_err());
    assert!(check_factory_claude_agent(None, Some(&claude), (None, None), false).is_err());
    assert!(check_factory_claude_agent(Some(&claude), Some(&claude), (Some(&claude), Some(&claude)), false).is_ok());
    assert!(check_factory_claude_agent(Some(&other), None, (None, None), false).is_ok());
    assert!(check_factory_claude_agent(Some(&claude), Some(&claude), (None, None), true).is_ok());
}

pub(super) fn require_runner(db: &Connection, runner: RunnerId, provider: &str) -> Result<()> {
    // The Factory's own Merger uses its OpenCode, not a Runner's catalog.
    if runner == super::factory_merger::actor() { return Ok(()); }
    if provider == CLAUDE_AGENT_ACCESS && !claude_runner_ready(db, runner)? {
        return Err(StoreError::Invalid("Claude Agent benötigt einen freigegebenen lokalen Runner mit erreichbarem OpenCode-Modellkatalog."));
    }
    Ok(())
}

pub(super) fn claude_runner_ready(db: &Connection, runner: RunnerId) -> Result<bool> {
    // The selected runner supplies the public catalogue; it is not an exclusive
    // execution assignment. Each runner proves its own consent through its catalogue.
    Ok(claude_runner_available(claude_runner(db)?.is_some(),
        local_runner(db, runner)?, claude_catalog_ready(db, runner)?))
}

fn claude_runner_available(access: bool, local: bool, catalog_ready: bool) -> bool {
    access && local && catalog_ready
}

#[test]
fn stateless_claude_all_configured_runners_can_execute_not_only_the_catalogue_source() {
    assert!(claude_runner_available(true, true, true));
    assert!(!claude_runner_available(false, true, true));
    assert!(!claude_runner_available(true, false, true));
    assert!(!claude_runner_available(true, true, false));
}

pub(super) fn claude_model_ready(db: &Connection, runner: RunnerId, model: &str) -> Result<bool> {
    Ok(claude_runner_ready(db, runner)? && db.query_row(
        "SELECT EXISTS(SELECT 1 FROM claude_runner_models WHERE runner_id=$1 AND model_id=$2)",
        params![runner.to_string(), model], |r| r.get(0))?)
}

pub(super) fn claude_ticket_ready(db: &Connection, task: &Ticket, runner: RunnerId) -> Result<bool> {
    if !claude_runner_ready(db, runner)? { return Ok(false); }
    let available = claude_models(db, runner)?;
    if let Some(models) = ticket(db, task.id)? {
        return Ok([models.implementer, models.reviewer, models.supervisor, models.memorizer]
            .into_iter().flatten().filter(|m| m.access_id == CLAUDE_AGENT_ACCESS)
            .all(|m| available.contains(&m.model_id)));
    }
    Ok(available.contains(&super::relational::load_project(db, task.project_id)?.profile.model_id))
}

pub(super) fn ticket_requires_local(db: &Connection, task: &Ticket) -> Result<bool> {
    if let Some(models) = ticket(db, task.id)? {
        return Ok([models.implementer, models.reviewer, models.supervisor, models.memorizer]
            .into_iter().flatten().any(|m| m.access_id == CLAUDE_AGENT_ACCESS));
    }
    Ok(super::relational::load_project(db, task.project_id)?.profile.provider_id == CLAUDE_AGENT_ACCESS)
}

fn clear_role_accesses(roles: &mut RoleModels, alias: &str) -> bool {
    let mut changed = false;
    for model in [&mut roles.orchestrator, &mut roles.implementer, &mut roles.supervisor, &mut roles.memorizer, &mut roles.merger, &mut roles.reviewer] {
        if model.as_ref().is_some_and(|m| m.access_id == alias) {
            *model = None;
            changed = true;
        }
    }
    changed
}

fn role(roles: &RoleModels, role: &str) -> Option<ModelSelection> {
    match role {
        "orchestrator" | "orchestrator-question" | "orchestrator-memory" => {
            roles.orchestrator.clone()
        }
        "supervisor" => roles.supervisor.clone(),
        "reviewer" => roles.reviewer.clone(),
        "memorizer" => roles.memorizer.clone(),
        MERGER_ROLE => roles.merger.clone(),
        _ => roles.implementer.clone(),
    }
}

fn resolve(
    factory: &FactoryModelSettings,
    project: &RoleModels,
    name: &str,
) -> Option<ModelSelection> {
    role(project, name)
        .or_else(|| role(&factory.roles, name))
        .or_else(|| factory.default_model.clone())
}

pub(super) fn role_selection(
    db: &Connection,
    id: ProjectId,
    name: &str,
) -> Result<Option<ModelSelection>> {
    let Some(factory) = factory(db)? else {
        return Ok(None);
    };
    if factory.default_model.is_none() {
        return Err(StoreError::Invalid(
            "OpenCode zuerst in der Factory einrichten",
        ));
    }
    Ok(resolve(&factory, &project(db, id)?.roles, name))
}

pub(super) fn apply(profile: &mut ExecutionProfile, selection: &ModelSelection) {
    profile.provider_id = selection.access_id.clone();
    profile.model_id = selection.model_id.clone();
}

pub(super) fn for_task(
    db: &Connection,
    id: TicketId,
    project_id: ProjectId,
    choice: Option<&Option<ModelSelection>>,
    draft: bool,
) -> Result<Option<TaskModels>> {
    let previous = ticket(db, id)?;
    let chosen = choice.cloned().unwrap_or_else(|| {
        previous
            .as_ref()
            .and_then(|m| m.implementer_override.clone())
    });
    let Some(factory) = factory(db)? else {
        if chosen.is_some() {
            return Err(StoreError::Invalid(
                "OpenCode zuerst in der Factory einrichten",
            ));
        }
        return Ok(None);
    };
    if let Some(model) = &chosen {
        check_selection(&factory, model)?;
    }
    if draft {
        return Ok(Some(TaskModels {
            implementer_override: chosen,
            orchestrator: None,
            implementer: None,
            reviewer: None,
            supervisor: None,
            memorizer: None,
        }));
    }
    if factory.default_model.is_none() {
        return Err(StoreError::Invalid(
            "OpenCode zuerst in der Factory einrichten",
        ));
    }
    let roles = project(db, project_id)?.roles;
    let required = |selection: Option<ModelSelection>| {
        selection.ok_or(StoreError::Invalid(
            "OpenCode zuerst in der Factory einrichten",
        ))
    };
    let orchestrator = required(resolve(&factory, &roles, "orchestrator"))?;
    let implementer = required(
        chosen
            .clone()
            .or_else(|| resolve(&factory, &roles, "implementer")),
    )?;
    let supervisor = required(resolve(&factory, &roles, "supervisor"))?;
    let reviewer = required(resolve(&factory, &roles, "reviewer"))?;
    let memorizer = required(resolve(&factory, &roles, "memorizer"))?;
    check_selection(&factory, &orchestrator)?;
    check_selection(&factory, &implementer)?;
    check_selection(&factory, &supervisor)?;
    check_selection(&factory, &reviewer)?;
    check_selection(&factory, &memorizer)?;
    Ok(Some(TaskModels {
        implementer_override: chosen,
        orchestrator: Some(orchestrator),
        implementer: Some(implementer),
        reviewer: Some(reviewer),
        supervisor: Some(supervisor),
        memorizer: Some(memorizer),
    }))
}

pub(super) fn save_ticket(db: &Connection, id: TicketId, models: &TaskModels) -> Result<()> {
    super::catalog_storage::save_task_models(db, id, models)
}

pub(super) fn require_available(db: &Connection, selection: &ModelSelection) -> Result<()> {
    let catalog = factory(db)?.ok_or(StoreError::Invalid(
        "OpenCode zuerst in der Factory einrichten",
    ))?;
    check_selection(&catalog, selection)
}

fn pin_legacy_tasks(tx: &Transaction<'_>, default: &ModelSelection) -> Result<()> {
    tx.execute(
        "INSERT INTO task_models(ticket_id,orchestrator_access_id,orchestrator_model_id,
            implementer_access_id,implementer_model_id,reviewer_access_id,reviewer_model_id,
            supervisor_access_id,supervisor_model_id,memorizer_access_id,memorizer_model_id)
        SELECT t.id,$1,$2,$1,$2,$1,$2,$1,$2,$1,$2 FROM tickets t JOIN active_projects p ON p.id=t.project_id
        WHERE t.prompt IS NOT NULL AND factory_intent_lifecycle(t.status) IN ('backlog','ready')
        AND NOT t.draft AND t.execution_command IS NULL
        AND NOT EXISTS(SELECT 1 FROM task_routing e WHERE e.ticket_id=t.id) ON CONFLICT DO NOTHING",
        params![default.access_id, default.model_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_removal_clears_project_roles_but_protects_open_intents() {
        let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
        store.enable_model_settings().unwrap();
        let access = ModelAccess {
            id: "factory-removal-test".into(), name: "Test".into(),
            models: vec!["model".into()], transports: Default::default(),
        };
        let model = store.add_connected_model_access(access.clone(), "test-credential").unwrap().unwrap();
        let project = store.create_project(CreateProject {
            logo: None,
            request_id: RequestId::new(), runner_mapping: None, key: None,
            name: "Models".into(), repository: "factory:managed".into(), base_branch: "main".into(),
        }).unwrap();
        store.set_project_models(project.id, SetProjectModels {
            request_id: RequestId::new(),
            settings: ProjectModelSettings {
                revision: Revision(0),
                roles: RoleModels { implementer: Some(model), ..Default::default() },
            },
        }).unwrap();
        let task = store.save_task(SaveTask {
            request_id: RequestId::new(), id: None, expected_revision: Revision(0),
            project_id: project.id, prompt: "Test access pin".into(),
            requested_session: None, images: vec![],
        }).unwrap();
        assert!(matches!(store.remove_model_access(&access.id), Err(StoreError::Invalid(_))));
        {
            let db = store.0.get().unwrap();
            db.execute("UPDATE tickets SET status='done' WHERE id=$1",
                [task.id.to_string()]).unwrap();
        }
        let (settings, credential) = store.remove_model_access(&access.id).unwrap();
        assert!(settings.accesses.is_empty() && settings.default_model.is_none());
        assert!(store.project_models(project.id).unwrap().roles.implementer.is_none());
        assert_eq!(credential.as_deref(), Some("test-credential"));
        assert!(store.task_models(task.id).unwrap().unwrap().implementer.is_some());
    }

    #[test]
    fn only_first_connected_access_sets_a_default_and_roles_inherit_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("factory.state");
        let store = Store::open_test(&path).unwrap();
        store.enable_model_settings().unwrap();
        let access = |id: &str, model: &str| ModelAccess {
            id: format!("factory-{id}"),
            name: id.into(),
            models: vec![model.into()],
            transports: Default::default(),
        };
        let first = store
            .add_connected_model_access(access("work", "first-model"), "credential-1")
            .unwrap()
            .expect("first access auto-selects a model");
        assert_eq!(first.access_id, "factory-work");
        assert_eq!(first.model_id, "first-model");
        assert!(store
            .add_connected_model_access(access("personal", "other-model"), "credential-2")
            .unwrap()
            .is_none());
        drop(store);
        let settings = Store::open_test(&path).unwrap().factory_models().unwrap();
        assert_eq!(settings.default_model, Some(first.clone()));
        for role in ["orchestrator", "implementer", "reviewer", "supervisor", "memorizer"] {
            assert_eq!(
                resolve(&settings, &RoleModels::default(), role),
                Some(first.clone())
            );
        }
    }
}

fn save_oauth_outcome(db: &Connection, access: &str, attempt: &str, result: &serde_json::Value) -> Result<()> {
    super::catalog_storage::save_oauth_outcome(db, access, attempt, result)
}

impl Store {
    pub(crate) fn update_model_access(&self, alias: &str, name: &str, credential: Option<&str>) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut settings = factory(&tx)?.ok_or(StoreError::NotFound)?;
        rename_model_access(&mut settings, alias, name)?;
        if let Some(credential) = credential {
            let old: String = tx.query_row("SELECT credential_id FROM model_access_bindings WHERE access_id=$1",
                [alias], |r| r.get(0)).optional()?.ok_or(StoreError::NotFound)?;
            tx.execute("UPDATE model_access_bindings SET credential_id=$2 WHERE access_id=$1",
                params![alias, credential])?;
            tx.execute("INSERT INTO model_credential_cleanup(credential_id)
                SELECT $1 WHERE NOT EXISTS(SELECT 1 FROM model_access_bindings WHERE credential_id=$1)
                ON CONFLICT DO NOTHING", [&old])?;
        }
        settings.revision.0 = settings.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
        save_factory(&tx, &settings)?;
        event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn remove_model_access(&self, alias: &str) -> Result<(FactoryModelSettings, Option<String>)> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut settings = factory(&tx)?.ok_or(StoreError::NotFound)?;
        if !settings.accesses.iter().any(|access| access.id == alias) {
            return Ok((settings, None));
        }
        let in_use: bool = tx.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM task_models m
                JOIN tickets t ON t.id=m.ticket_id
                JOIN active_projects p ON p.id=t.project_id
                WHERE factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                AND $1 IN (m.override_access_id,m.orchestrator_access_id,m.implementer_access_id,
                    m.reviewer_access_id,m.supervisor_access_id,m.memorizer_access_id)
             )",
            [alias],
            |row| row.get(0),
        )?;
        if in_use {
            return Err(StoreError::Invalid("Dieser Modellzugang wird noch von offenen Intents verwendet."));
        }
        settings.accesses.retain(|access| access.id != alias);
        if settings.default_model.as_ref().is_some_and(|model| model.access_id == alias) {
            settings.default_model = None;
        }
        clear_role_accesses(&mut settings.roles, alias);
        settings.revision.0 = settings.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
        if alias == CLAUDE_AGENT_ACCESS {
            tx.execute("UPDATE factory_model_settings SET claude_runner_id=NULL WHERE id=1", [])?;
        }
        save_factory(&tx, &settings)?;
        for (id, mut project) in super::catalog_storage::all_project_models(&tx)? {
            if clear_role_accesses(&mut project.roles, alias) {
                project.revision.0 = project.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
                super::catalog_storage::save_project_models(&tx, &id, &project)?;
                event(&tx, "models.project_changed", id, &project)?;
            }
        }
        let mut credential: Option<String> = tx.query_row(
            "DELETE FROM model_access_bindings WHERE access_id=$1 RETURNING credential_id",
            [alias],
            |row| row.get(0),
        ).optional()?;
        if let Some(id) = &credential {
            let shared = tx.query_row("SELECT EXISTS(SELECT 1 FROM model_access_bindings WHERE credential_id=$1)", [id], |r| r.get::<_, bool>(0))?;
            if shared { credential = None; }
            else { tx.execute("INSERT INTO model_credential_cleanup(credential_id) VALUES($1) ON CONFLICT DO NOTHING", [id])?; }
        }
        event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        tx.commit()?;
        Ok((settings, credential))
    }

    pub(crate) fn model_credentials_to_clean(&self) -> Result<Vec<String>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut query = db.prepare("SELECT credential_id FROM model_credential_cleanup c
            WHERE NOT EXISTS(SELECT 1 FROM model_access_bindings b WHERE b.credential_id=c.credential_id)
            ORDER BY c.rowid NULLS FIRST LIMIT 16")?;
        let ids = query.query_map([], |row| row.get(0))?.collect::<pg::Result<Vec<_>>>()?;
        Ok(ids)
    }

    pub(crate) fn finish_model_credential_cleanup(&self, id: &str) -> Result<()> {
        self.0.get().map_err(|_| StoreError::Internal)?.execute("DELETE FROM model_credential_cleanup WHERE credential_id=$1", [id])?;
        Ok(())
    }

    pub(crate) fn add_connected_model_access(
        &self,
        access: ModelAccess,
        credential: &str,
    ) -> Result<Option<ModelSelection>> {
        self.add_model_access(access, Some(credential), None)
    }

    pub(crate) fn add_oauth_access(&self, access: ModelAccess, credential: &str, attempt: &str) -> Result<Option<ModelSelection>> {
        self.add_model_access(access, Some(credential), Some(attempt))
    }

    pub(crate) fn add_opencode_free_access(&self, access: ModelAccess) -> Result<Option<ModelSelection>> {
        debug_assert_eq!(access.id, OPENCODE_FREE_ACCESS);
        self.add_model_access(access, None, None)
    }

    pub(crate) fn claude_runner_options(&self) -> Result<ClaudeRunnerOptions> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let selected = claude_runner(&db)?;
        let selected_id = selected.map(|id| id.to_string());
        let mut stmt = db.prepare("SELECT i.id,i.name,COALESCE(a.seen_ms >= $1 AND NOT i.removed,false),
                COALESCE(l.seen_ms >= $1 AND l.server_runner=0 AND c.verified_ms >= $1,false)
            FROM runner_identities i LEFT JOIN live_automatic_runners l ON l.runner_id=i.id
            LEFT JOIN automatic_runner_contacts a ON a.runner_id=i.id
            LEFT JOIN claude_runner_catalogs c ON c.runner_id=i.id
            WHERE NOT i.removed OR i.id=$2
            ORDER BY lower(i.name),i.id")?;
        let rows = stmt.query_map(params![fresh_after(), selected_id], |r| Ok((r.get::<_, String>(0)?,
            r.get::<_, String>(1)?, r.get::<_, bool>(2)?, r.get::<_, bool>(3)?)))?.collect::<pg::Result<Vec<_>>>()?;
        let mut runners = Vec::new();
        for (id, name, online, catalog_ready) in rows {
            let id = id.parse().map_err(|_| StoreError::Internal)?;
            runners.push(ClaudeRunner { id, name, online, catalog_ready: online && catalog_ready, models: claude_models(&db, id)? });
        }
        Ok(ClaudeRunnerOptions { selected, runners,
            factory_granted: FACTORY_CLAUDE_AGENT.load(std::sync::atomic::Ordering::Relaxed) })
    }

    pub(crate) fn selected_claude_runner(&self) -> Result<Option<RunnerId>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        claude_runner(&db)
    }

    pub(crate) fn observe_claude_catalog(&self, runner: RunnerId, catalog: ClaudeCatalog) -> Result<()> {
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if super::runner_identities::is_removed(&tx, runner)? { return Ok(()); }
        let key = runner.to_string();
        let was_ready = claude_catalog_ready(&tx, runner)?;
        let mut changed = false;
        match catalog {
            ClaudeCatalog::Models(mut models) if models.len() <= 256 && models.iter().all(|id| valid_claude_model_id(id)) => {
                models.sort_unstable();
                models.dedup();
                changed = claude_models(&tx, runner)? != models;
                tx.execute("INSERT INTO claude_runner_catalogs VALUES($1,$2)
                    ON CONFLICT(runner_id) DO UPDATE SET verified_ms=excluded.verified_ms",
                    params![key, super::super::unix_ms()])?;
                if changed {
                    tx.execute("DELETE FROM claude_runner_models WHERE runner_id=$1", [&key])?;
                    for model in models {
                        tx.execute("INSERT INTO claude_runner_models VALUES($1,$2)", params![key, model])?;
                    }
                    tx.execute("UPDATE factory_model_settings SET revision=revision+1 WHERE id=1 AND claude_runner_id=$1", [&key])?;
                }
            }
            _ => { tx.execute("UPDATE claude_runner_catalogs SET verified_ms=0 WHERE runner_id=$1 AND verified_ms<>0", [&key])?; }
        }
        // A saved provider can precede its first real catalogue (e.g. consent
        // takes effect only for newly started OpenCode processes).
        let selected = claude_runner(&tx)?;
        let eligible = selected.is_none() && local_runner(&tx, runner)?
            && claude_catalog_ready(&tx, runner)? && !claude_models(&tx, runner)?.is_empty();
        if eligible {
            if let Some(mut settings) = factory(&tx)?.filter(|settings|
                bind_pending_claude_catalog(settings, selected, eligible)) {
                tx.execute("UPDATE factory_model_settings SET claude_runner_id=$1 WHERE id=1", [&key])?;
                settings.revision.0 = settings.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
                save_factory(&tx, &settings)?;
                settings.accesses.iter_mut().find(|access| access.id == CLAUDE_AGENT_ACCESS)
                    .ok_or(StoreError::Internal)?.models = claude_models(&tx, runner)?;
                event(&tx, "models.factory_changed", "factory".into(), &settings)?;
                changed = true;
            }
        }
        let ready_changed = was_ready != claude_catalog_ready(&tx, runner)?;
        if changed || ready_changed {
            tx.execute("INSERT INTO background_work(kind,project_id)
                SELECT kind,id FROM active_projects CROSS JOIN (VALUES('orchestration'),('desktop')) work(kind)
                ON CONFLICT(kind,project_id) DO UPDATE SET revision=excluded.revision,ready_ms=0",[])?;
        }
        tx.commit()?;
        if changed || ready_changed { self.wake_scheduler(); }
        Ok(())
    }

    pub(crate) fn save_claude_agent_access(&self, name: String, runner: Option<RunnerId>) -> Result<()> {
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut settings = factory(&tx)?.ok_or(StoreError::Internal)?;
        let current_runner = claude_runner(&tx)?;
        let runner = runner.or(current_runner);
        if current_runner == runner && settings.accesses.iter().any(|a| a.id == CLAUDE_AGENT_ACCESS && a.name == name) {
            return Ok(());
        }
        if let Some(runner) = runner.filter(|runner| current_runner != Some(*runner)) {
            if !local_runner(&tx, runner)? || !claude_catalog_ready(&tx, runner)? || claude_models(&tx, runner)?.is_empty() {
                return Err(StoreError::Invalid("Der gewählte lokale Runner meldet keine Claude-Agent-Modelle."));
            }
        }
        let exists = settings.accesses.iter().any(|a| a.id == CLAUDE_AGENT_ACCESS);
        if settings.accesses.iter().any(|a| a.id != CLAUDE_AGENT_ACCESS && a.name.trim().to_lowercase() == name.to_lowercase())
            || (!exists && settings.accesses.len() >= 64) {
            return Err(StoreError::WorkConflict);
        }
        let models = runner.map(|runner| claude_models(&tx, runner)).transpose()?.unwrap_or_default();
        if let Some(access) = settings.accesses.iter_mut().find(|a| a.id == CLAUDE_AGENT_ACCESS) {
            access.name = name;
            access.models = models;
        } else {
            settings.accesses.push(ModelAccess { id: CLAUDE_AGENT_ACCESS.into(), name, models, transports: Default::default() });
        }
        settings.revision.0 = settings.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
        save_factory(&tx, &settings)?;
        tx.execute("UPDATE factory_model_settings SET claude_runner_id=$1 WHERE id=1", [runner.map(|runner| runner.to_string())])?;
        event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        tx.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    fn add_model_access(
        &self,
        access: ModelAccess,
        credential: Option<&str>,
        attempt: Option<&str>,
    ) -> Result<Option<ModelSelection>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut settings = factory(&tx)?.ok_or(StoreError::Internal)?;
        if settings.accesses.len() >= 64
            || settings.accesses.iter().any(|a| {
                a.id == access.id || a.name.trim().to_lowercase() == access.name.to_lowercase()
            })
        {
            return Err(StoreError::WorkConflict);
        }
        let already_connected = settings.accesses.iter().any(|a| a.id == OPENCODE_FREE_ACCESS)
            || tx.query_row("SELECT EXISTS(SELECT 1 FROM model_access_bindings)", [], |r| r.get::<_, bool>(0))?;
        let automatic_default = if access.id != CLAUDE_AGENT_ACCESS && !already_connected && settings.default_model.is_none() {
            access.models.first().map(|model_id| ModelSelection {
                access_id: access.id.clone(),
                model_id: model_id.clone(),
            })
        } else {
            None
        };
        if let Some(default) = &automatic_default {
            settings.default_model = Some(default.clone());
            pin_legacy_tasks(&tx, default)?;
        }
        if let Some(credential) = credential {
            tx.execute(
                "INSERT INTO model_access_bindings(access_id,credential_id) VALUES($1,$2)",
                params![access.id, credential],
            )?;
        }
        settings.revision.0 = settings
            .revision
            .0
            .checked_add(1)
            .ok_or(StoreError::Internal)?;
        event(&tx, "models.access_bound", access.id.clone(), &access)?;
        if let Some(attempt) = attempt {
            save_oauth_outcome(&tx, &access.id, attempt, &serde_json::json!({"connected":true, "automatic_default":automatic_default}))?;
        }
        settings.accesses.push(access);
        if automatic_default.is_some() {
            event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        }
        save_factory(&tx, &settings)?;
        tx.commit()?;
        Ok(automatic_default)
    }
    pub fn enable_model_settings(&self) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        super::catalog_storage::enable_factory_models(&db)
    }
    pub(crate) fn model_binding(&self, alias: &str) -> Result<Option<String>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Ok(db
            .query_row(
                "SELECT credential_id FROM model_access_bindings WHERE access_id=$1",
                [alias],
                |row| row.get(0),
            )
            .optional()?)
    }
    pub(crate) fn model_bindings(&self) -> Result<HashSet<String>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let mut statement = db.prepare("SELECT access_id FROM model_access_bindings")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<pg::Result<_>>()?)
    }

    pub(crate) fn bind_model_access(
        &self,
        alias: &str,
        credential: &str,
        previous: Option<&str>,
        attempt: &str,
    ) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !factory(&tx)?
            .is_some_and(|catalog| catalog.accesses.iter().any(|access| access.id == alias))
        {
            return Err(StoreError::NotFound);
        }
        let changed = if let Some(previous) = previous {
            tx.execute("UPDATE model_access_bindings SET credential_id=$2 WHERE access_id=$1 AND credential_id=$3
                AND NOT EXISTS(SELECT 1 FROM model_access_bindings other WHERE other.credential_id=$2 AND other.access_id<>$1)",
                params![alias, credential, previous])?
        } else {
            tx.execute("INSERT INTO model_access_bindings(access_id,credential_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                params![alias, credential])?
        };
        if changed != 1 {
            return Err(StoreError::WorkConflict);
        }
        event(
            &tx,
            "models.access_bound",
            alias.into(),
            &serde_json::json!({"access_id":alias}),
        )?;
        save_oauth_outcome(&tx, alias, attempt, &serde_json::json!({"connected":true}))?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn begin_oauth_completion(&self, access: &str, attempt: &str) -> Result<bool> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        Ok(db.execute("INSERT INTO model_oauth_completions(access_id,attempt_id,created_ms) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            params![access, attempt, super::super::unix_ms()])? == 1)
    }

    pub(crate) fn oauth_completion(&self, access: &str, attempt: &str) -> Result<Option<Option<serde_json::Value>>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        super::catalog_storage::load_oauth_outcome(&db, access, attempt)
    }

    pub(crate) fn record_oauth_outcome(&self, access: &str, attempt: &str, result: &serde_json::Value) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        db.execute("INSERT INTO model_oauth_completions(access_id,attempt_id,created_ms) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            params![access, attempt, super::super::unix_ms()])?;
        save_oauth_outcome(&db, access, attempt, result)
    }

    pub fn factory_models(&self) -> Result<FactoryModelSettings> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Ok(factory(&db)?.unwrap_or(FactoryModelSettings {
            revision: Revision(0),
            default_model: None,
            roles: RoleModels::default(),
            accesses: vec![],
        }))
    }

    pub(crate) fn model_usage_inputs(&self) -> Result<(FactoryModelSettings,std::collections::BTreeMap<String,String>)> {
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let settings=factory(&db)?.unwrap_or(FactoryModelSettings {
            revision:Revision(0),default_model:None,roles:RoleModels::default(),accesses:vec![],
        });
        let mut statement=db.prepare("SELECT access_id,credential_id FROM model_access_bindings")?;
        let bindings=statement.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
            .collect::<pg::Result<_>>()?;
        Ok((settings,bindings))
    }

    pub fn set_factory_models(&self, body: SetFactoryModels) -> Result<FactoryModelSettings> {
        self.mutate(body.request_id, "models.factory", &body,
            |tx| Self::set_factory_models_in(tx,&body))
    }
    pub(super) fn set_factory_models_in(tx: &Transaction<'_>, body: &SetFactoryModels) -> Result<FactoryModelSettings> {
            let previous = factory(tx)?;
            let mut next = body.settings.clone();
            let revision = previous.as_ref().map_or(Revision(0), |v| v.revision);
            if next.revision != revision { return Err(StoreError::RevisionConflict(revision)); }
            let mut ids = HashSet::new();
            let mut names = HashSet::new();
            let free_access = |settings: &FactoryModelSettings| {
                settings.accesses.iter().find(|a| a.id == OPENCODE_FREE_ACCESS).cloned()
            };
            if free_access(&next) != previous.as_ref().and_then(free_access) {
                return Err(StoreError::Invalid("Den kostenlosen OpenCode-Zugang über Modell-Anbieter verwalten."));
            }
            let claude_access = |settings: &FactoryModelSettings| {
                settings.accesses.iter().find(|a| a.id == CLAUDE_AGENT_ACCESS).cloned()
            };
            if claude_access(&next) != previous.as_ref().and_then(claude_access) {
                return Err(StoreError::Invalid("Claude Agent über Modell-Anbieter verwalten."));
            }
            if next.accesses.len() > 64 { return Err(StoreError::Invalid("Zu viele Modellzugänge")); }
            for access in &next.accesses {
                if !(matches!(access.id.as_str(), OPENCODE_FREE_ACCESS | CLAUDE_AGENT_ACCESS) || access.id.strip_prefix("factory-").is_some_and(|id|
                    !id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')))
                    || !ids.insert(&access.id) || !names.insert(access.name.trim().to_lowercase())
                    || !super::super::valid_text(&access.name, 120) || access.models.len() > 256
                {
                    return Err(StoreError::Invalid("Ungültiger oder doppelter Modellzugang"));
                }
                let mut models = HashSet::new();
                if access.models.iter().any(|m| !super::super::valid_text(m, 200) || !models.insert(m)) {
                    return Err(StoreError::Invalid("Ungültige oder doppelte Modell-ID"));
                }
            }
            if let Some(model) = &next.default_model { check_selection(&next, model)?; }
            check_roles(&next, &next.roles, previous.as_ref().map(|s| &s.roles))?;
            check_factory_claude_agent(next.default_model.as_ref(), next.roles.merger.as_ref(),
                (previous.as_ref().and_then(|s| s.default_model.as_ref()),
                    previous.as_ref().and_then(|s| s.roles.merger.as_ref())),
                FACTORY_CLAUDE_AGENT.load(std::sync::atomic::Ordering::Relaxed))?;
            next.revision.0 = revision.0.checked_add(1).ok_or(StoreError::Internal)?;
            save_factory(tx, &next)?;
            // Unassigned legacy tasks used to be admitted without an explicit model.
            // Pin the first available default once; never rewrite an existing pin.
            if let Some(default) = &next.default_model {
                if previous.as_ref().is_none_or(|v| v.default_model.is_none()) {
                    pin_legacy_tasks(tx, default)?;
                }
            }
            event(tx, "models.factory_changed", "factory".into(), &next)?;
            Ok(next)
    }

    pub fn project_models(&self, id: ProjectId) -> Result<ProjectModelSettings> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        verify_project(&db, id)?;
        project(&db, id)
    }

    pub fn set_project_models(
        &self,
        id: ProjectId,
        body: SetProjectModels,
    ) -> Result<ProjectModelSettings> {
        self.mutate(
            body.request_id,
            &format!("models.project/{id}"),
            &body,
            |tx| {
                verify_project(tx, id)?;
                let original = project(tx, id)?;
                let mut next = body.settings.clone();
                if next.revision != original.revision {
                    return Err(StoreError::RevisionConflict(original.revision));
                }
                let factory = factory(tx)?.ok_or(StoreError::Invalid(
                    "OpenCode zuerst in der Factory einrichten",
                ))?;
                check_roles(&factory, &next.roles, Some(&original.roles))?;
                check_factory_claude_agent(None, next.roles.merger.as_ref(), (None, original.roles.merger.as_ref()),
                    FACTORY_CLAUDE_AGENT.load(std::sync::atomic::Ordering::Relaxed))?;
                next.revision.0 = original
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                super::catalog_storage::save_project_models(tx, &id.to_string(), &next)?;
                event(tx, "models.project_changed", id.to_string(), &next)?;
                Ok(next)
            },
        )
    }

    pub fn task_models(&self, id: TicketId) -> Result<Option<TaskModels>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM tickets WHERE id=$1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        ticket(&db, id)
    }
}
