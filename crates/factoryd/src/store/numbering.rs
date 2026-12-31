use super::*;

pub(super) fn project_key(
    tx: &Transaction<'_>,
    name: &str,
    requested: Option<&str>,
    own: Option<ProjectId>,
) -> Result<String> {
    let explicit = requested.map(str::trim).filter(|key| !key.is_empty());
    let base = if let Some(key) = explicit {
        let key = key.to_ascii_uppercase();
        if key.len() > 10
            || !key.bytes().next().is_some_and(|c| c.is_ascii_uppercase())
            || !key
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return Err(StoreError::Invalid(
                "Projektkürzel: 1–10 Buchstaben/Ziffern, beginnend mit einem Buchstaben",
            ));
        }
        key
    } else {
        let capitals: String = name
            .chars()
            .filter(|c| c.is_ascii_uppercase())
            .take(10)
            .collect();
        let words: Vec<_> = name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        let mut key: String = if capitals.len() >= 2 {
            capitals
        } else if words.len() >= 2 {
            words
                .iter()
                .filter_map(|word| word.chars().next())
                .take(10)
                .collect::<String>()
                .to_ascii_uppercase()
        } else {
            name.chars()
                .filter(char::is_ascii_alphanumeric)
                .take(10)
                .collect::<String>()
                .to_ascii_uppercase()
        };
        if !key.bytes().next().is_some_and(|c| c.is_ascii_uppercase()) {
            key.insert(0, 'P');
        }
        key.truncate(10);
        key
    };
    for suffix in 0..1_000_000 {
        let key = if suffix == 0 {
            base.clone()
        } else {
            let tail = (suffix + 1).to_string();
            format!("{}{}", &base[..base.len().min(10 - tail.len())], tail)
        };
        let taken: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE key=$1 AND id<>$2)
             OR EXISTS(SELECT 1 FROM project_key_aliases WHERE key=$1 AND project_id<>$2)",
            params![key, own.map(|id| id.to_string()).unwrap_or_default()],
            |row| row.get(0),
        )?;
        if !taken {
            return Ok(key);
        }
        if explicit.is_some() {
            return Err(StoreError::Invalid("Projektkürzel ist bereits vergeben"));
        }
    }
    Err(StoreError::Internal)
}

pub(super) fn reserve_key(tx: &Transaction<'_>, project: ProjectId, key: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO project_key_aliases(key,project_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
        params![key, project.to_string()],
    )?;
    Ok(())
}

pub(super) fn reference_prefix(tx: &Transaction<'_>, project: ProjectId) -> Result<String> {
    Ok(tx.query_row(
        "SELECT key FROM projects WHERE id=$1",
        [project.to_string()],
        |row| row.get(0),
    )?)
}

pub(super) fn next_reference(tx: &Transaction<'_>, project: ProjectId) -> Result<String> {
    let prefix = reference_prefix(tx, project)?;
    tx.execute(
        "INSERT INTO ticket_counters(project_id) VALUES($1) ON CONFLICT DO NOTHING",
        [project.to_string()],
    )?;
    let next: i64 = tx.query_row(
        "UPDATE ticket_counters SET last_number=last_number+1 WHERE project_id=$1 AND last_number<9223372036854775807 RETURNING last_number",
        [project.to_string()],|row|row.get(0),
    )?;
    Ok(format!("{prefix}-{next}"))
}

/// Renaming the prefix preserves sequence numbers and never resets the counter.
pub(super) fn rename(tx: &Transaction<'_>, project: ProjectId, key: &str) -> Result<()> {
    reserve_key(tx, project, key)?;
    let tickets = super::relational::select_tickets(
        tx,
        "SELECT id FROM tickets WHERE project_id=$1 ORDER BY rowid",
        [project.to_string()],
    )?;
    for mut ticket in tickets {
        let suffix = ticket.key.rsplit_once('-').ok_or(StoreError::Internal)?.1;
        ticket.key = format!("{key}-{suffix}");
        ticket.revision.0 = ticket
            .revision
            .0
            .checked_add(1)
            .ok_or(StoreError::Internal)?;
        super::relational::save_ticket_header(tx, &mut ticket)?;
        event(tx, "ticket.updated", ticket.id.to_string(), &ticket)?;
    }
    Ok(())
}
