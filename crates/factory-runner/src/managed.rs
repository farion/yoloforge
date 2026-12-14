//! Factory-owned repositories. Never reuse an unjournaled directory or delete failed attempts.
use crate::{
    journal::{Journal, Record},
    workspace::{git, git_path},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub(crate) source: String,
    pub(crate) branch: String,
    pub(crate) path: PathBuf,
    pub(crate) attempted: bool,
    pub(crate) ready: bool,
    #[serde(default)]
    pub(crate) create_local: bool,
}
fn directory(root: &Path, spec: &WorkspaceSpec) -> Result<PathBuf> {
    let project = root.join(".repositories").join(spec.project_id.to_string());
    if spec.setup.as_ref().is_some_and(|setup| setup.repository_source == CHECKPOINT_REPOSITORY) {
        let checkpoint = spec.checkpoint.as_ref().context("Checkpoint repository requires an import")?;
        Ok(project.join("imports").join(checkpoint.command_id.to_string()))
    } else {
        Ok(project)
    }
}
fn repository_path(root: &Path, dir: &Path, spec: &WorkspaceSpec, command: CommandId) -> PathBuf {
    if spec
        .setup
        .as_ref()
        .is_some_and(|setup| setup.repository_source == CHECKPOINT_REPOSITORY)
    {
        root.join(".r")
            .join(command.to_string().replace('-', ""))
    } else {
        dir.join(command.to_string())
    }
}
pub fn resolve(db: &rusqlite::Connection, spec: &WorkspaceSpec, root: &Path) -> Result<PathBuf> {
    let setup = spec.setup.as_ref().context("Setup missing")?;
    let root = fs::canonicalize(root)?;
    if let Some(oid) = sync_commit(&setup.repository_source) {
        let path = crate::project_sync::repo(&root, spec.project_id);
        ensure!(fs::canonicalize(&path)? == path && git(&path, &["rev-parse", "--is-bare-repository"])? == "true", "Factory sync repository missing");
        ensure!(git(&path, &["rev-parse", "--verify", &format!("refs/factory/commits/{oid}^{{commit}}")])? == oid, "Confirmed project commit missing");
        return Ok(path);
    }
    let dir = directory(&root, spec)?;
    ensure!(
        fs::canonicalize(&dir)? == dir,
        "Managed repository directory replaced"
    );
    let plan = Journal::repository_binding(db, &dir)?
        .context("Managed repository binding missing; migrate or restore the original Runner journal before retrying")?;
    ensure!(
        plan.ready && plan.source == setup.repository_source && plan.branch == spec.base_branch,
        "Managed repository binding differs"
    );
    let legacy_checkpoint_parent = root.join(".checkpoint-repositories");
    let checkpoint_parent = root.join(".r");
    ensure!(
        (plan.path.parent() == Some(dir.as_path())
            || (setup.repository_source == CHECKPOINT_REPOSITORY
                && (plan.path.parent() == Some(checkpoint_parent.as_path())
                    || plan.path.parent() == Some(legacy_checkpoint_parent.as_path()))))
            && fs::canonicalize(&plan.path)? == plan.path,
        "Managed repository path replaced"
    );
    ensure!(
        git(&plan.path, &["rev-parse", "--is-bare-repository"])? == "true",
        "Managed repository identity differs"
    );
    Ok(plan.path)
}

