use super::*;
use factory_protocol::models::{ModelDetails, ReasoningPreferences};

pub(in super::super) fn read_reasoning(
    db: &Connection,
    table: &str,
    key: &str,
    owner: &str,
) -> Result<ReasoningPreferences> {
    Ok(db
        .prepare(&format!(
            "SELECT role,variant FROM {table} WHERE {key}::text=$1 ORDER BY role"
        ))?
        .query_map([owner], |row| {
            Ok((
                row.get(0)?,
                factory_core::Reasoning::from_stored(Some(row.get(1)?)),
            ))
        })?
        .collect::<pg::Result<_>>()?)
}

pub(in super::super) fn write_reasoning(
    db: &Connection,
    table: &str,
    key: &str,
    owner: &str,
    preferences: &ReasoningPreferences,
) -> Result<()> {
    db.execute(
        &format!("DELETE FROM {table} WHERE {key}::text=$1"),
        [owner],
    )?;
    let owner_value = if key == "settings_id" {
        "$1::text::bigint"
    } else {
        "$1"
    };
    for (role, value) in preferences {
        if let Some(variant) = value.stored() {
            db.execute(
                &format!("INSERT INTO {table}({key},role,variant) VALUES({owner_value},$2,$3)"),
                params![owner, role, variant],
            )?;
        }
    }
    Ok(())
}

pub(super) fn read_details(db: &Connection, accesses: &mut [ModelAccess]) -> Result<()> {
    let rows = db
        .prepare("SELECT access_id,model_id,name FROM model_details ORDER BY access_id,model_id")?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get(2)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    for (access, model, name) in rows {
        if let Some(access) = accesses.iter_mut().find(|entry| entry.id == access) {
            access.details.insert(
                model,
                ModelDetails {
                    name,
                    variants: Vec::new(),
                },
            );
        }
    }
    let rows = db.prepare("SELECT access_id,model_id,variant FROM model_reasoning_variants ORDER BY access_id,model_id,position")?
        .query_map([], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    for (access, model, variant) in rows {
        if let Some(details) = accesses
            .iter_mut()
            .find(|entry| entry.id == access)
            .and_then(|entry| entry.details.get_mut(&model))
        {
            details.variants.push(variant);
        }
    }
    Ok(())
}

pub(super) fn write_details(db: &Connection, access: &ModelAccess) -> Result<()> {
    for (id, model) in &access.details {
        db.execute(
            "INSERT INTO model_details(access_id,model_id,name) VALUES($1,$2,$3)",
            params![access.id, id, model.name],
        )?;
        for (position, variant) in model.variants.iter().enumerate() {
            db.execute("INSERT INTO model_reasoning_variants(access_id,model_id,position,variant) VALUES($1,$2,$3,$4)",
                params![access.id,id,position,variant])?;
        }
    }
    Ok(())
}
