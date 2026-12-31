use super::*;
use factory_protocol::models::{ModelDetails, ReasoningPreferences};
use std::collections::BTreeMap;

pub(super) fn claude_details(
    db: &Connection,
    runner: RunnerId,
) -> Result<BTreeMap<String, ModelDetails>> {
    let mut details = db
        .prepare(
            "SELECT model_id,name FROM claude_model_details WHERE runner_id=$1 ORDER BY model_id",
        )?
        .query_map([runner.to_string()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                ModelDetails {
                    name: row.get(1)?,
                    variants: Vec::new(),
                },
            ))
        })?
        .collect::<pg::Result<BTreeMap<_, _>>>()?;
    for row in db.prepare("SELECT model_id,variant FROM claude_reasoning_variants WHERE runner_id=$1 ORDER BY model_id,position")?
        .query_map([runner.to_string()],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?)))? {
        let (id, variant) = row?;
        if let Some(model) = details.get_mut(&id) { model.variants.push(variant); }
    }
    Ok(details)
}

pub(super) fn save_claude_details(
    db: &Connection,
    runner: RunnerId,
    details: &BTreeMap<String, ModelDetails>,
) -> Result<()> {
    db.execute(
        "DELETE FROM claude_model_details WHERE runner_id=$1",
        [runner.to_string()],
    )?;
    for (id, model) in details {
        db.execute(
            "INSERT INTO claude_model_details(runner_id,model_id,name) VALUES($1,$2,$3)",
            params![runner.to_string(), id, model.name],
        )?;
        for (position, variant) in model.variants.iter().enumerate() {
            db.execute("INSERT INTO claude_reasoning_variants(runner_id,model_id,position,variant) VALUES($1,$2,$3,$4)",
                params![runner.to_string(),id,position,variant])?;
        }
    }
    Ok(())
}

pub(super) fn normalize(
    catalog: &FactoryModelSettings,
    model: &ModelSelection,
    value: Reasoning,
) -> Reasoning {
    let details = catalog
        .accesses
        .iter()
        .find(|access| access.id == model.access_id)
        .and_then(|access| access.details.get(&model.model_id));
    match (details, value) {
        (Some(details), value) => details.normalize(value),
        (None, Reasoning::Variant { .. }) => Reasoning::ModelDefault,
        (_, value) => value,
    }
}

pub(super) fn effective(
    factory: &FactoryModelSettings,
    project: &ProjectModelSettings,
    role: &str,
    model: &ModelSelection,
    override_value: &Reasoning,
) -> Reasoning {
    let role = match role {
        "orchestrator-question" | "orchestrator-memory" => "orchestrator",
        "reviewer" | "supervisor" | "memorizer" | "merger" | "orchestrator" => role,
        _ => "implementer",
    };
    let inherited = Reasoning::Inherit;
    let value = override_value
        .resolve(project.reasoning.get(role).unwrap_or(&inherited))
        .resolve(factory.reasoning.get(role).unwrap_or(&inherited))
        .resolve(factory.reasoning.get("default").unwrap_or(&inherited))
        .resolve(&Reasoning::ModelDefault)
        .clone();
    normalize(factory, model, value)
}

pub(super) fn validate(preferences: &ReasoningPreferences, default: bool) -> Result<()> {
    for (role, value) in preferences {
        if !(matches!(
            role.as_str(),
            "orchestrator" | "implementer" | "reviewer" | "supervisor" | "memorizer" | "merger"
        ) || default && role == "default")
            || value
                .variant()
                .is_some_and(|id| !crate::valid_text(id, 200))
        {
            return Err(StoreError::Invalid("Invalid reasoning preference"));
        }
    }
    Ok(())
}

pub(in super::super) fn for_role(
    db: &Connection,
    project_id: ProjectId,
    role: &str,
    model: &ModelSelection,
    preference: &Reasoning,
) -> Result<Reasoning> {
    let Some(factory) = factory(db)? else {
        return Ok(Reasoning::ModelDefault);
    };
    effective_checked(&factory, &project(db, project_id)?, role, model, preference)
}

pub(in super::super) fn for_command(
    db: &Connection,
    project_id: ProjectId,
    key: Option<&str>,
    role: &str,
    model: &ModelSelection,
) -> Result<Option<String>> {
    let role = match role {
        "orchestrator-question" | "orchestrator-memory" => "orchestrator",
        "" => "implementer",
        other => other,
    };
    if let Some(key) = key {
        let value = db
            .query_row(
                "SELECT r.variant FROM task_reasoning r JOIN tickets t ON t.id=r.ticket_id
            WHERE t.project_id=$1 AND t.key=$2 AND r.role=$3",
                params![project_id.to_string(), key, role],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        if let Some(value) = value {
            return Ok(Reasoning::from_stored(Some(value))
                .variant()
                .map(str::to_owned));
        }
    }
    Ok(for_role(db, project_id, role, model, &Reasoning::Inherit)?
        .variant()
        .map(str::to_owned))
}

fn effective_checked(
    factory: &FactoryModelSettings,
    project: &ProjectModelSettings,
    role: &str,
    model: &ModelSelection,
    preference: &Reasoning,
) -> Result<Reasoning> {
    if preference
        .variant()
        .is_some_and(|id| !crate::valid_text(id, 200))
    {
        return Err(StoreError::Invalid("Invalid reasoning variant"));
    }
    Ok(effective(factory, project, role, model, preference))
}

impl Store {
    pub(crate) fn update_native_model_details(
        &self,
        alias: &str,
        details: BTreeMap<String, ModelDetails>,
        discover: bool,
    ) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(mut settings) = factory(&tx)? else {
            return Ok(());
        };
        let Some(access) = settings
            .accesses
            .iter_mut()
            .find(|access| access.id == alias)
        else {
            return Ok(());
        };
        if details.is_empty() {
            return Ok(());
        }
        let ids = if discover {
            details.keys().cloned().collect()
        } else {
            access.models.clone()
        };
        let details = details
            .into_iter()
            .filter(|(id, _)| ids.contains(id))
            .collect();
        if access.models == ids && access.details == details {
            return Ok(());
        }
        access.models = ids;
        access.details = details;
        settings.revision.0 = settings
            .revision
            .0
            .checked_add(1)
            .ok_or(StoreError::Internal)?;
        save_factory(&tx, &settings)?;
        event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/store/models/reasoning.rs"]
mod tests;
