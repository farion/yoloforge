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
    let inbox = fs::canonicalize(root)?.join(".checkpoint-inbox");
    factory_platform::private_dir(&inbox)?;
    ensure!(
        !fs::symlink_metadata(&inbox)?.file_type().is_symlink(),
        "Checkpoint inbox is a symlink"
    );
    persist_bytes(&inbox.join(format!("{}.bundle", import.command_id)), bytes)
}
pub fn import_objects(repository: &Path, root: &Path, import: &CheckpointImport) -> Result<String> {
    let bundle = root
        .join(".checkpoint-inbox")
        .join(format!("{}.bundle", import.command_id));
    let (sha, size) = digest(&bundle)?;
    ensure!(
        sha == import.bundle_sha256 && size == import.bundle_bytes,
        "Imported checkpoint digest differs"
    );
    let file = git_path(&bundle)?;
    let heads = git(repository, &["bundle", "list-heads", &file])?;
    let standard = format!("refs/yoloforge/checkpoints/{}", import.command_id);
    let direct = direct_snapshot_ref(import.command_id);
    let reference = if heads == format!("{} {}", import.commit, direct) { direct } else { standard };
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
pub(crate) fn publication_base(repository: &Path, root: &Path, import: Option<&CheckpointImport>, checkout_base: String) -> Result<String> {
    let Some(import) = import.filter(|i| i.commit == checkout_base) else { return Ok(checkout_base); };
    let bundle = root.join(".checkpoint-inbox").join(format!("{}.bundle", import.command_id));
    if !bundle.try_exists()? { return Ok(checkout_base); }
    let heads = git(repository, &["bundle", "list-heads", &git_path(&bundle)?])?;
    if heads == format!("{} {}", import.commit, direct_snapshot_ref(import.command_id)) {
        ensure!(digest(&bundle)? == (import.bundle_sha256.clone(), import.bundle_bytes), "Direct bundle digest differs");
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
    journal: &Journal, record: &mut Record, args: &Args, spec: &CheckpointSpec,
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
        let published = if spec.committed_only && spec.project_result.is_some()
            && record.command.workspace_spec.as_ref().and_then(|w| w.setup.as_ref())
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
                git(path, &["merge-base", "--is-ancestor", &work.base_commit, &parent])
                    .context("Result commit is not based on the imported project checkpoint")?;
            }
            ensure!(
                !git(path, &["ls-tree", "-r", &parent])?.lines().any(|line| line.starts_with("160000 ")),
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
        let commit = if let Some(commit) = pinned_snapshot { commit.to_owned() } else { git_env(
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
        )? };
        let directory = fs::canonicalize(root)?
            .join(".checkpoints")
            .join(record.command.id.to_string());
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
    let reference = if pinned_snapshot.is_some() { direct_snapshot_ref(record.command.id) }
        else { format!("refs/yoloforge/checkpoints/{}", record.command.id) };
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
            manifest_path: plan.artifact.as_ref().map(|a| a.manifest_path.clone()).unwrap_or_default(),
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
// Historical bundle fixtures only. There is no Chat runtime snapshot producer.
pub(crate) fn capture_direct(journal: &Journal, record: &mut Record, args: &Args) -> Result<()> {
    let id = record.command.id;
    let snapshot = crate::publication::prepared_snapshot(journal, id)?;
    let workspace = record.command.workspace_spec.as_ref().context("Direct workspace missing")?;
    let agent = record.command.agent_spec.as_ref().context("Direct agent missing")?;
    let context = CheckpointContext {
        project_id: workspace.project_id,
        stream_id: record.command.stream_id,
        goal: agent.user_prompt.as_ref().unwrap_or(&agent.prompt).clone(),
        ticket_ids: vec![],
        branch: workspace.branch.clone(),
        predecessor_checkpoint: workspace.checkpoint.clone(),
        profile: agent.profile.clone(),
        knowledge: String::new(),
        archives_may_be_incomplete: true,
    };
    let spec = CheckpointSpec { command_id: id, source_commands: vec![id], stopped_runtimes: vec![],
        context: serde_json::to_value(context)?.to_string(), committed_only: true, project_result: None };
    capture_snapshot(journal, record, args, &spec, Some(&snapshot))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    #[cfg(windows)]
    #[test]
    fn windows_checkpoint_bundle_exports_pinned_commit_from_long_repository_path() {
        let parent = tempfile::tempdir().unwrap();
        let mut repository = fs::canonicalize(parent.path()).unwrap();
        // The metadata root fits MAX_PATH, but refs and object filenames do
        // not, matching the runner's .project-sync/<project> layout.
        while repository.as_os_str().len() < 230 {
            repository.push("sync");
        }
        fs::create_dir_all(&repository).unwrap();
        git(&repository, &["init", "--bare"]).unwrap();
        git(&repository, &["config", "user.name", "Test"]).unwrap();
        git(&repository, &["config", "user.email", "test@example.invalid"]).unwrap();
        let blob = workspace::git_input(&repository, &["hash-object", "-w", "--stdin"], b"pinned").unwrap();
        let tree = workspace::git_input(&repository, &["mktree"],
            format!("100644 blob {blob}\tresult\n").as_bytes()).unwrap();
        let commit = git(&repository, &["commit-tree", &tree, "-m", "Pinned snapshot"]).unwrap();
        let reference = "refs/yoloforge/direct-snapshots/test";
        git(&repository, &["update-ref", reference, &commit]).unwrap();
        let later = git(&repository, &["commit-tree", &tree, "-p", &commit, "-m", "Later changes"]).unwrap();
        git(&repository, &["update-ref", reference, &later]).unwrap();
        fs::write(repository.join("user-notes"), "user changes").unwrap();
        let bundle = repository.join("snapshot.bundle");
        let common = workspace::common_dir(&repository).unwrap();
        create_bundle(&common, &git_path(&bundle).unwrap(), reference, &commit).unwrap();
        let imported = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(imported.path()).unwrap();
        crate::project_sync::init(&root, &commit).unwrap();
        assert_eq!(git(&root, &["bundle", "list-heads", &git_path(&bundle).unwrap()]).unwrap(),
            format!("{commit} {reference}"));
        workspace::git_bulk(&root, &["bundle", "unbundle", &git_path(&bundle).unwrap()]).unwrap();
        assert_eq!(git(&root, &["show", &format!("{commit}:result")]).unwrap(), "pinned");
        fs::remove_file(bundle).unwrap();
        assert_eq!(git(&repository, &["rev-parse", reference]).unwrap(), later);
        assert_eq!(fs::read_to_string(repository.join("user-notes")).unwrap(), "user changes");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dirty_snapshot_preserves_index_and_worktree_imports_and_replays_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repository");
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-b", "main"]).unwrap();
        // Test Git commands ignore global configuration. Keep symlinks enabled
        // in both repositories even when Git for Windows defaults to false.
        git(&repo, &["config", "--local", "core.symlinks", "true"]).unwrap();
        git(&repo, &["config", "user.name", "Test"]).unwrap();
        git(&repo, &["config", "user.email", "test@example.invalid"]).unwrap();
        fs::write(repo.join("tracked"), "initial").unwrap();
        fs::write(repo.join("deleted"), "remove me").unwrap();
        fs::write(repo.join(".gitignore"), "ignored\n").unwrap();
        git(&repo, &["add", "."]).unwrap();
        git(&repo, &["commit", "-m", "initial"]).unwrap();
        let runner = RunnerId::new();
        let stream = StreamId::new();
        let project = ProjectId::new();
        let mapping = dir.path().join("mapping.json");
        fs::write(
            &mapping,
            serde_json::json!({project.to_string():repo}).to_string(),
        )
        .unwrap();
        let root = dir.path().join("worktrees");
        let db = dir.path().join("journal");
        let journal = Journal::open(&db, "http://localhost:7432", runner).unwrap();
        let mut cmd = RunnerCommand {
            intent_key: None,
            id: CommandId::new(),
            stream_id: stream,
            runner_id: runner,
            ownership_epoch: 1,
            kind: CommandKind::PrepareWorkspace,
            state: CommandState::Accepted,
            result: None,
            workspace_spec: Some(WorkspaceSpec {
                target_git: None,
                setup: None,
                checkpoint: None,
                project_id: project,
                branch: format!("factory/{stream}"),
                base_branch: "main".into(),
            }),
            agent_spec: None,
            agent_progress: None,
            created_unix_ms: 1770000000000,
        };
        let CommandOutput::Workspace { workspace: work } =
            workspace::prepare(&journal, &cmd, Some(&mapping), &root)
        else {
            panic!("prepare failed")
        };
        let path = Path::new(&work.path);
        fs::write(path.join("tracked"), "staged version").unwrap();
        git(path, &["add", "tracked"]).unwrap();
        fs::write(path.join("tracked"), "working version").unwrap();
        fs::remove_file(path.join("deleted")).unwrap();
        fs::write(path.join("untracked-ü"), [0, 1, 2, 255]).unwrap();
        fs::write(path.join("ignored"), "do not archive").unwrap();
        crate::test_symlink_file("tracked", path.join("link")).unwrap();
        let head = git(path, &["rev-parse", "HEAD"]).unwrap();
        let status = git(path, &["status", "--porcelain=v1"]).unwrap();
        let staged = git(path, &["diff", "--cached", "--binary"]).unwrap();
        cmd.id = CommandId::new();
        cmd.kind = CommandKind::Checkpoint;
        let mut record = journal.receive(cmd.clone()).unwrap();
        let args = Args::try_parse_from([
            "factory-runner",
            "--id",
            &runner.to_string(),
            "--name",
            "test",
            "--repositories",
            mapping.to_str().unwrap(),
            "--workspace-root",
            root.to_str().unwrap(),
        ])
        .unwrap();
        let spec = CheckpointSpec {
            committed_only: false,
            project_result: None,
            command_id: cmd.id,
            source_commands: vec![],
            stopped_runtimes: vec![],
            context: serde_json::to_value(CheckpointContext {
                project_id: cmd.workspace_spec.as_ref().unwrap().project_id,
                stream_id: cmd.stream_id,
                goal: "test context".into(),
                ticket_ids: vec![],
                branch: cmd.workspace_spec.as_ref().unwrap().branch.clone(),
                predecessor_checkpoint: None,
                profile: ExecutionProfile::default(),
                knowledge: String::new(),
                archives_may_be_incomplete: false,
            }).unwrap().to_string(),
        };
        // A rejected plan must leave the record saveable, including on the
        // next poll after an optional Direct snapshot failed.
        let invalid = CheckpointSpec { context: String::new(), ..spec.clone() };
        assert!(capture(&journal, &mut record, &args, &invalid).is_err());
        assert!(record.checkpoint.is_none());
        journal.save(&record).unwrap();
        let result = capture(&journal, &mut record, &args, &spec).unwrap();
        assert!(result.manifest_path.is_empty());
        assert!(!Path::new(&result.bundle_path).parent().unwrap().join("manifest.json").exists());
        assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(git(path, &["status", "--porcelain=v1"]).unwrap(), status);
        assert_eq!(
            git(path, &["diff", "--cached", "--binary"]).unwrap(),
            staged
        );
        let imported = dir.path().join("imported");
        fs::create_dir(&imported).unwrap();
        git(&imported, &["init"]).unwrap();
        git(&imported, &["config", "--local", "core.symlinks", "true"]).unwrap();
        git(
            &imported,
            &[
                "fetch",
                &git_path(Path::new(&result.bundle_path)).unwrap(),
                &format!("refs/yoloforge/checkpoints/{}", cmd.id),
            ],
        )
        .unwrap();
        let link = git(&imported, &["ls-tree", &result.commit, "--", "link"]).unwrap();
        assert!(link.starts_with("120000 blob "), "Expected a Git symlink: {link}");
        git(&imported, &["checkout", "--detach", &result.commit]).unwrap();
        assert_eq!(
            fs::read_to_string(imported.join("tracked")).unwrap(),
            "working version"
        );
        assert_eq!(
            fs::read(imported.join("untracked-ü")).unwrap(),
            vec![0, 1, 2, 255]
        );
        assert_eq!(
            fs::read_link(imported.join("link")).unwrap(),
            Path::new("tracked")
        );
        assert!(!imported.join("deleted").exists());
        assert!(!imported.join("ignored").exists());
        // Automatic transfer uses committed files only and the target has no
        // mapping, clone or access to the source folder.
        let mut automatic = cmd.clone();
        automatic.id = CommandId::new();
        let mut auto_record = journal.receive(automatic.clone()).unwrap();
        let committed = capture(&journal, &mut auto_record, &args, &CheckpointSpec {
            command_id: automatic.id, committed_only: true, ..spec.clone()
        }).unwrap();
        let mut result_cmd = automatic.clone();
        result_cmd.id = CommandId::new();
        let mut result_record = journal.receive(result_cmd.clone()).unwrap();
        let error = capture(&journal, &mut result_record, &args, &CheckpointSpec {
            command_id: result_cmd.id, committed_only: true,
            project_result: Some(ProjectCheckpointOrigin {
                runner_id: runner, repository: "/source".into(),
                repository_path: String::new(), base_branch: "main".into(),
            }),
            ..spec.clone()
        }).unwrap_err();
        assert!(error.to_string().contains("Commit the intended changes"));
        let import = CheckpointImport {
            command_id: automatic.id, commit: committed.commit.clone(),
            bundle_sha256: committed.bundle_sha256.clone(), bundle_bytes: committed.bundle_bytes,
        };
        let target = RunnerId::new();
        // Exercise a deeply nested workspace root. Managed checkpoint
        // repositories must keep Git metadata in their separate flat layout.
        let target_root = fs::canonicalize(dir.path()).unwrap()
            .join("target")
            .join("checkpoint-handoff".repeat(5));
        install_bundle(&target_root, &import, &bundle_bytes(&committed).unwrap()).unwrap();
        let target_journal = Journal::open(&dir.path().join("target.sqlite3"), &args.server, target).unwrap();
        let mut target_command = cmd.clone();
        target_command.id = CommandId::new();
        target_command.runner_id = target;
        target_command.kind = CommandKind::PrepareWorkspace;
        target_command.ownership_epoch = 2;
        let workspace_spec = target_command.workspace_spec.as_mut().unwrap();
        workspace_spec.branch = format!("factory/{stream}-epoch-2");
        workspace_spec.setup = Some(ProjectSetup {
            runner_id: target, repository_source: CHECKPOINT_REPOSITORY.into(),
            repository_path: String::new(), service_registration: String::new(), harness: None,
        });
        workspace_spec.checkpoint = Some(import);
        let mut record = target_journal.receive(target_command.clone()).unwrap();
        let target_args = Args { id: target, repositories: None, workspace_root: Some(target_root.clone()), ..args.clone() };
        crate::managed::ensure_repository(&target_journal, &mut record, &target_args).await.unwrap();
        let prepared = workspace::prepare(&target_journal, &target_command, None, &target_root);
        let CommandOutput::Workspace { workspace } = prepared
        else { panic!("checkpoint did not prepare a new target workspace: {prepared:?}") };
        let restored = Path::new(&workspace.path);
        assert_eq!(fs::read_to_string(restored.join("tracked")).unwrap(), "initial");
        assert!(restored.join("deleted").exists());
        assert!(!restored.join("untracked-ü").exists());
        fs::write(restored.join("tracked"), "remote result").unwrap();
        git(restored, &["add", "tracked"]).unwrap();
        git(restored, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-m", "remote result"]).unwrap();
        let mut result_command = target_command.clone();
        result_command.id = CommandId::new();
        result_command.kind = CommandKind::Checkpoint;
        let mut result_record = target_journal.receive(result_command.clone()).unwrap();
        let result_checkpoint = capture(&target_journal, &mut result_record, &target_args, &CheckpointSpec {
            command_id: result_command.id, committed_only: true,
            project_result: Some(ProjectCheckpointOrigin {
                runner_id: runner, repository: "/source".into(),
                repository_path: String::new(), base_branch: "main".into(),
            }),
            ..spec.clone()
        }).unwrap();
        assert_eq!(git(restored, &["show", &format!("{}:tracked", result_checkpoint.commit)]).unwrap(), "remote result");
        assert_eq!(fs::read_to_string(path.join("tracked")).unwrap(), "working version");
        let returned = CheckpointImport {
            command_id: result_command.id, commit: result_checkpoint.commit.clone(),
            bundle_sha256: result_checkpoint.bundle_sha256.clone(), bundle_bytes: result_checkpoint.bundle_bytes,
        };
        install_bundle(&root, &returned, &bundle_bytes(&result_checkpoint).unwrap()).unwrap();
        let mut return_spec = cmd.workspace_spec.clone().unwrap();
        return_spec.checkpoint = Some(returned);
        return_spec.setup = Some(ProjectSetup {
            runner_id: runner, repository_source: CHECKPOINT_RETURN.into(),
            repository_path: repo.display().to_string(), service_registration: String::new(), harness: None,
        });
        fs::write(repo.join("tracked"), "personal edit").unwrap();
        assert!(crate::publication::return_checkpoint(&root, &return_spec).is_err());
        assert_eq!(fs::read_to_string(repo.join("tracked")).unwrap(), "personal edit");
        fs::write(repo.join("tracked"), "initial").unwrap();
        let receipt = crate::publication::return_checkpoint(&root, &return_spec).unwrap();
        assert_eq!(receipt.base_commit, result_checkpoint.commit);
        assert_eq!(fs::read_to_string(repo.join("tracked")).unwrap(), "remote result");
        assert_eq!(crate::publication::return_checkpoint(&root, &return_spec).unwrap(), receipt);
        let mirror = fs::canonicalize(dir.path())
            .unwrap()
            .join("mirrors")
            .join("project");
        fs::create_dir(mirror.parent().unwrap()).unwrap();
        return_spec.setup.as_mut().unwrap().repository_path = mirror.display().to_string();
        let mirror_receipt = crate::publication::return_checkpoint(&root, &return_spec).unwrap();
        assert_eq!(Path::new(&mirror_receipt.path), mirror);
        assert_eq!(mirror_receipt.base_commit, result_checkpoint.commit);
        assert_eq!(fs::read_to_string(mirror.join("tracked")).unwrap(), "remote result");
        assert_eq!(git(&mirror, &["status", "--porcelain", "--untracked-files=all"]).unwrap(), "");
        // Replay must retain the pinned tree even if a human edits the worktree later.
        fs::write(path.join("tracked"), "later user edit").unwrap();
        drop(journal);
        let journal = Journal::open(&db, "http://localhost:7432", runner).unwrap();
        let mut record = journal.record(cmd.id).unwrap().unwrap();
        assert_eq!(
            capture(&journal, &mut record, &args, &spec).unwrap(),
            result
        );
        // Recover a crash after saving artifact intent but before publishing the bundle.
        fs::remove_file(&result.bundle_path).unwrap();
        assert_eq!(
            capture(&journal, &mut record, &args, &spec).unwrap(),
            result
        );
        fs::write(&result.bundle_path, "foreign artifact").unwrap();
        assert!(capture(&journal, &mut record, &args, &spec).is_err());
        assert_eq!(
            fs::read_to_string(&result.bundle_path).unwrap(),
            "foreign artifact"
        );
        assert_eq!(
            fs::read_to_string(path.join("tracked")).unwrap(),
            "later user edit"
        );
    }

    #[test]
    fn imported_direct_snapshot_keeps_its_inherited_changes_in_the_review_base() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let target = dir.path().join("target");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        git(&source, &["init", "-b", "main"]).unwrap();
        git(&target, &["init", "-b", "main"]).unwrap();
        git(&source, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "--allow-empty", "-m", "base"]).unwrap();
        let base = git(&source, &["rev-parse", "HEAD"]).unwrap();
        fs::write(source.join("change"), "from the Direct").unwrap();
        git(&source, &["add", "change"]).unwrap();
        git(&source, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-m", "snapshot"]).unwrap();
        let commit = git(&source, &["rev-parse", "HEAD"]).unwrap();
        let command_id = CommandId::new();
        let reference = direct_snapshot_ref(command_id);
        git(&source, &["update-ref", &reference, &commit]).unwrap();
        let bundle = dir.path().join("test.bundle");
        git(&source, &["bundle", "create", &git_path(&bundle).unwrap(), &reference]).unwrap();
        let (bundle_sha256, bundle_bytes) = digest(&bundle).unwrap();
        let import = CheckpointImport { command_id, commit:commit.clone(), bundle_sha256, bundle_bytes };
        install_bundle(dir.path(), &import, &fs::read(bundle).unwrap()).unwrap();
        assert_eq!(import_objects(&target, dir.path(), &import).unwrap(), commit);
        assert_eq!(git(&target, &["show", &format!("{commit}:change")]).unwrap(), "from the Direct");
        assert_eq!(publication_base(&target,dir.path(),Some(&import),commit).unwrap(),base);
    }
}
