//! Managed repository identity, creation progress and directory selection.
//! Legacy binding.json is read only during migration, never as a live fallback.
use super::Record;
use crate::managed::Plan;
use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) const DDL: &str = include_str!("repositories.sql");

fn path_text(path: &Path) -> Result<&str> {
    path.to_str()
        .context("Repository path is not UTF-8; restore the original path before retrying")
}

fn decode(row: &rusqlite::Row<'_>) -> rusqlite::Result<Plan> {
    Ok(Plan {
        path: row.get::<_, String>("path")?.into(),
        source: row.get("source")?,
        branch: row.get("branch")?,
        create_local: row.get("create_local")?,
        attempted: row.get("attempted")?,
        ready: row.get("ready")?,
    })
}

pub(super) fn load_for_command(db: &Connection, id: CommandId) -> Result<Option<Plan>> {
    Ok(db
        .query_row(
            "SELECT r.path,r.source,r.branch,r.create_local,r.attempted,r.ready
         FROM commands c JOIN repositories r ON r.path=c.repository_path WHERE c.id=?1",
            [id.to_string()],
            decode,
        )
        .optional()?)
}

pub(super) fn binding(db: &Connection, directory: &Path) -> Result<Option<Plan>> {
    Ok(db
        .query_row(
            "SELECT path,source,branch,create_local,attempted,ready FROM repositories
         WHERE binding_directory=?1 AND bound=1",
            [path_text(directory)?],
            decode,
        )
        .optional()?)
}

fn load_path(db: &Connection, path: &Path) -> Result<Option<Plan>> {
    Ok(db.query_row(
        "SELECT path,source,branch,create_local,attempted,ready FROM repositories WHERE path=?1",
        [path_text(path)?], decode,
    ).optional()?)
}

/// Recover the binding location from a recorded layout, not from guessed
/// current settings. Both historical flat checkpoint layouts remain supported.
fn directory(record: &Record, plan: &Plan) -> Result<PathBuf> {
    let spec = record
        .command
        .workspace_spec
        .as_ref()
        .context("Repository plan has no workspace specification")?;
    let setup = spec
        .setup
        .as_ref()
        .context("Repository plan has no setup")?;
    ensure!(
        setup.repository_path.is_empty()
            && plan.source == setup.repository_source
            && plan.branch == spec.base_branch,
        "Repository plan conflicts with command inputs; restore matching originals before retrying"
    );
    ensure!(plan.path.is_absolute(), "Repository path must be absolute");
    let normalized: PathBuf = plan.path.components().collect();
    ensure!(path_text(&normalized)? == path_text(&plan.path)?
        && !plan.path.components().any(|c| matches!(c, std::path::Component::ParentDir)),
        "Repository path has ambiguous components; resolve the original path identity before retrying");
    let parent = plan.path.parent().context("Repository parent missing")?;
    let project = spec.project_id.to_string();
    let checkpoint = if plan.source == CHECKPOINT_REPOSITORY {
        Some(
            spec.checkpoint
                .as_ref()
                .context("Checkpoint repository import missing")?
                .command_id
                .to_string(),
        )
    } else {
        None
    };
    if checkpoint.is_some()
        && matches!(
            parent.file_name().and_then(|n| n.to_str()),
            Some(".r" | ".checkpoint-repositories")
        )
    {
        let root = parent
            .parent()
            .context("Checkpoint repository root missing")?;
        return Ok(root
            .join(".repositories")
            .join(project)
            .join("imports")
            .join(checkpoint.unwrap()));
    }
    let project_dir = if let Some(checkpoint) = checkpoint {
        ensure!(
            parent.file_name().and_then(|n| n.to_str()) == Some(checkpoint.as_str()),
            "Checkpoint repository import directory differs"
        );
        let imports = parent
            .parent()
            .context("Checkpoint import parent missing")?;
        ensure!(
            imports.file_name().and_then(|n| n.to_str()) == Some("imports"),
            "Checkpoint imports directory differs"
        );
        imports
            .parent()
            .context("Checkpoint project directory missing")?
    } else {
        parent
    };
    ensure!(
        project_dir.file_name().and_then(|n| n.to_str()) == Some(project.as_str())
            && project_dir
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                == Some(".repositories"),
        "Unrecognized managed repository layout; add a lossless layout adapter before retrying"
    );
    Ok(parent.to_owned())
}

pub(super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let id = record.command.id.to_string();
    let current: Option<String> = tx.query_row(
        "SELECT repository_path FROM commands WHERE id=?1",
        [&id],
        |r| r.get(0),
    )?;
    let Some(plan) = &record.repository else {
        ensure!(
            current.is_none(),
            "Repository reference cannot be removed by a stale command save"
        );
        return Ok(());
    };
    let path = path_text(&plan.path)?;
    ensure!(
        current.as_deref().is_none_or(|old| old == path),
        "Command repository reference is immutable"
    );
    let directory = directory(record, plan)?;
    let previous = load_path(tx, &plan.path)?;
    if let Some(previous) = previous {
        ensure!(previous.source == plan.source && previous.branch == plan.branch
            && previous.create_local == plan.create_local,
            "Repository identity conflicts with the journal; restore matching originals before retrying");
        ensure!(
            (!previous.attempted || plan.attempted) && (!previous.ready || plan.ready),
            "Repository progress cannot be rewound by a stale command save"
        );
        let written = tx.execute(
            "UPDATE repositories SET attempted=?1,ready=?2 WHERE path=?3 AND binding_directory=?4",
            params![plan.attempted, plan.ready, path, path_text(&directory)?],
        )?;
        ensure!(written == 1, "Repository binding directory differs");
    } else {
        // A fresh creation plan must be owned by this command, not adopt an
        // arbitrary existing directory under the same project.
        let name = plan
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .context("Repository filename missing")?;
        ensure!(
            name == id || name == id.replace('-', ""),
            "Unowned repository creation plan"
        );
        tx.execute(
            "INSERT INTO repositories(path,binding_directory,source,branch,create_local,attempted,ready,bound)
             VALUES(?1,?2,?3,?4,?5,?6,?7,0)",
            params![path, path_text(&directory)?, plan.source, plan.branch, plan.create_local, plan.attempted, plan.ready],
        )?;
    }
    tx.execute(
        "UPDATE commands SET repository_path=?1 WHERE id=?2",
        params![path, id],
    )?;
    Ok(())
}

