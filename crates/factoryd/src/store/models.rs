use super::*;
use factory_protocol::models::*;
use std::collections::HashSet;
mod claude_catalog;
mod task_selection;
#[path = "models/reasoning.rs"]
mod reasoning;
pub(super) use reasoning::for_command as command_reasoning;
pub(super) use reasoning::for_role as reasoning_for_role;

fn rename_model_access(settings: &mut FactoryModelSettings, alias: &str, name: &str) -> Result<()> {
    if !crate::valid_text(name, 120) {
        return Err(StoreError::Invalid("Ungültiger Name für den Modellzugang."));
    }
    if settings
        .accesses
        .iter()
        .any(|a| a.id != alias && a.name.trim().to_lowercase() == name.to_lowercase())
    {
        return Err(StoreError::Invalid("Dieser Name ist bereits vergeben."));
    }
    settings
        .accesses
        .iter_mut()
        .find(|a| a.id == alias)
        .ok_or(StoreError::NotFound)?
        .name = name.into();
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/models/support/stateless_provider_rename_preserves_models_and_defaults_and_rejects_duplicate_names.rs"));

pub(super) fn factory(db: &Connection) -> Result<Option<FactoryModelSettings>> {
    let mut settings = super::catalog_storage::load_factory_models(db)?;
    if let Some(access) = settings
        .as_mut()
        .and_then(|s| s.accesses.iter_mut().find(|a| a.id == CLAUDE_AGENT_ACCESS))
    {
        if let Some(runner) = claude_runner(db)? {
            access.models = claude_models(db, runner)?;
            access.details = reasoning::claude_details(db, runner)?;
        }
    }
    Ok(settings)
}

fn save_factory(tx: &Transaction<'_>, settings: &FactoryModelSettings) -> Result<()> {
    let mut stored = settings.clone();
    if let Some(access) = stored
        .accesses
        .iter_mut()
        .find(|a| a.id == CLAUDE_AGENT_ACCESS)
    {
        access.models.clear(); // The bound runner's catalog is the sole source of IDs.
        access.details.clear();
    }
    super::catalog_storage::save_factory_models(tx, &stored)?;
    notify_catalog_changed(tx)
}

fn notify_catalog_changed(tx: &Transaction<'_>) -> Result<()> {
    // Existing PostgreSQL transport: delivered only on commit, never on rollback.
    tx.query_row(
        "SELECT pg_notify('factory_events',
        (current_schemas(false))[array_length(current_schemas(false),1)] || ':models')",
        [],
        |_| Ok(()),
    )?;
    Ok(())
}

fn notify_credential_cleanup(tx: &Transaction<'_>) -> Result<()> {
    tx.query_row("SELECT pg_notify('factory_background',
        (current_schemas(false))[array_length(current_schemas(false),1)] || ':model-credential-cleanup')",[],|_|Ok(()))?;
    Ok(())
}

fn claude_models(db: &Connection, runner: RunnerId) -> Result<Vec<String>> {
    let mut stmt = db.prepare("SELECT model_id FROM claude_runner_models WHERE runner_id=$1 ORDER BY model_id COLLATE \"C\"")?;
    Ok(stmt
        .query_map([runner.to_string()], |row| row.get(0))?
        .collect::<pg::Result<Vec<_>>>()?)
}

fn claude_runner(db: &Connection) -> Result<Option<RunnerId>> {
    db.query_row(
        "SELECT claude_runner_id FROM factory_model_settings WHERE id=1",
        [],
        |r| r.get::<_, Option<String>>(0),
    )
    .optional()?
    .flatten()
    .map(|id| id.parse().map_err(|_| StoreError::Internal))
    .transpose()
}

fn bind_pending_claude_catalog(
    settings: &FactoryModelSettings,
    selected: Option<RunnerId>,
    eligible: bool,
) -> bool {
    selected.is_none()
        && eligible
        && settings
            .accesses
            .iter()
            .any(|access| access.id == CLAUDE_AGENT_ACCESS)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/models/support/stateless_claude_pending_provider_binds_only_its_first_eligible_catalog.rs"));

pub(super) fn fresh_after() -> u64 {
    super::super::unix_ms().saturating_sub(RUNNER_LEASE_MS)
}

fn claude_catalog_ready(db: &Connection, runner: RunnerId) -> Result<bool> {
    // Catalogue observations are facts, not heartbeat leases. Runner readiness
    // remains independently bounded by live_automatic_runners.seen_ms.
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM claude_runner_catalogs WHERE runner_id=$1 AND verified_ms > 0)",
        [runner.to_string()], |r| r.get(0))?)
}

