use anyhow::{bail, ensure, Context, Result};
use clap::Subcommand;
use factory_core::ProjectId;
use factory_protocol::client::FactoryClient;
#[cfg(any(unix, test))]
use std::fs::File;
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Subcommand)]
pub enum RepositoryCommand {
    /// Clone the project's configured source into a NEW local directory and register it.
    Clone {
        #[arg(long)]
        project: ProjectId,
        #[arg(long)]
        destination: PathBuf,
        #[arg(long)]
        repositories: PathBuf,
    },
    /// Register an existing local checkout without modifying it.
    Register {
        #[arg(long)]
        project: ProjectId,
        #[arg(long)]
        directory: PathBuf,
        #[arg(long)]
        repositories: PathBuf,
    },
    /// Fetch origin into remote-tracking refs only; never checkout, merge or reset.
    Fetch {
        #[arg(long)]
        project: ProjectId,
        #[arg(long)]
        repositories: PathBuf,
    },
}

pub async fn execute(client: &FactoryClient, command: RepositoryCommand) -> Result<()> {
    let id = match &command {
        RepositoryCommand::Clone { project, .. }
        | RepositoryCommand::Register { project, .. }
        | RepositoryCommand::Fetch { project, .. } => *project,
    };
    let project = client.project(id).await?;
    let path = tokio::task::spawn_blocking(move || {
        setup(command, &project.repository, &project.base_branch)
    })
    .await??;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({"project_id":id,"directory":path}))?
    );
    Ok(())
}

fn git(directory: Option<&Path>, args: &[&str]) -> Result<String> {
    let mut command = Command::new("git");
    command.env("GIT_TERMINAL_PROMPT", "0").args(args);
    if let Some(path) = directory {
        command.current_dir(path);
    }
    let output = command.output().context("Cannot start git")?;
    // A credential helper can include secrets in stderr. Report only the exit code.
    ensure!(
        output.status.success(),
        "Git operation failed ({}); check repository access and local Git authentication",
        output.status
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn checkout(path: &Path, branch: &str) -> Result<PathBuf> {
    let path = path.canonicalize()?;
    let root =
        PathBuf::from(git(Some(&path), &["rev-parse", "--show-toplevel"])?).canonicalize()?;
    ensure!(
        root == path,
        "Select the repository root, not a subdirectory"
    );
    git(
        Some(&path),
        &[
            "rev-parse",
            "--verify",
            &format!("refs/heads/{branch}^{{commit}}"),
        ],
    )?;
    Ok(path)
}

pub(crate) fn fetch_checkout(path: &Path, branch: &str) -> Result<PathBuf> {
    // Ignore configured fetch mappings; update remote-tracking refs only.
    let path = checkout(path, branch)?;
    git(
        Some(&path),
        &[
            "fetch",
            "--no-prune",
            "--no-prune-tags",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--refmap=",
            "origin",
            "+refs/heads/*:refs/remotes/origin/*",
        ],
    )?;
    Ok(path)
}
fn setup(command: RepositoryCommand, source: &str, branch: &str) -> Result<PathBuf> {
    let (id, mapping) = match &command {
        RepositoryCommand::Clone {
            project,
            repositories,
            ..
        }
        | RepositoryCommand::Register {
            project,
            repositories,
            ..
        }
        | RepositoryCommand::Fetch {
            project,
            repositories,
        } => (*project, repositories),
    };
    let mapping = std::path::absolute(mapping)?;
    ensure!(
        !mapping.is_symlink(),
        "Repository mapping must not be a symlink"
    );
    let lock_path = mapping.with_file_name(format!(
        "{}.lock",
        mapping
            .file_name()
            .context("Missing mapping filename")?
            .to_string_lossy()
    ));
    let lock = super::private_options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)?;
    lock.try_lock().context("Repository mapping is busy")?;
    let before = match fs::read(&mapping) {
        Ok(value) => Some(value),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let mut entries: BTreeMap<ProjectId, PathBuf> = before
        .as_ref()
        .map(|v| serde_json::from_slice(v))
        .transpose()?
        .unwrap_or_default();
    let path = match command {
        RepositoryCommand::Clone { destination, .. } => {
            ensure!(
                !entries.contains_key(&id),
                "Project already mapped; use fetch or register the same path"
            );
            ensure!(
                !source.starts_with('-') && !source.is_empty(),
                "Invalid repository source"
            );
            git(None, &["check-ref-format", "--branch", branch])?;
            let destination = std::path::absolute(destination)?;
            // Atomic reservation; even an empty pre-existing directory is never reused.
            fs::create_dir(&destination)
                .context("Clone destination must be new and its parent must exist")?;
            git(
                None,
                &[
                    "clone",
                    "--origin",
                    "origin",
                    "--branch",
                    branch,
                    "--",
                    source,
                    destination.to_str().context("Non-UTF8 destination")?,
                ],
            )
            .context("Clone incomplete; directory retained for inspection, mapping not changed")?;
            checkout(&destination, branch)?
        }
        RepositoryCommand::Register { directory, .. } => checkout(&directory, branch)?,
        RepositoryCommand::Fetch { .. } => {
            let path = entries
                .get(&id)
                .context("Project has no local repository mapping")?;
            return fetch_checkout(path, branch);
        }
    };
    if let Some(existing) = entries.get(&id) {
        ensure!(
            existing.canonicalize()? == path,
            "Project already mapped to another repository; refusing to retarget it"
        );
        return Ok(path);
    }
    entries.insert(id, path.clone());
    // Detect non-cooperating edits too; cooperating commands hold the sibling lock.
    let current = match fs::read(&mapping) {
        Ok(value) => Some(value),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if before != current {
        bail!("Mapping changed during setup; repository retained, retry register");
    }
    let temp = mapping.with_file_name(format!(
        ".repositories-{}.tmp",
        factory_core::RequestId::new()
    ));
    let result = (|| -> Result<()> {
        let mut file = super::private_options()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        file.write_all(&serde_json::to_vec_pretty(&entries)?)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temp, &mapping)?;
        #[cfg(unix)]
        File::open(mapping.parent().context("Missing mapping parent")?)?.sync_all()?;
        Ok(())
    })();
    if temp.exists() {
        let _ = fs::remove_file(temp);
    }
    result?;
    Ok(path)
}

#[cfg(test)]
#[path = "../../tests/unit/commands/repository/tests.rs"]
mod tests;