/// Background sync uses its own short read transaction, never the Runner's
/// write connection or a second writer. An unbound missing directory is normal;
/// an existing unimported binding or an identity conflict is not silently ignored.
pub(crate) fn resolve_legacy(
    journal_path: &Path, server: &str, runner: RunnerId, spec: &WorkspaceSpec, root: &Path,
) -> Result<Option<PathBuf>> {
    let dir = directory(root, spec)?;
    let mut db = rusqlite::Connection::open_with_flags(journal_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(std::time::Duration::from_secs(3))?;
    let tx = db.transaction()?;
    let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!((21..=crate::journal::SCHEMA_VERSION).contains(&version),
        "Repository journal needs migration; start the matching Runner before sync");
    let (saved_server, saved_runner): (String, String) = tx.query_row(
        "SELECT server,runner FROM identity WHERE id=1", [], |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    ensure!(saved_server == server.trim_end_matches('/') && saved_runner == runner.to_string(),
        "Repository journal belongs to another Factory or Runner");
    if Journal::repository_binding(&tx, &dir)?.is_none() {
        match fs::symlink_metadata(&dir) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
            Ok(metadata) => ensure!(metadata.is_dir() && fs::canonicalize(&dir)? == dir,
                "Managed repository directory replaced; restore its original path before sync"),
        }
        require_no_legacy_binding(&dir)?;
        return Ok(None);
    }
    resolve(&tx, spec, root).map(Some)
        .context("Recorded repository is unavailable or changed; restore its original directory and Git repository before sync")
}

fn require_no_legacy_binding(dir: &Path) -> Result<()> {
    match fs::symlink_metadata(dir.join("binding.json")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("Cannot inspect legacy binding; restore filesystem access before retrying"),
        Ok(_) => anyhow::bail!("Unmigrated managed binding exists; migrate or restore the original Runner journal before retrying"),
    }
}
fn save(j: &Journal, r: &mut Record, p: &Plan) -> Result<()> {
    r.repository = Some(p.clone());
    tokio::task::block_in_place(|| j.save(r))
}
#[cfg(test)]
pub async fn ensure_repository(j: &Journal, r: &mut Record, args: &Args) -> Result<()> {
    ensure_repository_with_startup(j, r, args, &Default::default()).await
}

pub async fn ensure_repository_with_startup(j: &Journal, r: &mut Record, args: &Args,
    startup: &crate::startup::Updates) -> Result<()> {
    let spec = r
        .command
        .workspace_spec
        .clone()
        .context("Workspace specification missing")?;
    let Some(setup) = &spec.setup else {
        return Ok(());
    };
    if !setup.repository_path.is_empty() {
        return Ok(());
    }
    let root = args
        .workspace_root
        .as_ref()
        .context("Workspace root missing")?;
    fs::create_dir_all(root)?;
    let root = fs::canonicalize(root)?;
    if sync_commit(&setup.repository_source).is_some() {
        return resolve(&j.db, &spec, &root).map(|_| ());
    }
    let dir = directory(&root, &spec)?;
    fs::create_dir_all(&dir)?;
    ensure!(
        fs::canonicalize(&dir)? == dir,
        "Managed directory is a symlink"
    );
    if let Some(plan) = Journal::repository_binding(&j.db, &dir)? {
        let repository = resolve(&j.db, &spec, &root)?;
        save(j, r, &plan)?;
        if Path::new(&setup.repository_source).is_absolute()
            && spec.checkpoint.is_none()
            && !tokio::task::block_in_place(|| crate::workspace::has_plan(j, &r.command))?
        {
            tokio::task::block_in_place(|| refresh_local_base(
                &repository, Path::new(&setup.repository_source), &spec.base_branch,
                || startup.show("fetch", ""),
            ))?;
        }
        return Ok(());
    }
    // Historical files are never adopted by the regular read/write path.
    // A valid older journal imports its binding during its schema migration.
    require_no_legacy_binding(&dir)?;
    let mut plan = if let Some(plan) = &r.repository {
        let expected = repository_path(&root, &dir, &spec, r.command.id);
        let previous_checkpoint = root
            .join(".checkpoint-repositories")
            .join(r.command.id.to_string());
        ensure!(
            plan.source == setup.repository_source
                && plan.branch == spec.base_branch
                && (plan.path == expected
                    || plan.path == previous_checkpoint
                    || plan.path == dir.join(r.command.id.to_string())),
            "Repository plan changed"
        );
        plan.clone()
    } else {
        let plan = Plan {
            source: setup.repository_source.clone(),
            branch: spec.base_branch.clone(),
            path: repository_path(&root, &dir, &spec, r.command.id),
            attempted: false,
            ready: false,
            create_local: Path::new(&setup.repository_source).is_absolute()
                && match fs::symlink_metadata(&setup.repository_source) {
                    Err(e) => e.kind() == std::io::ErrorKind::NotFound,
                    Ok(meta) => meta.is_dir() && is_empty_directory(Path::new(&setup.repository_source))?,
                },
        };
        save(j, r, &plan)?;
        plan
    };
    if !plan.ready {
        if plan.create_local {
            startup.show("init_repository", "");
            tokio::task::block_in_place(|| {
                initialize_local(&plan.source, &plan.branch, spec.project_id)
            })?;
        }
        ensure!(!plan.attempted,"Repository creation outcome unconfirmed; retry preparation as a new command (previous attempt retained)");
        let repository_parent = plan.path.parent().context("Managed repository parent missing")?;
        fs::create_dir_all(repository_parent)?;
        ensure!(
            fs::canonicalize(repository_parent)? == repository_parent,
            "Managed repository parent is a symlink"
        );
        fs::create_dir(&plan.path)
            .context("Managed repository destination already occupied; nothing overwritten")?;
        plan.attempted = true;
        save(j, r, &plan)?;
        if plan.source == CHECKPOINT_REPOSITORY {
            let import = spec.checkpoint.as_ref().context("Checkpoint import missing")?;
            let hash = match import.commit.len() {
                40 => "--object-format=sha1",
                64 => "--object-format=sha256",
                _ => anyhow::bail!("Invalid checkpoint commit hash"),
            };
            tokio::task::block_in_place(|| git(&plan.path, &["init", "--bare", hash]))
                .context("Cannot initialize checkpoint repository")?;
            tokio::task::block_in_place(|| {
                crate::checkpoint::import_objects(&plan.path, &root, import)
            })
            .context("Cannot import checkpoint repository objects")?;
        } else if plan.source == "factory:managed" {
            startup.show("init_repository", "");
            tokio::task::block_in_place(|| -> Result<()> {
                git(
                    &plan.path,
                    &["init", "--bare", "--initial-branch", &plan.branch],
                )?;
                let tree = git(&plan.path, &["mktree"])?;
                let commit = crate::workspace::git_env(
                    &plan.path,
                    &["commit-tree", &tree, "-m", "Initialize Factory project"],
                    &[
                        ("GIT_AUTHOR_NAME", "YoloForge"),
                        ("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid"),
                        ("GIT_COMMITTER_NAME", "YoloForge"),
                        ("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid"),
                    ],
                )?;
                git(
                    &plan.path,
                    &[
                        "update-ref",
                        &format!("refs/heads/{}", plan.branch),
                        &commit,
                        &"0".repeat(commit.len()),
                    ],
                )?;
                Ok(())
            })?;
        } else {
            ensure!(
                !plan.source.is_empty() && !plan.source.starts_with('-'),
                "Invalid repository source"
            );
            let source = if Path::new(&plan.source).is_absolute() {
                git_path(Path::new(&plan.source))?
            } else {
                std::borrow::Cow::Borrowed(plan.source.as_str())
            };
            startup.show("clone", "");
            let mut command = tokio::process::Command::from(factory_platform::background_command("git"));
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("GIT_") {
                    command.env_remove(key);
                }
            }
            #[cfg(windows)]
            command.args(["-c", "core.longpaths=true"]);
            let mut diagnostic = tempfile::tempfile().context("Cannot capture Git import diagnostics")?;
            command
                .args([
                    "-c",
                    "core.hooksPath=/dev/null",
                    "clone",
                    "--bare",
                    "--no-hardlinks",
                    "--branch",
                    &plan.branch,
                    "--",
                    &source,
                ])
                .arg(git_path(&plan.path)?.as_ref())
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(diagnostic.try_clone()?)
                .env("LC_ALL", "C")
                .kill_on_drop(true);
            let status =
                tokio::time::timeout(std::time::Duration::from_secs(120), command.status())
                    .await
                    .context(
                        "Clone timed out; attempt retained, retry preparation as a new command",
                    )?
                    .map_err(|error| {
                        if error.kind() == std::io::ErrorKind::NotFound {
                            anyhow::anyhow!("Git not found on the runner; install Git and restart the runner")
                        } else {
                            anyhow::anyhow!("Git could not be started on the runner: {error}")
                        }
                    })?;
            if !status.success() {
                use std::io::{Read, Seek, SeekFrom};
                let mut output = Vec::new();
                if diagnostic.seek(SeekFrom::Start(0)).is_ok() {
                    let _ = diagnostic.take(16_384).read_to_end(&mut output);
                }
                let cause = git_import_cause(&String::from_utf8_lossy(&output));
                anyhow::bail!("Repository import failed: {cause}. No files deleted");
            }
        }
        if plan.source != CHECKPOINT_REPOSITORY {
            tokio::task::block_in_place(|| {
                git(
                    &plan.path,
                    &[
                        "rev-parse",
                        "--verify",
                        &format!("refs/heads/{}^{{commit}}", plan.branch),
                    ],
                )
            })?;
        }
        plan.ready = true;
    }
    r.repository = Some(plan);
    tokio::task::block_in_place(|| j.bind_repository(r))?;
    resolve(&j.db, &spec, &root)?;
    Ok(())
}