fn project(db: &Connection, id: ProjectId) -> Result<ProjectModelSettings> {
    Ok(
        super::catalog_storage::load_project_models(db, id)?.unwrap_or(ProjectModelSettings {
            revision: Revision(0),
            roles: RoleModels::default(),
            reasoning: Default::default(),
        }),
    )
}

pub(super) fn ticket(db: &Connection, id: TicketId) -> Result<Option<TaskModels>> {
    super::catalog_storage::load_task_models(db, id)
}

pub(super) fn for_command(db: &Connection, command: &RunnerCommand) -> Result<Option<TaskModels>> {
    let ticket = db
        .query_row(
                "SELECT t.id FROM stream_tickets st JOIN tickets t ON t.id=st.ticket_id
         JOIN task_models m ON m.ticket_id=t.id WHERE st.stream_id=$1
         AND (t.execution_command=$2 OR EXISTS(
              SELECT 1 FROM validations v WHERE v.ticket_id=t.id AND v.source_id=$2 AND v.retired=0))
          LIMIT 1",
            params![command.stream_id.to_string(), command.id.to_string()],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    ticket
        .map(|id| {
            super::catalog_storage::load_task_models(
                db,
                id.parse().map_err(|_| StoreError::Internal)?,
            )
        })
        .transpose()
        .map(Option::flatten)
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

fn check_roles(
    catalog: &FactoryModelSettings,
    roles: &RoleModels,
    previous: Option<&RoleModels>,
) -> Result<()> {
    for role in [
        "orchestrator",
        "implementer",
        "supervisor",
        "memorizer",
        MERGER_ROLE,
        "reviewer",
    ] {
        let Some(model) = self::role(roles, role) else {
            continue;
        };
        // A catalog update must not force a change to an unrelated role setting.
        if model.access_id == CLAUDE_AGENT_ACCESS
            && previous.and_then(|r| self::role(r, role)) == Some(model.clone())
        {
            continue;
        }
        check_selection(catalog, &model)?;
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/models/support/claude_agent_serves_every_role_and_the_default.rs"
));

pub(super) fn local_runner(db: &Connection, runner: RunnerId) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM live_automatic_runners WHERE runner_id=$1
        AND server_runner=0 AND seen_ms >= $2)",
        params![
            runner.to_string(),
            super::super::unix_ms().saturating_sub(RUNNER_LEASE_MS)
        ],
        |r| r.get(0),
    )?)
}

static FACTORY_CLAUDE_AGENT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Set once at startup when factoryd runs its own OpenCode with a Claude Code login.
pub fn enable_factory_claude_agent() {
    FACTORY_CLAUDE_AGENT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Merger and the default model also run in the Factory's own OpenCode.
fn check_factory_claude_agent(
    default: Option<&ModelSelection>,
    merger: Option<&ModelSelection>,
    previous: (Option<&ModelSelection>, Option<&ModelSelection>),
    enabled: bool,
) -> Result<()> {
    let added = |next: Option<&ModelSelection>, old: Option<&ModelSelection>| {
        next.is_some_and(|m| m.access_id == CLAUDE_AGENT_ACCESS) && next != old
    };
    if !enabled && (added(default, previous.0) || added(merger, previous.1)) {
        return Err(StoreError::Invalid(
            "Claude Agent als Merger oder Standardmodell: factoryd lokal mit --claude-agent-config-dir starten"));
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/models/support/factory_claude_agent_requires_the_local_login_flag.rs"
));

pub(super) fn require_runner(db: &Connection, runner: RunnerId, provider: &str) -> Result<()> {
    // The Factory's own Merger uses its OpenCode, not a Runner's catalog.
    if runner == super::factory_merger::actor() {
        return Ok(());
    }
    if provider == CLAUDE_AGENT_ACCESS && !claude_runner_ready(db, runner)? {
        return Err(StoreError::Invalid("Claude Agent benötigt einen freigegebenen lokalen Runner mit erreichbarem OpenCode-Modellkatalog."));
    }
    Ok(())
}

pub(super) fn claude_runner_ready(db: &Connection, runner: RunnerId) -> Result<bool> {
    // The selected runner supplies the public catalogue; it is not an exclusive
    // execution assignment. Each runner proves its own consent through its catalogue.
    Ok(claude_runner_available(
        claude_runner(db)?.is_some(),
        local_runner(db, runner)?,
        claude_catalog_ready(db, runner)?,
    ))
}

fn claude_runner_available(access: bool, local: bool, catalog_ready: bool) -> bool {
    access && local && catalog_ready
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/models/support/stateless_claude_all_configured_runners_can_execute_not_only_the_catalogue_source.rs"));

pub(super) fn claude_model_ready(db: &Connection, runner: RunnerId, model: &str) -> Result<bool> {
    Ok(claude_runner_ready(db, runner)?
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM claude_runner_models WHERE runner_id=$1 AND model_id=$2)",
            params![runner.to_string(), model],
            |r| r.get(0),
        )?)
}

