//! Journal 19: Workspace and target Git execution rows bind to the shared
//! immutable `WorkspaceSpec` versions in `workspace_specs`. Operation facts
//! (paths, commits, readiness, publication state) keep their own typed
//! columns; the duplicated specification columns and the harness instruction
//! side tables are removed in the same transaction.
//!
//! A specification is content-addressed by `command_inputs`, so a command,
//! a workspace and a Git execution with equal inputs share one version. The
//! normalized Git retry plan (`target_git.resume=false`) differs from the
//! received plan and therefore keeps its own version. Rows without a command
//! record keep their historical version instead of being rejected.

use super::{command_inputs, storage};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, OptionalExtension, Transaction};

pub(super) const DDL: &str = include_str!("plan_bindings.sql");
pub(super) const FINALIZE_DDL: &str = include_str!("plan_bindings_finalize.sql");

// Columns the typed WorkspaceSpec cannot represent when they stand alone.
// Refuse instead of silently dropping them while rebuilding the tables.
const HIDDEN_SPEC_FACTS: &str = "
    (checkpoint_command IS NULL AND (checkpoint_commit IS NOT NULL
        OR checkpoint_sha256 IS NOT NULL OR checkpoint_bytes IS NOT NULL))
    OR (setup_runner IS NULL AND (setup_source IS NOT NULL OR setup_path IS NOT NULL
        OR setup_registration IS NOT NULL OR setup_harness_enabled IS NOT NULL))
    OR (git_present=0 AND (git_resume IS NOT NULL OR git_commit IS NOT NULL
        OR git_commit_message IS NOT NULL OR git_tag_kind IS NOT NULL
        OR git_tag_name IS NOT NULL OR git_push IS NOT NULL OR git_remote IS NOT NULL))
    OR (git_tag_kind IS NULL AND git_tag_name IS NOT NULL)";

fn ensure_no_hidden_spec_facts(tx: &Transaction<'_>, table: &str, key: &str) -> Result<()> {
    let hidden: Option<String> = tx
        .query_row(
            &format!("SELECT {key} FROM {table} WHERE {HIDDEN_SPEC_FACTS} LIMIT 1"),
            [],
            |row| row.get(0),
        )
        .optional()?;
    ensure!(
        hidden.is_none(),
        "{table} row {}: legacy specification fields are outside the typed plan; restore the journal before migrating",
        hidden.unwrap_or_default()
    );
    Ok(())
}

fn ensure_no_hidden_git_facts(tx: &Transaction<'_>) -> Result<()> {
    let hidden: Option<String> = tx
        .query_row(
            "SELECT id FROM target_git_executions
             WHERE (push_remote IS NULL) <> (push_ref IS NULL)
                OR (pub_baseline IS NOT NULL AND pub_state <> 'retryable')
             LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    ensure!(
        hidden.is_none(),
        "target_git_executions row {}: legacy Git facts are outside the typed execution; restore the journal before migrating",
        hidden.unwrap_or_default()
    );
    Ok(())
}

fn push_legacy_workspaces(tx: &Transaction<'_>) -> Result<Vec<(String, crate::workspace::Plan)>> {
    ensure_no_hidden_spec_facts(tx, "workspaces", "stream_id")?;
    let keys: Vec<String> = {
        let mut statement = tx.prepare("SELECT stream_id FROM workspaces ORDER BY rowid")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut plans = Vec::with_capacity(keys.len());
    for key in keys {
        let plan = storage::load_workspace_legacy(tx, &key)?
            .with_context(|| format!("Workspace {key}: legacy plan disappeared during migration"))?;
        plans.push((key, plan));
    }
    Ok(plans)
}

fn push_legacy_git(tx: &Transaction<'_>) -> Result<Vec<(String, crate::target_git::Execution)>> {
    ensure_no_hidden_spec_facts(tx, "target_git_executions", "id")?;
    ensure_no_hidden_git_facts(tx)?;
    let keys: Vec<String> = {
        let mut statement = tx.prepare("SELECT id FROM target_git_executions ORDER BY rowid")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut executions = Vec::with_capacity(keys.len());
    for key in keys {
        let state = storage::load_target_git_legacy(tx, &key)?
            .with_context(|| format!("Git execution {key}: legacy plan disappeared during migration"))?;
        executions.push((key, state));
    }
    Ok(executions)
}

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<()> {
    let workspaces = push_legacy_workspaces(tx)?;
    let executions = push_legacy_git(tx)?;

    // Insert every specification as an immutable content-addressed version.
    // Identical workspace and Git plans share one row; differing normalized
    // Git retry plans get separate versions.
    let mut workspace_specs = Vec::with_capacity(workspaces.len());
    for (key, plan) in &workspaces {
        workspace_specs.push(command_inputs::save_workspace_spec(tx, Some(key), &plan.spec)?);
    }
    let mut git_specs = Vec::with_capacity(executions.len());
    for (key, state) in &executions {
        git_specs.push(command_inputs::save_workspace_spec(tx, Some(key), &state.spec)?);
    }

    tx.execute_batch(DDL)?;

    for ((key, plan), spec_id) in workspaces.iter().zip(&workspace_specs) {
        tx.execute(
            "INSERT INTO workspaces_v19(stream_id,repository,common_dir,path,commit_oid,ready,spec_id)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                key,
                plan.repository.to_str().context("Non-UTF8 workspace repository path")?,
                plan.common_dir.to_str().context("Non-UTF8 workspace common directory")?,
                plan.path.to_str().context("Non-UTF8 workspace path")?,
                plan.commit,
                i64::from(plan.ready),
                spec_id,
            ],
        )?;
    }
    for ((key, state), spec_id) in executions.iter().zip(&git_specs) {
        let (pub_state, pub_baseline) = match &state.publication {
            crate::target_git::PushState::Unknown => ("unknown", None),
            crate::target_git::PushState::Fresh => ("fresh", None),
            crate::target_git::PushState::Retryable { baseline } => ("retryable", baseline.clone()),
            crate::target_git::PushState::Blocked => ("blocked", None),
        };
        tx.execute(
            "INSERT INTO target_git_executions_v19(
                id,path,before_oid,commit_oid,tag,push_remote,push_ref,push_url,expected,pub_state,pub_baseline,spec_id
             ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                key,
                state.path.to_str().context("Non-UTF8 target Git path")?,
                state.before,
                state.commit,
                state.tag,
                state.push.as_ref().map(|(remote, _)| remote.as_str()),
                state.push.as_ref().map(|(_, reference)| reference.as_str()),
                state.push_url,
                state.expected,
                pub_state,
                pub_baseline,
                spec_id,
            ],
        )?;
    }

    tx.execute_batch(FINALIZE_DDL)?;

    // Prove the new bindings still represent the original plans exactly;
    // operation facts and the hydrated specification are both compared.
    for (key, plan) in &workspaces {
        let loaded = storage::load_workspace_v19(tx, key)?
            .with_context(|| format!("Workspace {key}: migrated plan disappeared"))?;
        ensure!(
            serde_json::to_value(&loaded)? == serde_json::to_value(plan)?,
            "Workspace {key}: specification binding migration changed original values; restore the journal"
        );
    }
    for (key, state) in &executions {
        let loaded = storage::load_target_git_v19(tx, key)?
            .with_context(|| format!("Git execution {key}: migrated plan disappeared"))?;
        ensure!(
            serde_json::to_value(&loaded)? == serde_json::to_value(state)?,
            "Git execution {key}: specification binding migration changed original values; restore the journal"
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/journal/plan_bindings/tests.rs"]
mod tests;