// Git may echo a credential-bearing URL, paths or arbitrary remote text.
// Only expose known diagnostic categories, never raw clone stderr.
fn git_import_cause(stderr: &str) -> &'static str {
    let stderr = stderr.to_ascii_lowercase();
    if stderr.contains("dubious ownership") || stderr.contains("not owned by current user") {
        "Git rejected repository ownership; check which account runs the runner"
    } else if stderr.contains("filename too long") || stderr.contains("file name too long") {
        "Git encountered a path that is too long; use a shorter repository or runner workspace path"
    } else if stderr.contains("remote branch") && stderr.contains("not found") {
        "the configured base branch is missing from the source repository"
    } else if stderr.contains("authentication failed") || stderr.contains("permission denied (publickey")
        || stderr.contains("could not read username") || stderr.contains("terminal prompts disabled")
    {
        "Git authentication failed; check credentials available to the runner"
    } else if stderr.contains("could not resolve host") || stderr.contains("could not resolve hostname")
        || stderr.contains("failed to connect")
    {
        "the runner could not reach the Git host"
    } else if stderr.contains("permission denied") || stderr.contains("access is denied") {
        "Git was denied filesystem or repository access on the runner"
    } else if stderr.contains("does not exist") || stderr.contains("not a git repository") {
        "Git could not find a repository at the configured source; check the path from the runner"
    } else {
        "Git could not clone the source; check the base branch and Git access on the runner"
    }
}

