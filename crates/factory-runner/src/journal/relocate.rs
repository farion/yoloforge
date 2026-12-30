use super::command_inputs::{load_workspace_spec, save_workspace_spec};
use anyhow::{Context, Result};
use rusqlite::Transaction;

// Workspace spec IDs are content addresses. Re-intern changed versions and
// switch all foreign keys together rather than mutating an existing version.
pub(crate) fn specs(tx: &Transaction<'_>, translate: impl Fn(&str) -> String) -> Result<()> {
    let mut statement =
        tx.prepare("SELECT spec_id FROM workspace_specs WHERE setup_path IS NOT NULL")?;
    let ids = statement
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(statement);
    for id in ids {
        let mut spec = load_workspace_spec(tx, &id)?.context("Missing workspace spec")?;
        let Some(setup) = &mut spec.setup else {
            continue;
        };
        let mut changed = false;
        for field in [
            &mut setup.repository_path,
            &mut setup.repository_source,
            &mut setup.service_registration,
        ] {
            let value = translate(field);
            if value != *field {
                *field = value;
                changed = true;
            }
        }
        if !changed {
            continue;
        }
        let new = save_workspace_spec(tx, None, &spec)?;
        for (table, column) in [
            ("command_inputs", "workspace_spec_id"),
            ("target_git_executions", "spec_id"),
            ("workspaces", "spec_id"),
        ] {
            tx.execute(
                &format!("UPDATE {table} SET {column}=?1 WHERE {column}=?2"),
                [&new, &id],
            )?;
        }
        tx.execute("DELETE FROM workspace_specs WHERE spec_id=?1", [id])?;
    }
    Ok(())
}
