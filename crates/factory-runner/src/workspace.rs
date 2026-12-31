//! Local Git worktrees with a durable pre-operation plan. Preparation never resets, cleans or deletes.
use crate::journal::Journal;
mod recovery;
use anyhow::{bail, ensure, Context, Result};
use factory_core::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Plan {
    pub(crate) spec: WorkspaceSpec,
    pub(crate) repository: PathBuf,
    pub(crate) common_dir: PathBuf,
    pub(crate) path: PathBuf,
    pub(crate) commit: String,
    pub(crate) ready: bool,
}

pub(crate) use factory_platform::git_path;

include!("workspace/git_commands.rs");
pub(crate) fn common_dir(repository: &Path) -> Result<PathBuf> {
    Ok(fs::canonicalize(git(
        repository,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?)?)
}
fn save(journal: &Journal, stream: impl ToString, plan: &Plan) -> Result<()> {
    journal.save_workspace_plan(&stream.to_string(), plan)
}
pub(crate) fn key(command: &RunnerCommand) -> String {
    if command.ownership_epoch == 1 {
        command.stream_id.to_string()
    } else {
        format!("{}-epoch-{}", command.stream_id, command.ownership_epoch)
    }
}
pub(crate) fn expected_paths(command: &RunnerCommand, root: &Path) -> Result<[PathBuf; 2]> {
    let path = crate::paths::intent(root, &key(command))?;
    let previous = if crate::paths::compact(root) {
        path.clone()
    } else {
        root.join(key(command))
    };
    Ok([path, previous])
}

pub(crate) fn has_plan(journal: &Journal, command: &RunnerCommand) -> Result<bool> {
    journal.has_workspace_plan(&key(command))
}

/// Only an explicit draft reset reaches here. Bind the removal to the recorded
/// linked worktree, never the user's checkout, a reused path or a symlink.
pub(crate) fn discard(
    journal: &Journal,
    command: &RunnerCommand,
    workspace: &Workspace,
    root: &Path,
    verified: bool,
    remove: bool,
) -> Result<()> {
    let plan: Plan = journal
        .workspace_plan(&key(command))?
        .context("No journaled worktree")?;
    let root = fs::canonicalize(root)?;
    ensure!(
        plan.ready
            && plan.path.parent() == Some(root.as_path())
            && expected_paths(command, &root)?.contains(&plan.path)
            && git_path(&plan.path)? == git_path(Path::new(&workspace.path))?
            && plan.spec.branch == workspace.branch
            && plan.path != plan.repository,
        "Draft reset worktree binding changed"
    );
    ensure!(
        fs::canonicalize(&plan.repository)? == plan.repository
            && common_dir(&plan.repository)? == plan.common_dir,
        "Draft reset repository changed"
    );
    let path = git_path(&plan.path)?;
    let listed = || -> Result<bool> {
        let output = git(&plan.repository, &["worktree", "list", "--porcelain", "-z"])?;
        Ok(output
            .split('\0')
            .any(|line| line.strip_prefix("worktree ") == Some(path.as_ref())))
    };
    match fs::symlink_metadata(&plan.path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            ensure!(
                verified && !listed()?,
                "No verified removal of the worktree"
            );
            return Ok(());
        }
        Err(error) => return Err(error.into()),
        Ok(meta) => ensure!(
            meta.file_type().is_dir(),
            "Draft reset path is not an ordinary directory"
        ),
    }
    ensure!(
        fs::canonicalize(&plan.path)? == plan.path
            && fs::symlink_metadata(plan.path.join(".git"))?
                .file_type()
                .is_file()
            && common_dir(&plan.path)? == plan.common_dir
            && git(&plan.path, &["symbolic-ref", "HEAD"])?
                == format!("refs/heads/{}", workspace.branch)
            && listed()?,
        "Draft reset worktree identity changed"
    );
    if remove {
        ensure!(verified, "Missing local draft reset confirmation");
        git(
            &plan.repository,
            &["worktree", "remove", "--force", "--", &path],
        )?;
        ensure!(
            !listed()?
                && matches!(fs::symlink_metadata(&plan.path), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
            "Worktree removal not confirmed"
        );
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/workspace/support/prepare.rs"
));

pub fn prepare_with_startup(
    journal: &Journal,
    command: &RunnerCommand,
    mapping: Option<&Path>,
    root: &Path,
    creating: impl FnOnce(),
) -> CommandOutput {
    match prepare_inner(journal, command, mapping, root, false, creating) {
        Ok(workspace) => CommandOutput::Workspace { workspace },
        // Errors here are ours, never Git stderr (which could contain credentials).
        Err(error) => CommandOutput::WorkspaceError {
            workspace_error: format!("{error:#}"),
        },
    }
}

fn prepare_inner(
    journal: &Journal,
    command: &RunnerCommand,
    mapping: Option<&Path>,
    root: &Path,
    snapshot_only: bool,
    creating: impl FnOnce(),
) -> Result<Workspace> {
    let mut spec = command
        .workspace_spec
        .clone()
        .context("Workspace specification missing")?;
    // Post-publication Git belongs to this command, not the workspace binding.
    spec.target_git = None;
    let spec = &spec;
    ensure!(
        spec.branch
            == if command.ownership_epoch == 1 {
                format!("factory/{}", command.stream_id)
            } else {
                format!(
                    "factory/{}-epoch-{}",
                    command.stream_id, command.ownership_epoch
                )
            },
        "Unexpected stream branch"
    );
    let previous: Option<Plan> = journal.workspace_plan(&key(command))?;
    let active_root = previous
        .as_ref()
        .and_then(|plan| plan.path.parent())
        .unwrap_or(root);
    fs::create_dir_all(active_root).context("Cannot create workspace root")?;
    let root = fs::canonicalize(active_root)?;
    let repository = if let Some(plan) = &previous {
        ensure!(
            fs::canonicalize(&plan.repository)? == plan.repository,
            "Planned repository path changed"
        );
        plan.repository.clone()
    } else {
        repository(journal, spec, mapping, &root)?
    };
    let common = common_dir(&repository).context("Mapped path is not a Git repository")?;
    if snapshot_only {
        ensure!(
            previous.as_ref().is_some_and(|plan| plan.ready),
            "Workspace preparation is not confirmed"
        );
    }
    let [new_path, legacy_path] = expected_paths(command, &root)?;
    let path = previous
        .as_ref()
        .map(|plan| plan.path.clone())
        .unwrap_or_else(|| new_path.clone());
    let reference = format!("refs/heads/{}", spec.branch);
    let mut plan: Plan = if let Some(previous) = previous {
        ensure!(
            previous.spec == *spec
                && previous.repository == repository
                && previous.common_dir == common
                && (previous.path == new_path || previous.path == legacy_path),
            "Workspace mapping changed; restore original configuration before retrying"
        );
        previous
    } else {
        ensure!(
            !path.try_exists()? && fs::symlink_metadata(&path).is_err(),
            "Workspace path already exists; refusing to overwrite"
        );
        git(
            &repository,
            &[
                "check-ref-format",
                &format!("refs/heads/{}", spec.base_branch),
            ],
        )
        .context("Invalid base branch")?;
        let commit = if let Some(import) = &spec.checkpoint {
            crate::checkpoint::import_objects(&repository, &root, import)
                .context("Cannot import checkpoint into the workspace repository")?
        } else if let Some(oid) = spec
            .setup
            .as_ref()
            .and_then(|setup| sync_commit(&setup.repository_source))
        {
            oid.to_owned()
        } else {
            git(
                &repository,
                &[
                    "rev-parse",
                    "--verify",
                    &format!("refs/heads/{}^{{commit}}", spec.base_branch),
                ],
            )
            .context("Base branch does not exist locally")?
        };
        let refs = git(
            &repository,
            &["for-each-ref", "--format=%(refname)", &reference],
        )?;
        ensure!(
            refs.is_empty(),
            "Stream branch already exists without a journal plan"
        );
        let plan = Plan {
            spec: spec.clone(),
            repository: repository.clone(),
            common_dir: common,
            path: path.clone(),
            commit,
            ready: false,
        };
        save(journal, key(command), &plan)?;
        plan
    };
    if fs::symlink_metadata(&path).is_ok() {
        ensure!(
            !fs::symlink_metadata(&path)?.file_type().is_symlink(),
            "Workspace path is a symlink"
        );
        ensure!(
            fs::symlink_metadata(path.join(".git")).is_ok_and(|meta| meta.file_type().is_file()),
            "Existing path is not the planned worktree; inspect manually"
        );
        ensure!(
            fs::canonicalize(git(&path, &["rev-parse", "--show-toplevel"])?)? == path
                && common_dir(&path)? == plan.common_dir,
            "Existing worktree identity differs from plan"
        );
        let head = git(&path, &["rev-parse", "--symbolic-full-name", "HEAD"])?;
        if snapshot_only && head == "HEAD" {
            let registered = git(&repository, &["worktree", "list", "--porcelain", "-z"])?;
            let path = git_path(&path)?;
            ensure!(
                registered
                    .split('\0')
                    .any(|line| line.strip_prefix("worktree ") == Some(path.as_ref())),
                "Detached snapshot worktree is not registered in the planned repository"
            );
            git(
                &plan.path,
                &["merge-base", "--is-ancestor", &plan.commit, "HEAD"],
            )
            .context("Detached snapshot HEAD does not descend from the prepared commit")?;
        } else {
            ensure!(
                head == reference,
                "Existing worktree branch differs from plan"
            );
        }
        if !plan.ready {
            recovery::resume_checkout(&plan)?;
        }
    } else {
        ensure!(
            !plan.ready,
            "Previously prepared workspace is missing; restore it before retrying"
        );
        creating();
        let refs = git(
            &repository,
            &["for-each-ref", "--format=%(objectname)", &reference],
        )?;
        if refs.is_empty() {
            git(
                &repository,
                &[
                    "update-ref",
                    &reference,
                    &plan.commit,
                    &"0".repeat(plan.commit.len()),
                ],
            )
            .context("Cannot create the planned workspace branch")?;
        } else {
            ensure!(
                refs == plan.commit,
                "Planned branch changed; refusing to reset it"
            );
        }
        git_bulk(
            &repository,
            &["worktree", "add", "--", &git_path(&path)?, &spec.branch],
        )
        .context("Cannot create the linked Git worktree")?;
    }
    if !snapshot_only {
        plan.ready = true;
        save(journal, key(command), &plan)?;
    }
    Ok(Workspace {
        path: path.to_str().context("Non-UTF8 workspace path")?.into(),
        branch: spec.branch.clone(),
        base_commit: plan.commit,
    })
}

pub(crate) fn repository(
    journal: &Journal,
    spec: &WorkspaceSpec,
    mapping: Option<&Path>,
    root: &Path,
) -> Result<PathBuf> {
    if let Some(setup) = &spec.setup {
        if setup.repository_path.is_empty() {
            return crate::managed::resolve(&journal.db, spec, root);
        }
        return fs::canonicalize(&setup.repository_path)
            .context("Project repository path does not exist on this runner");
    }
    let mapping =
        mapping.context("Configure project setup in YoloForge or provide --repositories")?;
    let repositories: BTreeMap<ProjectId, PathBuf> =
        serde_json::from_slice(&fs::read(mapping).context("Cannot read repository mapping")?)?;
    fs::canonicalize(
        repositories
            .get(&spec.project_id)
            .context("Project has no local repository mapping")?,
    )
    .context("Mapped repository does not exist")
}

/// One durable main working directory per Runner project, not per Chat/turn.
/// Existing files, index and HEAD are never updated by Chat startup.
pub(crate) fn chat_workspace(
    journal: &Journal,
    command: &RunnerCommand,
    root: &Path,
) -> Result<Workspace> {
    let spec = command
        .workspace_spec
        .as_ref()
        .context("Chat project identity missing")?;
    ensure!(
        factory_protocol::directs::uses_checkout(command),
        "Chat requires Runner main"
    );
    fs::create_dir_all(root)?;
    let root = root.canonicalize()?;
    let cache = crate::project_sync::repo(&root, spec.project_id)?;
    let parent = crate::paths::group(&root, ".project-main");
    let path = crate::paths::main(&root, spec.project_id)?;
    if fs::symlink_metadata(&path).is_ok() {
        ensure!(
            parent.canonicalize()? == parent,
            "Runner main directory replaced"
        );
        ensure!(
            path.canonicalize()? == path && path.is_dir(),
            "Runner main path replaced"
        );
        ensure!(
            fs::symlink_metadata(path.join(".git"))
                .is_ok_and(|meta| meta.file_type().is_file() || meta.is_dir()),
            "Runner main is not a checkout"
        );
        ensure!(
            fs::canonicalize(git_checkout_root(&path)?)? == path,
            "Runner main is not a checkout root"
        );
        // The project-scoped on-disk layout is authoritative for existing main
        // work. A cache or journal binding may have been replaced since creation;
        // neither is a prerequisite for reopening this unchanged checkout.
        let common = common_dir(&path)?;
        let legacy = crate::paths::repositories(&root, spec.project_id)?;
        ensure!(
            common == path.join(".git")
                || common == cache
                || (common.parent() == Some(legacy.as_path()) && legacy.canonicalize()? == legacy),
            "Runner main belongs to another repository"
        );
        return Ok(Workspace {
            path: git_path(&path)?.into_owned(),
            branch: spec.branch.clone(),
            base_commit: String::new(),
        });
    }
    let reference = format!("refs/heads/{}", spec.base_branch);
    let repository =
        if cache.try_exists()? && crate::project_sync::tip(&cache, &reference).is_some() {
            ensure!(
                cache.canonicalize()? == cache,
                "Runner repository path replaced"
            );
            cache
        } else {
            // Reuse journaled pre-sync repositories, never the personal setup or
            // --repositories mapping. Migration must not discard their worktrees.
            let directory = crate::paths::repositories(&root, spec.project_id)?;
            let plan = Journal::repository_binding(&journal.db, &directory)?
                .context("Runner-Projektrepository fehlt; Projektsynchronisierung prüfen")?;
            ensure!(
                plan.ready
                    && plan.path.starts_with(&directory)
                    && plan.path.canonicalize()? == plan.path,
                "Runner repository binding changed"
            );
            plan.path
        };
    ensure!(
        git(&repository, &["rev-parse", "--is-bare-repository"])? == "true",
        "Runner project repository is not bare"
    );
    fs::create_dir_all(&parent)?;
    ensure!(
        parent.canonicalize()? == parent,
        "Runner main directory replaced"
    );
    git(&repository, &["check-ref-format", &reference])?;
    // Detached at main on initial creation: background sync may advance the
    // bare main ref without silently invalidating this directory's index.
    // Later Chat starts never switch a branch or refresh this working tree.
    git_bulk(
        &repository,
        &[
            "worktree",
            "add",
            "--detach",
            "--",
            &git_path(&path)?,
            &reference,
        ],
    )
    .context("Runner-Main-Arbeitsverzeichnis konnte nicht bereitgestellt werden")?;
    Ok(Workspace {
        path: git_path(&path)?.into_owned(),
        branch: spec.branch.clone(),
        base_commit: String::new(),
    })
}

pub fn existing(
    journal: &Journal,
    command: &RunnerCommand,
    mapping: Option<&Path>,
    root: &Path,
) -> Result<Workspace> {
    let plan: Plan = journal
        .workspace_plan(&key(command))?
        .context("Prepare workspace on this runner first")?;
    ensure!(plan.ready, "Workspace preparation is not confirmed");
    prepare_inner(journal, command, mapping, root, false, || {})
}

pub(crate) fn existing_for_snapshot(
    journal: &Journal,
    command: &RunnerCommand,
    mapping: Option<&Path>,
    root: &Path,
) -> Result<Workspace> {
    prepare_inner(journal, command, mapping, root, true, || {})
}

#[cfg(test)]
#[path = "../tests/unit/workspace/tests.rs"]
mod tests;