/// Refresh only the managed base ref from committed source history. An
/// existing worktree remains pinned to its original command and commit.
fn refresh_local_base(repository: &Path, source: &Path, branch: &str, fetching: impl FnOnce()) -> Result<()> {
    let source = source.canonicalize().context("The local project checkout is unavailable")?;
    let reference = format!("refs/heads/{branch}");
    let revision = format!("{reference}^{{commit}}");
    let previous = git(repository, &["rev-parse", "--verify", &revision])?;
    let current = git(&source, &["rev-parse", "--verify", &revision])
        .context("The configured base branch is missing from the local project")?;
    if previous == current {
        return Ok(());
    }
    fetching();
    crate::workspace::git_network(repository, &[
        "fetch", "--no-tags", "--no-write-fetch-head", "--no-auto-maintenance",
        "--", git_path(&source)?.as_ref(), &reference,
    ])?;
    git(repository, &["merge-base", "--is-ancestor", &previous, &current])
        .context("The local base branch diverged from the managed history; nothing was overwritten")?;
    git(repository, &["update-ref", &reference, &current, &previous])?;
    Ok(())
}
fn is_empty_directory(path: &Path) -> std::io::Result<bool> {
    Ok(fs::read_dir(path)?.next().transpose()?.is_none())
}

// Publish only a complete repository, without replacing an entry created by another process.
fn initialize_local(source: &str, branch: &str, project: ProjectId) -> Result<()> {
    // Strip trailing separators and `.` so symlink_metadata checks the actual entry.
    let target: PathBuf = Path::new(source).components().collect();
    let target = target.as_path();
    let mut existing_empty = false;
    if let Ok(metadata) = fs::symlink_metadata(target) {
        ensure!(
            !metadata.file_type().is_symlink(),
            "Project folder was replaced by a symlink"
        );
        existing_empty = metadata.is_dir() && is_empty_directory(target)?;
        if !existing_empty {
            let project_id = project.to_string();
            ensure!(
                target.join(".git").is_dir()
                    && git(target, &["config", "--local", "--get", "factory.projectId"]).ok().as_deref()
                        == Some(project_id.as_str()),
                "Project folder was occupied during creation; existing files preserved"
            );
            git(target, &["rev-parse", "--verify", &format!("refs/heads/{branch}^{{commit}}")])?;
            return Ok(());
        }
    }
    // For an existing folder, stage inside it and publish only .git. This
    // preserves the folder and does not require write access to its parent.
    let staging_parent = if existing_empty {
        target
    } else {
        let parent = target.parent().context("Project folder has no parent")?;
        fs::create_dir_all(parent).map_err(|error| {
            // The workspace result only includes the outer error. Keep the OS
            // reason before the path so it survives the result's length limit.
            anyhow::anyhow!("Cannot create project parent folder on the runner: {error}; path: {}", parent.display())
        })?;
        parent
    };
    let attempt = tempfile::Builder::new()
        .prefix(".yoloforge-create-")
        .tempdir_in(staging_parent)
        .map_err(|error| anyhow::anyhow!(
            "Cannot stage repository on the runner; check folder permissions: {error}; path: {}",
            staging_parent.display()
        ))?
        .keep();
    let publish = || -> Result<()> {
        prepare_local_repository(&attempt, branch, project)?;
        if existing_empty {
            ensure!(fs::symlink_metadata(target)?.is_dir(), "Project folder was replaced");
            for entry in fs::read_dir(target)? {
                ensure!(entry?.path() == attempt, "Project folder is no longer empty");
            }
            factory_platform::rename_noreplace(&attempt.join(".git"), &target.join(".git"))?;
            // Only remove the empty staging directory, never any files that may
            // have appeared there in the meantime.
            let _ = fs::remove_dir(&attempt);
        } else {
            factory_platform::rename_noreplace(&attempt, target)?;
        }
        Ok(())
    };
    publish().map_err(|error| anyhow::anyhow!(
        "Cannot initialize project folder: {error}; inspect and move staging folder {} before retrying",
        attempt.display()
    ))?;
    factory_platform::sync_dir(staging_parent)?;
    Ok(())
}