pub(super) fn claude_ticket_ready(
    db: &Connection,
    task: &Ticket,
    runner: RunnerId,
) -> Result<bool> {
    if !claude_runner_ready(db, runner)? {
        return Ok(false);
    }
    let available = claude_models(db, runner)?;
    if let Some(models) = ticket(db, task.id)? {
        return Ok([
            models.implementer,
            models.reviewer,
            models.supervisor,
            models.memorizer,
        ]
        .into_iter()
        .flatten()
        .filter(|m| m.access_id == CLAUDE_AGENT_ACCESS)
        .all(|m| available.contains(&m.model_id)));
    }
    Ok(available.contains(
        &super::relational::load_project(db, task.project_id)?
            .profile
            .model_id,
    ))
}

pub(super) fn ticket_requires_local(db: &Connection, task: &Ticket) -> Result<bool> {
    if let Some(models) = ticket(db, task.id)? {
        return Ok([
            models.implementer,
            models.reviewer,
            models.supervisor,
            models.memorizer,
        ]
        .into_iter()
        .flatten()
        .any(|m| m.access_id == CLAUDE_AGENT_ACCESS));
    }
    Ok(super::relational::load_project(db, task.project_id)?
        .profile
        .provider_id
        == CLAUDE_AGENT_ACCESS)
}

