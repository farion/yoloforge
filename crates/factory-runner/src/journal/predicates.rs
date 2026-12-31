//! Indexed predicates over the one original text, rather than independently
//! writable flags. These deterministic functions use the exact domain policy.
use anyhow::Result;
use factory_core::*;
use rusqlite::{functions::FunctionFlags, Connection};

pub(super) fn register(db: &Connection) -> Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_INNOCUOUS;
    db.create_scalar_function("runner_publication_blocked", 1, flags, |ctx| {
        Ok(publication_was_blocked(&ctx.get::<String>(0)?))
    })?;
    db.create_scalar_function("runner_reviewed_policy", 1, flags, |ctx| {
        Ok(ctx
            .get::<Option<String>>(0)?
            .is_some_and(|v| v.lines().nth(2) == Some(REVIEWED_MERGER_POLICY)))
    })?;
    db.create_scalar_function("runner_direct_merge", 1, flags, |ctx| {
        Ok(ctx
            .get::<Option<String>>(0)?
            .is_some_and(|v| v.starts_with(DIRECT_MERGE_PREFIX)))
    })?;
    db.create_scalar_function("runner_merger_publication_eligible", 2, flags, |ctx| {
        let role = ctx.get::<Option<String>>(0)?;
        let prompt = ctx.get::<Option<String>>(1)?;
        Ok(role.as_deref() == Some(MERGER_ROLE)
            && prompt.is_some_and(|v| {
                v.lines().nth(2) == Some(REVIEWED_MERGER_POLICY)
                    || v.starts_with(DIRECT_MERGE_PREFIX)
            }))
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/journal/predicates/tests.rs"]
mod tests;
