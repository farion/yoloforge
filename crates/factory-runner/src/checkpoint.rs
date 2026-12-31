//! Snapshot to independent Git objects/ref and bundle; never mutate HEAD, index or worktree.
use crate::{
    journal::{Journal, Record},
    workspace::{self, git, git_env, git_path},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub(crate) spec: CheckpointSpec,
    pub(crate) workspace: Workspace,
    pub(crate) directory: PathBuf,
    pub(crate) parent: String,
    pub(crate) tree: String,
    pub(crate) commit: String,
    pub(crate) artifact: Option<GitCheckpoint>,
}

fn save_plan(journal: &Journal, record: &mut Record, plan: &Plan) -> Result<()> {
    let previous = record.checkpoint.replace(plan.clone());
    if let Err(error) = journal.save(record) {
        // A failed transaction must not poison subsequent saves of this command.
        record.checkpoint = previous;
        return Err(error);
    }
    Ok(())
}
pub async fn execute(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    spec: &CheckpointSpec,
) -> CommandOutput {
    let checked = async {
        ensure!(
            spec.command_id == record.command.id,
            "Foreign checkpoint context"
        );
        for proof in &spec.stopped_runtimes {
            crate::containment::verify_removed(args, record.command.stream_id, proof).await?;
        }
        tokio::task::block_in_place(|| capture(journal, record, args, spec))
    }
    .await;
    match checked {
        Ok(checkpoint) => CommandOutput::Checkpoint { checkpoint },
        Err(e) => CommandOutput::CheckpointError {
            checkpoint_error: e.to_string().chars().take(240).collect(),
        },
    }
}
fn digest(path: &Path) -> Result<(String, u64)> {
    ensure!(
        !fs::symlink_metadata(path)?.file_type().is_symlink(),
        "Artifact is a symlink"
    );
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut size = 0;
    let mut bytes = [0u8; 65536];
    loop {
        let count = file.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        hash.update(&bytes[..count]);
        size += count as u64;
    }
    Ok((format!("{:x}", hash.finalize()), size))
}
pub fn bundle_bytes(artifact: &GitCheckpoint) -> Result<Vec<u8>> {
    ensure!(
        artifact.bundle_bytes <= CHECKPOINT_BUNDLE_LIMIT as u64,
        "Checkpoint bundle exceeds 64 MiB transfer limit"
    );
    let path = Path::new(&artifact.bundle_path);
    let (sha, size) = digest(path)?;
    ensure!(
        sha == artifact.bundle_sha256 && size == artifact.bundle_bytes,
        "Checkpoint bundle modified before upload"
    );
    let bytes = fs::read(path)?;
    ensure!(
        bytes.len() as u64 == size && format!("{:x}", Sha256::digest(&bytes)) == sha,
        "Checkpoint bundle changed during read"
    );
    Ok(bytes)
}
pub fn install_bundle(root: &Path, import: &CheckpointImport, bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() <= CHECKPOINT_BUNDLE_LIMIT
            && bytes.len() as u64 == import.bundle_bytes
            && format!("{:x}", Sha256::digest(bytes)) == import.bundle_sha256,
        "Downloaded checkpoint digest differs"
    );
    fs::create_dir_all(root)?;
    let inbox = crate::paths::group(&fs::canonicalize(root)?, ".checkpoint-inbox");
    factory_platform::private_dir(&inbox)?;
    ensure!(
        !fs::symlink_metadata(&inbox)?.file_type().is_symlink(),
        "Checkpoint inbox is a symlink"
    );
    persist_bytes(
        &inbox.join(format!(
            "{}.bundle",
            crate::paths::name(root, import.command_id)?
        )),
        bytes,
    )
}
pub fn import_objects(repository: &Path, root: &Path, import: &CheckpointImport) -> Result<String> {
    let bundle = crate::paths::group(root, ".checkpoint-inbox").join(format!(
        "{}.bundle",
        crate::paths::name(root, import.command_id)?
    ));
    let (sha, size) = digest(&bundle)?;
    ensure!(
        sha == import.bundle_sha256 && size == import.bundle_bytes,
        "Imported checkpoint digest differs"
    );
    let file = git_path(&bundle)?;
    let heads = git(repository, &["bundle", "list-heads", &file])?;
    let standard = format!("refs/yoloforge/checkpoints/{}", import.command_id);
    let direct = direct_snapshot_ref(import.command_id);
    let reference = if heads == format!("{} {}", import.commit, direct) {
        direct
    } else {
        standard
    };
    ensure!(
        heads == format!("{} {}", import.commit, reference),
        "Bundle does not contain the pinned checkpoint ref"
    );
    git(repository, &["bundle", "verify", &file])?;
    git(
        repository,
        &[
            "fetch",
            "--no-tags",
            "--no-write-fetch-head",
            "--no-auto-maintenance",
            &file,
            &reference,
        ],
    )?;
    ensure!(
        git(
            repository,
            &[
                "rev-parse",
                "--verify",
                &format!("{}^{{commit}}", import.commit)
            ]
        )? == import.commit,
        "Imported commit differs"
    );
    Ok(import.commit.clone())
}