fn prepare_local_repository(attempt: &Path, branch: &str, project: ProjectId) -> Result<()> {
    git(attempt, &["init", "--initial-branch", branch])?;
    git(
        attempt,
        &[
            "config",
            "--local",
            "factory.projectId",
            &project.to_string(),
        ],
    )?;
    crate::workspace::git_env(
        attempt,
        &[
            "commit",
            "--allow-empty",
            "-m",
            "Initialize Factory project",
        ],
        &[
            ("GIT_AUTHOR_NAME", "YoloForge"),
            ("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid"),
            ("GIT_COMMITTER_NAME", "YoloForge"),
            ("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid"),
        ],
    )?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn clone_errors_distinguish_branch_ownership_and_windows_paths_without_echoing_urls() {
        for (stderr, expected) in [
            ("fatal: Remote branch main not found in upstream origin", "base branch"),
            ("fatal: detected dubious ownership in repository at 'C:/work/project'", "ownership"),
            ("fatal: cannot create directory: Filename too long", "too long"),
            ("fatal: Authentication failed for 'https://secret@example.invalid/repo'", "authentication"),
            ("fatal: repository 'https://secret@example.invalid/repo' does not exist", "could not find"),
        ] {
            let cause = git_import_cause(stderr);
            assert!(cause.contains(expected), "{cause}");
            assert!(!cause.contains("secret"));
        }
    }

    #[test]
    fn project_parent_failure_reports_runner_path_and_os_error() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("not-a-directory");
        fs::write(&blocked, "keep").unwrap();
        let parent = blocked.join("projects");
        let target = parent.join("example");
        let cause = fs::create_dir_all(&parent).unwrap_err().to_string();
        let error = initialize_local(target.to_str().unwrap(), "main", ProjectId::new())
            .unwrap_err().to_string();
        assert!(error.contains("on the runner"));
        assert!(error.contains(&cause));
        assert!(error.contains(parent.to_str().unwrap()));
        assert_eq!(fs::read_to_string(blocked).unwrap(), "keep");
    }

    async fn exercise(import: bool, local: bool, existing_empty: bool) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("work");
        let path = dir.path().join("journal");
        let runner = RunnerId::new();
        let project = ProjectId::new();
        let stream = StreamId::new();
        let source = if local {
            let source = dir.path().join("new-parent/new-project");
            if existing_empty {
                fs::create_dir_all(&source).unwrap();
            }
            source.to_string_lossy().into_owned()
        } else if import {
            let repo = dir.path().join("source");
            fs::create_dir(&repo).unwrap();
            git(&repo, &["init", "-b", "main"]).unwrap();
            git(
                &repo,
                &[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "commit",
                    "--allow-empty",
                    "-m",
                    "initial",
                ],
            )
            .unwrap();
            fs::write(repo.join("user-draft"), "keep").unwrap();
            repo.to_string_lossy().into_owned()
        } else {
            "factory:managed".into()
        };
        let args = Args::parse_from([
            "runner",
            "--id",
            &runner.to_string(),
            "--name",
            "test",
            "--workspace-root",
            root.to_str().unwrap(),
            "--journal",
            path.to_str().unwrap(),
        ]);
        let c:RunnerCommand=serde_json::from_value(serde_json::json!({"id":CommandId::new(),"stream_id":stream,"runner_id":runner,"ownership_epoch":1,"kind":"prepare_workspace","state":"accepted","created_unix_ms":1,"workspace_spec":{"project_id":project,"branch":format!("factory/{stream}"),"base_branch":"main","setup":{"runner_id":runner,"repository_source":source,"repository_path":"","service_registration":"","harness":null}}})).unwrap();
        let j = Journal::open(&path, &args.server, runner).unwrap();
        let mut r = j.receive(c.clone()).unwrap();
        ensure_repository(&j, &mut r, &args).await.unwrap();
        if local {
            assert!(Path::new(&source).join(".git").is_dir());
            assert_eq!(git(Path::new(&source), &["rev-list", "--count", "main"]).unwrap(), "1");
            assert!(git(Path::new(&source), &["ls-tree", "-r", "main"]).unwrap().is_empty());
        }
        let resolved = resolve(&j.db, c.workspace_spec.as_ref().unwrap(), &root).unwrap();
        let head = git(&resolved, &["rev-parse", "main"]).unwrap();
        let CommandOutput::Workspace { workspace } = crate::workspace::prepare(&j, &c, None, &root)
        else {
            panic!("managed workspace")
        };
        fs::write(Path::new(&workspace.path).join("draft"), "user").unwrap();
        drop(j);
        let j = Journal::open(&path, &args.server, runner).unwrap();
        let mut r = j.receive(c.clone()).unwrap();
        ensure_repository(&j, &mut r, &args).await.unwrap();
        assert_eq!(git(&resolved, &["rev-parse", "main"]).unwrap(), head);
        assert_eq!(
            fs::read_to_string(Path::new(&workspace.path).join("draft")).unwrap(),
            "user"
        );
        let mut other = c.clone();
        other.id = CommandId::new();
        other
            .workspace_spec
            .as_mut()
            .unwrap()
            .setup
            .as_mut()
            .unwrap()
            .repository_source = "different".into();
        let mut record = j.receive(other).unwrap();
        assert!(ensure_repository(&j, &mut record, &args).await.is_err());
        if import {
            assert_eq!(
                fs::read_to_string(Path::new(&source).join("user-draft")).unwrap(),
                "keep"
            );
            assert!(!Path::new(&workspace.path).join("user-draft").exists());
            let source = Path::new(&source);
            fs::write(source.join("new-file"), "new committed source").unwrap();
            git(source, &["add", "new-file"]).unwrap();
            git(source, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-m", "new source"]).unwrap();
            let next = git(source, &["rev-parse", "HEAD"]).unwrap();
            let mut fresh = c.clone();
            fresh.id = CommandId::new();
            fresh.stream_id = StreamId::new();
            fresh.workspace_spec.as_mut().unwrap().branch = format!("factory/{}", fresh.stream_id);
            let mut record = j.receive(fresh).unwrap();
            ensure_repository(&j, &mut record, &args).await.unwrap();
            assert_eq!(git(&resolved, &["rev-parse", "main"]).unwrap(), next);
            assert_eq!(git(Path::new(&workspace.path), &["rev-parse", "HEAD"]).unwrap(), head);
            assert_eq!(fs::read_to_string(source.join("user-draft")).unwrap(), "keep");
        }
        let mut occupied = c;
        occupied.id = CommandId::new();
        occupied.workspace_spec.as_mut().unwrap().project_id = ProjectId::new();
        let target = directory(&root, occupied.workspace_spec.as_ref().unwrap()).unwrap()
            .join(occupied.id.to_string());
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("existing"), "keep").unwrap();
        let mut record = j.receive(occupied).unwrap();
        assert!(ensure_repository(&j, &mut record, &args).await.is_err());
        assert_eq!(fs::read_to_string(target.join("existing")).unwrap(), "keep");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn empty_project_manages_its_own_repository_and_preserves_work_after_restart() {
        exercise(false, false, false).await;
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn import_preserves_source_and_refuses_occupied_or_rebound_destinations() {
        exercise(true, false, false).await;
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn requested_missing_folder_is_created_and_recovers_after_restart() {
        exercise(false, true, false).await;
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn existing_empty_folder_gets_initial_commit_and_workspace() {
        exercise(false, true, true).await;
    }
    #[cfg(unix)]
    #[test]
    fn local_initialization_keeps_the_existing_empty_directory() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("existing");
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        let original = fs::File::open(&path).unwrap().metadata().unwrap();
        let parent_permissions = fs::metadata(dir.path()).unwrap().permissions();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();

        let result = initialize_local(path.to_str().unwrap(), "main", ProjectId::new());
        fs::set_permissions(dir.path(), parent_permissions).unwrap();
        result.unwrap();

        let current = fs::metadata(&path).unwrap();
        assert_eq!(
            (current.dev(), current.ino()),
            (original.dev(), original.ino())
        );
        assert_eq!(current.mode(), original.mode());
        let entries: Vec<_> = fs::read_dir(&path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, [std::ffi::OsString::from(".git")]);
    }
    #[test]
    fn local_initialization_reconciles_its_own_folder_and_never_adopts_occupied_paths() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project");
        let project = ProjectId::new();
        initialize_local(path.to_str().unwrap(), "main", project).unwrap();
        fs::write(path.join("draft"), "preserve").unwrap();
        initialize_local(path.to_str().unwrap(), "main", project).unwrap();
        assert!(initialize_local(path.to_str().unwrap(), "main", ProjectId::new()).is_err());
        assert_eq!(fs::read_to_string(path.join("draft")).unwrap(), "preserve");
        let occupied = dir.path().join("occupied");
        fs::create_dir(&occupied).unwrap();
        fs::write(occupied.join("file"), "user").unwrap();
        assert!(initialize_local(occupied.to_str().unwrap(), "main", project).is_err());
        assert!(!occupied.join(".git").exists());
    }
}