pub(super) fn bind(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let plan = record
        .repository
        .as_ref()
        .context("Repository creation plan missing")?;
    ensure!(plan.ready, "Repository is not ready for binding");
    let written = tx.execute(
        "UPDATE repositories SET bound=1 WHERE path=?1 AND ready=1",
        [path_text(&plan.path)?],
    )?;
    ensure!(written == 1, "Repository plan missing from journal");
    Ok(())
}

fn legacy_binding(directory: &Path) -> Result<Option<Plan>> {
    let file = directory.join("binding.json");
    match fs::symlink_metadata(&file) {
        Ok(metadata) => {
            ensure!(metadata.file_type().is_file() && metadata.len() <= 1_048_576,
                "Legacy binding is not a bounded regular file at {}; restore the original before retrying", file.display());
            ensure!(
                fs::canonicalize(directory)? == directory,
                "Legacy binding directory was replaced; restore the original path"
            );
            let plan = serde_json::from_slice(&fs::read(&file)?).with_context(|| {
                format!(
                    "Unsupported binding at {}; add a typed adapter before retrying",
                    file.display()
                )
            })?;
            Ok(Some(plan))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => {
            Err(error).with_context(|| format!("Cannot read legacy binding {}", file.display()))
        }
    }
}

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(DDL)?;
    let mut after = String::new();
    loop {
        let mut stmt = tx.prepare("SELECT id FROM commands WHERE id>?1 ORDER BY id LIMIT 16")?;
        let ids = stmt
            .query_map([&after], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if ids.is_empty() {
            break;
        }
        for id in ids {
            let mut raw =
                super::storage::load_record_value(tx, &id)?.context("Legacy record missing")?;
            if let Some(value) = raw.get("repository").filter(|v| !v.is_null()) {
                let record: Record = serde_json::from_value(raw.clone())?;
                ensure!(
                    record.command.id.to_string() == id,
                    "Repository command identity mismatch: {id}"
                );
                let plan = record
                    .repository
                    .as_ref()
                    .context("Repository plan missing")?;
                // Plan has a closed scalar contract; absent create_local is
                // the explicitly supported legacy default, not an unknown field.
                let _: Plan = serde_json::from_value(value.clone()).with_context(|| {
                    format!("Unsupported repository plan for {id}; add a typed adapter")
                })?;
                if let Some(previous) = load_path(tx, &plan.path)? {
                    ensure!(previous == *plan,
                        "Conflicting repository copies in command {id}; resolve the original states before retrying");
                }
                save(tx, &record)
                    .with_context(|| format!("Repository migration for command {id}"))?;
                let directory = directory(&record, plan)?;
                if let Some(binding) = legacy_binding(&directory)? {
                    // Other failed attempts may share this directory. They
                    // never owned the published binding and must be retained.
                    if binding.path == plan.path {
                        ensure!(binding == *plan && binding.ready,
                                "Journal/binding conflict at {}; restore matching originals before retrying", directory.display());
                        bind(tx, &record)?;
                    } else {
                        ensure!(
                            !plan.ready,
                            "Competing ready repositories at {}; resolve ownership before retrying",
                            directory.display()
                        );
                    }
                }
                ensure!(
                    load_for_command(tx, record.command.id)?.as_ref() == Some(plan),
                    "Repository migration round-trip mismatch: {id}"
                );
            }
            if raw
                .as_object_mut()
                .context("Invalid record")?
                .remove("repository")
                .is_some()
            {
                super::storage::replace_record_nodes(tx, &id, &raw)?;
            }
            after = id;
        }
    }
    // A failed attempt can share a directory with a successful newer one.
    // Check after all commands were visited so ordering cannot conceal an
    // orphan sidecar or make the first encountered attempt the silent winner.
    let mut after = String::new();
    loop {
        let mut stmt = tx.prepare(
            "SELECT DISTINCT binding_directory FROM repositories WHERE binding_directory>?1 ORDER BY binding_directory LIMIT 16",
        )?;
        let directories = stmt
            .query_map([&after], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if directories.is_empty() {
            break;
        }
        for directory in directories {
            if let Some(original) = legacy_binding(Path::new(&directory))? {
                ensure!(binding(tx, Path::new(&directory))?.as_ref() == Some(&original),
                    "Unmatched legacy binding at {directory}; restore its original command journal before retrying");
            }
            after = directory;
        }
    }
    tx.execute_batch("PRAGMA user_version=14")?;
    Ok(())
}