fn direct_snapshot_ref(id: CommandId) -> String {
    format!("refs/yoloforge/direct-snapshots/{id}")
}

/// Direct imports start at the reviewed tree, but their inherited changes must
/// still be included in the new Intent's first review and publication.
pub(crate) fn publication_base(
    repository: &Path,
    root: &Path,
    import: Option<&CheckpointImport>,
    checkout_base: String,
) -> Result<String> {
    let Some(import) = import.filter(|i| i.commit == checkout_base) else {
        return Ok(checkout_base);
    };
    let bundle = crate::paths::group(root, ".checkpoint-inbox").join(format!(
        "{}.bundle",
        crate::paths::name(root, import.command_id)?
    ));
    if !bundle.try_exists()? {
        return Ok(checkout_base);
    }
    let heads = git(repository, &["bundle", "list-heads", &git_path(&bundle)?])?;
    if heads
        == format!(
            "{} {}",
            import.commit,
            direct_snapshot_ref(import.command_id)
        )
    {
        ensure!(
            digest(&bundle)? == (import.bundle_sha256.clone(), import.bundle_bytes),
            "Direct bundle digest differs"
        );
        return git(repository, &["rev-parse", &format!("{}^1", import.commit)]);
    }
    Ok(checkout_base)
}
fn persist_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if fs::symlink_metadata(path).is_ok() {
        ensure!(
            fs::symlink_metadata(path)?.is_file()
                && !fs::symlink_metadata(path)?.file_type().is_symlink()
                && fs::read(path)? == bytes,
            "Existing manifest differs; refusing overwrite"
        );
        return Ok(());
    }
    let parent = path.parent().context("Artifact parent missing")?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(path)?;
    factory_platform::sync_dir(parent)?;
    Ok(())
}
fn capture(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    spec: &CheckpointSpec,
) -> Result<GitCheckpoint> {
    capture_snapshot(journal, record, args, spec, None)
}