fn clear_role_accesses(roles: &mut RoleModels, alias: &str) -> bool {
    let mut changed = false;
    for model in [
        &mut roles.orchestrator,
        &mut roles.implementer,
        &mut roles.supervisor,
        &mut roles.memorizer,
        &mut roles.merger,
        &mut roles.reviewer,
    ] {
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
    reasoning_choice: Option<&Reasoning>,
    draft: bool,
) -> Result<Option<TaskModels>> {
    let previous = ticket(db, id)?;
    let reasoning_override = reasoning_choice.cloned().unwrap_or_else(|| {
        previous
            .as_ref()
            .and_then(|previous| previous.reasoning.get("override").cloned())
            .unwrap_or_default()
    });
    if reasoning_override
        .variant()
        .is_some_and(|id| !crate::valid_text(id, 200))
    {
        return Err(StoreError::Invalid("Invalid reasoning variant"));
    }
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
            reasoning: std::collections::BTreeMap::from([("override".into(), reasoning_override)]),
        }));
    }
    if factory.default_model.is_none() {
        return Err(StoreError::Invalid(
            "OpenCode zuerst in der Factory einrichten",
        ));
    }
    let project = project(db, project_id)?;
    let roles = &project.roles;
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
    let mut reasoning =
        std::collections::BTreeMap::from([("override".into(), reasoning_override.clone())]);
    for (role, model) in [
        ("orchestrator", &orchestrator),
        ("implementer", &implementer),
        ("reviewer", &reviewer),
        ("supervisor", &supervisor),
        ("memorizer", &memorizer),
    ] {
        let preference = if role == "implementer" {
            &reasoning_override
        } else {
            &Reasoning::Inherit
        };
        reasoning.insert(
            role.into(),
            reasoning::effective(&factory, &project, role, model, preference),
        );
    }
    Ok(Some(TaskModels {
        implementer_override: chosen,
        orchestrator: Some(orchestrator),
        implementer: Some(implementer),
        reviewer: Some(reviewer),
        supervisor: Some(supervisor),
        memorizer: Some(memorizer),
        reasoning,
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
#[path = "../../tests/unit/store/models/tests.rs"]
mod tests;

fn save_oauth_outcome(
    db: &Connection,
    access: &str,
    attempt: &str,
    result: &serde_json::Value,
) -> Result<()> {
    super::catalog_storage::save_oauth_outcome(db, access, attempt, result)
}

mod claude_reads;

impl Store {
    pub fn factory_models(&self) -> Result<FactoryModelSettings> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(factory(&db)?.unwrap_or(FactoryModelSettings {
            revision: Revision(0),
            default_model: None,
            roles: RoleModels::default(),
            accesses: vec![],
            reasoning: Default::default(),
        }))
    }

    pub(crate) fn model_usage_inputs(
        &self,
    ) -> Result<(
        FactoryModelSettings,
        std::collections::BTreeMap<String, String>,
    )> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let settings = factory(&db)?.unwrap_or(FactoryModelSettings {
            revision: Revision(0),
            default_model: None,
            roles: RoleModels::default(),
            accesses: vec![],
            reasoning: Default::default(),
        });
        let mut statement =
            db.prepare("SELECT access_id,credential_id FROM model_access_bindings")?;
        let bindings = statement
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<_>>()?;
        Ok((settings, bindings))
    }

    pub fn set_factory_models(&self, body: SetFactoryModels) -> Result<FactoryModelSettings> {
        self.mutate(body.request_id, "models.factory", &body, |tx| {
            Self::set_factory_models_in(tx, &body)
        })
    }
    pub(super) fn set_factory_models_in(
        tx: &Transaction<'_>,
        body: &SetFactoryModels,
    ) -> Result<FactoryModelSettings> {
        let previous = factory(tx)?;
        let mut next = body.settings.clone();
        reasoning::validate(&next.reasoning, true)?;
        for access in &mut next.accesses {
            access.details = previous
                .as_ref()
                .and_then(|settings| {
                    settings
                        .accesses
                        .iter()
                        .find(|previous| previous.id == access.id)
                })
                .map(|previous| {
                    previous
                        .details
                        .iter()
                        .filter(|(id, _)| access.models.contains(id))
                        .map(|(id, details)| (id.clone(), details.clone()))
                        .collect()
                })
                .unwrap_or_default();
        }
        let revision = previous.as_ref().map_or(Revision(0), |v| v.revision);
        if next.revision != revision {
            return Err(StoreError::RevisionConflict(revision));
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let free_access = |settings: &FactoryModelSettings| {
            settings
                .accesses
                .iter()
                .find(|a| a.id == OPENCODE_FREE_ACCESS)
                .cloned()
        };
        if free_access(&next) != previous.as_ref().and_then(free_access) {
            return Err(StoreError::Invalid(
                "Den kostenlosen OpenCode-Zugang über Modell-Anbieter verwalten.",
            ));
        }
        let claude_access = |settings: &FactoryModelSettings| {
            settings
                .accesses
                .iter()
                .find(|a| a.id == CLAUDE_AGENT_ACCESS)
                .cloned()
        };
        if claude_access(&next) != previous.as_ref().and_then(claude_access) {
            return Err(StoreError::Invalid(
                "Claude Agent über Modell-Anbieter verwalten.",
            ));
        }
        if next.accesses.len() > 64 {
            return Err(StoreError::Invalid("Zu viele Modellzugänge"));
        }
        for access in &next.accesses {
            if !(matches!(
                access.id.as_str(),
                OPENCODE_FREE_ACCESS | CLAUDE_AGENT_ACCESS
            ) || access.id.strip_prefix("factory-").is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 80
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })) || !ids.insert(&access.id)
                || !names.insert(access.name.trim().to_lowercase())
                || !super::super::valid_text(&access.name, 120)
                || access.models.len() > 256
            {
                return Err(StoreError::Invalid(
                    "Ungültiger oder doppelter Modellzugang",
                ));
            }
            let mut models = HashSet::new();
            if access
                .models
                .iter()
                .any(|m| !super::super::valid_text(m, 200) || !models.insert(m))
            {
                return Err(StoreError::Invalid("Ungültige oder doppelte Modell-ID"));
            }
        }
        if let Some(model) = &next.default_model {
            check_selection(&next, model)?;
        }
        check_roles(&next, &next.roles, previous.as_ref().map(|s| &s.roles))?;
        check_factory_claude_agent(
            next.default_model.as_ref(),
            next.roles.merger.as_ref(),
            (
                previous.as_ref().and_then(|s| s.default_model.as_ref()),
                previous.as_ref().and_then(|s| s.roles.merger.as_ref()),
            ),
            FACTORY_CLAUDE_AGENT.load(std::sync::atomic::Ordering::Relaxed),
        )?;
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
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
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
                reasoning::validate(&next.reasoning, false)?;
                if next.revision != original.revision {
                    return Err(StoreError::RevisionConflict(original.revision));
                }
                let factory = factory(tx)?.ok_or(StoreError::Invalid(
                    "OpenCode zuerst in der Factory einrichten",
                ))?;
                check_roles(&factory, &next.roles, Some(&original.roles))?;
                check_factory_claude_agent(
                    None,
                    next.roles.merger.as_ref(),
                    (None, original.roles.merger.as_ref()),
                    FACTORY_CLAUDE_AGENT.load(std::sync::atomic::Ordering::Relaxed),
                )?;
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
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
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

mod access;