fn capture_snapshot(
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    spec: &CheckpointSpec,
    pinned_snapshot: Option<&str>,
) -> Result<GitCheckpoint> {
    let root = args
        .workspace_root
        .as_deref()
        .context("Workspace root missing")?;
    let work = workspace::existing(journal, &record.command, args.repositories.as_deref(), root)?;
    let path = Path::new(&work.path);
    let common = workspace::common_dir(path)?;
    let mut plan = if let Some(plan) = &record.checkpoint {
        ensure!(
            plan.spec == *spec && plan.workspace == work,
            "Checkpoint identity changed"
        );
        plan.clone()
    } else {
        let published = if spec.committed_only
            && spec.project_result.is_some()
            && record
                .command
                .workspace_spec
                .as_ref()
                .and_then(|w| w.setup.as_ref())
                .is_some_and(|s| s.repository_source == "factory:managed")
        {
            crate::publication::managed_export_commit(journal, &record.command, &common)?
        } else {
            None
        };
        let parent = match (&published, pinned_snapshot) {
            (_, Some(commit)) => git(path, &["rev-parse", &format!("{commit}^1")])?,
            (Some(commit), None) => commit.clone(),
            (None, None) => git(path, &["rev-parse", "--verify", "HEAD^{commit}"])?,
        };
        let tree = if let Some(commit) = pinned_snapshot {
            git(path, &["rev-parse", &format!("{commit}^{{tree}}")])?
        } else if spec.committed_only {
            if spec.project_result.is_some() {
                ensure!(
                    published.is_some() || git(path, &["status", "--porcelain", "--untracked-files=all"])?.is_empty(),
                    "Commit the intended changes in this worktree before exporting the project result"
                );
                git(
                    path,
                    &["merge-base", "--is-ancestor", &work.base_commit, &parent],
                )
                .context("Result commit is not based on the imported project checkpoint")?;
            }
            ensure!(
                !git(path, &["ls-tree", "-r", &parent])?
                    .lines()
                    .any(|line| line.starts_with("160000 ")),
                "Submodules require separate checkpoints"
            );
            git(path, &["rev-parse", &format!("{parent}^{{tree}}")])?
        } else {
            ensure!(
                git(path, &["ls-files", "--unmerged"])?.is_empty(),
                "Resolve index conflicts before checkpointing"
            );
            ensure!(
                !git(path, &["ls-files", "--stage"])?
                    .lines()
                    .any(|l| l.starts_with("160000 ")),
                "Submodules require separate checkpoints"
            );
            let temp = tempfile::tempdir()?;
            let index = temp.path().join("index");
            let index = git_path(&index)?;
            let env = [("GIT_INDEX_FILE", index.as_ref())];
            git_env(path, &["read-tree", &parent], &env)?;
            git_env(path, &["add", "--all", "--", "."], &env)?;
            ensure!(
                !git_env(path, &["ls-files", "--stage"], &env)?
                    .lines()
                    .any(|l| l.starts_with("160000 ")),
                "Nested repositories require separate checkpoints"
            );
            let tree = git_env(path, &["write-tree"], &env)?;
            // Detect changes during capture without touching the user's index.
            git_env(path, &["add", "--all", "--", "."], &env)?;
            ensure!(
                git_env(path, &["write-tree"], &env)? == tree
                    && git(path, &["rev-parse", "HEAD"])? == parent,
                "Workspace changed during capture"
            );
            tree
        };
        let date = format!("@{} +0000", record.command.created_unix_ms / 1000);
        let message = format!("YoloForge checkpoint {}", record.command.id);
        let commit = if let Some(commit) = pinned_snapshot {
            commit.to_owned()
        } else {
            git_env(
                path,
                &["commit-tree", &tree, "-p", &parent, "-m", &message],
                &[
                    ("GIT_AUTHOR_NAME", "YoloForge"),
                    ("GIT_AUTHOR_EMAIL", "checkpoint@yoloforge.invalid"),
                    ("GIT_COMMITTER_NAME", "YoloForge"),
                    ("GIT_COMMITTER_EMAIL", "checkpoint@yoloforge.invalid"),
                    ("GIT_AUTHOR_DATE", &date),
                    ("GIT_COMMITTER_DATE", &date),
                ],
            )?
        };
        let directory = crate::paths::group(&fs::canonicalize(root)?, ".checkpoints")
            .join(crate::paths::name(root, record.command.id)?);
        ensure!(
            fs::symlink_metadata(&directory).is_err(),
            "Unjournaled checkpoint directory exists"
        );
        let plan = Plan {
            spec: spec.clone(),
            workspace: work.clone(),
            directory,
            parent,
            tree,
            commit,
            artifact: None,
        };
        save_plan(journal, record, &plan)?;
        plan
    };
    let reference = if pinned_snapshot.is_some() {
        direct_snapshot_ref(record.command.id)
    } else {
        format!("refs/yoloforge/checkpoints/{}", record.command.id)
    };
    let current = git(
        path,
        &["for-each-ref", "--format=%(objectname)", &reference],
    )?;
    if current.is_empty() {
        git(
            path,
            &[
                "update-ref",
                &reference,
                &plan.commit,
                &"0".repeat(plan.commit.len()),
            ],
        )?;
    } else {
        ensure!(
            current == plan.commit,
            "Checkpoint ref changed; refusing overwrite"
        );
    }
    let parent = plan.directory.parent().unwrap();
    fs::create_dir_all(parent)?;
    ensure!(
        !fs::symlink_metadata(parent)?.file_type().is_symlink(),
        "Checkpoint parent is a symlink"
    );
    factory_platform::private_dir(&plan.directory)?;
    ensure!(
        !fs::symlink_metadata(&plan.directory)?
            .file_type()
            .is_symlink(),
        "Checkpoint directory is a symlink"
    );
    let bundle = plan.directory.join("checkpoint.bundle");
    if fs::symlink_metadata(&bundle).is_err() {
        let temp = tempfile::tempdir_in(&plan.directory)?;
        let temp_bundle = temp.path().join("bundle");
        let git_bundle = git_path(&temp_bundle)?;
        create_bundle(&common, &git_bundle, &reference, &plan.commit)?;
        let (sha, size) = digest(&temp_bundle)?;
        ensure!(
            size <= CHECKPOINT_BUNDLE_LIMIT as u64,
            "Checkpoint bundle exceeds 64 MiB transfer limit"
        );
        let artifact = GitCheckpoint {
            commit: plan.commit.clone(),
            parent: plan.parent.clone(),
            tree: plan.tree.clone(),
            bundle_path: bundle.to_string_lossy().into(),
            bundle_sha256: sha,
            bundle_bytes: size,
            // Legacy receipts retain their original exported manifest path.
            // New checkpoints have one authority: the relational journal.
            manifest_path: plan
                .artifact
                .as_ref()
                .map(|a| a.manifest_path.clone())
                .unwrap_or_default(),
        };
        if let Some(previous) = &plan.artifact {
            ensure!(
                previous == &artifact,
                "Rebuilt bundle differs from persisted intent"
            );
        }
        plan.artifact = Some(artifact);
        save_plan(journal, record, &plan)?;
        // FlushFileBuffers on Windows requires a handle with write access.
        fs::OpenOptions::new()
            .write(true)
            .open(&temp_bundle)?
            .sync_all()?;
        fs::hard_link(&temp_bundle, &bundle)?;
        factory_platform::sync_dir(&plan.directory)?;
    }
    let artifact = plan
        .artifact
        .context("Unjournaled bundle exists; refusing adoption")?;
    let (sha, size) = digest(&bundle)?;
    ensure!(
        sha == artifact.bundle_sha256 && size == artifact.bundle_bytes,
        "Checkpoint bundle modified"
    );
    Ok(artifact)
}

fn create_bundle(repository: &Path, bundle: &str, reference: &str, _commit: &str) -> Result<()> {
    // Git for Windows can resolve a commit in a long repository path but fail
    // to enumerate it during bundle creation, even with core.longpaths=true.
    // Use the same isolated export layout as project sync. Fetch the pinned
    // commit, not a possibly changed source ref; preserve the checkpoint ref
    // name because Direct imports use it to identify their publication base.
    #[cfg(windows)]
    let staging = tempfile::tempdir()?;
    #[cfg(windows)]
    let staging_root = fs::canonicalize(staging.path())?;
    #[cfg(windows)]
    let repository = {
        crate::project_sync::init(&staging_root, _commit)
            .context("Preparing Windows checkpoint bundle export")?;
        crate::project_sync::fetch(&staging_root, repository, &format!("{_commit}:{reference}"))
            .context("Fetching pinned checkpoint for Windows bundle export")?;
        staging_root.as_path()
    };
    workspace::git_bulk(repository, &["bundle", "create", bundle, reference])
        .context("Creating checkpoint bundle")?;
    workspace::git_bulk(repository, &["bundle", "verify", bundle])
        .context("Verifying checkpoint bundle")?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/checkpoint/tests.rs"]
mod tests;
