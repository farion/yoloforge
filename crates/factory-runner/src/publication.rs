//! Publish a successful local task via an immutable snapshot and guarded fast-forward.
//! The execution worktree and its index are never modified.
use crate::{
    journal::{Journal, Record},
    workspace::{self, git, git_env, git_path},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn per_attempt_merger(record: &Record) -> bool {
    reviewed_merger(&record.command)
}

fn merger_target_ref(record: &Record, source: CommandId) -> String {
    format!("refs/yoloforge/merger-targets/{}", if per_attempt_merger(record) { record.command.id } else { source })
}

fn merger_pin(j: &Journal, record: &Record, source: CommandId) -> Result<String> {
    let plan = source_plan(j, record, source)?;
    if per_attempt_merger(record) {
        return git(&plan.repository, &["rev-parse", "--verify", &merger_target_ref(record, source)]);
    }
    plan.merger_target.context("Merger target commit missing")
}

#[derive(Debug)]
pub(crate) struct PublicationConflict(pub String);
impl std::fmt::Display for PublicationConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for PublicationConflict {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Plan {
    /// Original execution snapshot, distinct from the combined publication commit.
    /// Older journals used commit for both.
    #[serde(default)]
    pub(crate) snapshot: Option<String>,
    #[serde(default)]
    pub(crate) merger_target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) recovery_failed_at: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) recovery_reported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) checkout_preview: Option<LocalLayers>,
    pub(crate) stream: StreamId,
    pub(crate) epoch: u64,
    pub(crate) target: PathBuf,
    pub(crate) repository: PathBuf,
    pub(crate) branch: String,
    pub(crate) parent: String,
    pub(crate) commit: String,
    pub(crate) published: bool,
}
fn save(j: &Journal, id: CommandId, p: &Plan) -> Result<()> {
    j.save_publication(id, p)
}

fn load(j: &Journal, id: CommandId) -> Result<Option<Plan>> {
    j.publication(id)
}

fn merger_parent(record: &Record) -> Result<Option<CommandId>> {
    if direct_merge_source(&record.command).is_some() || personal_merger(&record.command).is_some()
        || project_merger_base(&record.command).is_some() { return Ok(None); }
    let Some(spec) = record.command.agent_spec.as_ref().filter(|s| s.role == MERGER_ROLE) else { return Ok(None); };
    Ok(Some(spec.prompt.lines().next().and_then(|line| line.strip_prefix(MERGE_PARENT_PREFIX))
        .context("Merger source command missing")?.parse().map_err(|_| anyhow::anyhow!("Invalid Merger source command"))?))
}

// Conflict resolution now lives in the original worktree. A continuation
// after a resolution must diff from the combined tree, not the old snapshot.
fn previous_implementation(j: &Journal, record: &Record, managed: bool) -> Result<Option<String>> {
    let Some((plan, command)) = j.previous_published(
        record.command.stream_id,
        record.command.ownership_epoch,
        managed,
    )? else {
        return Ok(None);
    };
    if reviewed_merger(&command.command) {
        return Ok(Some(plan.commit));
    }
    Ok(Some(plan.snapshot.unwrap_or(plan.commit)))
}

fn source_plan(j: &Journal, record: &Record, source: CommandId) -> Result<Plan> {
    let execution = j.record(source)?.context("Original implementation record unavailable")?;
    ensure!(!session_stopped_without_result(&execution.result),
        "Interrupted implementation must resume before integration");
    let plan: Plan = load(j, source)?.context("Original publication snapshot unavailable on this runner")?;
    ensure!(!plan.published && plan.stream == record.command.stream_id && plan.epoch == record.command.ownership_epoch,
        "Merger source no longer belongs to this execution");
    Ok(plan)
}

fn prepare_merger(j: &Journal, record: &Record, source: CommandId) -> Result<()> {
    let mut plan = source_plan(j, record, source)?;
    let snapshot = plan.snapshot.as_deref().context("Original publication snapshot missing")?;
    let snapshot_ref = format!("refs/yoloforge/publication-snapshots/{source}");
    ensure!(git(&plan.repository, &["rev-parse", &snapshot_ref])? == snapshot, "Original publication snapshot changed");
    let target_ref = merger_target_ref(record, source);
    let pinned = git(&plan.repository, &["for-each-ref", "--format=%(objectname)", &target_ref])?;
    if per_attempt_merger(record) && !pinned.is_empty() {
        return Ok(());
    }
    let managed = record.command.workspace_spec.as_ref().and_then(|s| s.setup.as_ref())
        .is_some_and(|s| managed_repository(&s.repository_source));
    let current = if let Some(base) = reviewed_integration_base(&record.command) {
        ensure!(git(&plan.repository, &["cat-file", "-t", base])? == "commit", "Pinned Factory base unavailable");
        base.to_owned()
    } else if managed {
        git(&plan.repository, &["rev-parse", &format!("refs/heads/{}", plan.branch)])?
    } else {
        let current = if per_attempt_merger(record) {
            git(&plan.target, &["rev-parse", "--verify", &format!("refs/heads/{}", plan.branch)])?
        } else {
            let head = git(&plan.target, &["rev-parse", "HEAD"])?;
            target_at(&plan.target, &plan.branch, &head)?;
            head
        };
        git(&plan.repository, &["fetch", "--refmap=", "--no-tags", "--no-write-fetch-head", &git_path(&plan.target)?, &current])?;
        current
    };
    if !per_attempt_merger(record) {
        match &plan.merger_target {
            Some(pinned) => ensure!(pinned == &current, "Target branch changed after Merger was prepared"),
            None => {
                plan.merger_target = Some(current.clone());
                save(j, source, &plan)?;
            }
        }
    }
    if pinned.is_empty() {
        git(&plan.repository, &["update-ref", &target_ref, &current, &"0".repeat(current.len())])?;
    } else {
        ensure!(pinned == current, "Target branch changed after Merger was prepared");
    }
    Ok(())
}

pub(crate) fn reviewed_repository(j: &Journal, record: &Record) -> Result<PathBuf> {
    let source = merger_parent(record)?.context("Missing reviewed source")?;
    Ok(source_plan(j, record, source)?.repository)
}

pub(crate) fn execution_workspace(j: &Journal, r: &Record, args: &Args, prepare: bool) -> Result<Workspace> {
    if factory_protocol::directs::is_chat(&r.command) {
        return workspace::chat_workspace(j, &r.command,
            args.workspace_root.as_deref().context("Workspace root missing")?);
    }
    if let Some(spec) = r.command.workspace_spec.as_ref().filter(|s| s.branch == factory_protocol::releases::AGENT_WORKSPACE) {
        return crate::releases::agent_workspace(spec);
    }
    let root = args.workspace_root.as_deref().context("Workspace root missing")?;
    let Some(source) = merger_parent(r)? else {
        return workspace::existing(j, &r.command, args.repositories.as_deref(), root);
    };
    let plan = source_plan(j, r, source)?;
    if prepare {
        prepare_merger(j, r, source)?;
    }
    let existing = workspace::existing_for_snapshot(j, &r.command, args.repositories.as_deref(), root)?;
    let path = Path::new(&existing.path);
    let common = |directory: &Path| -> Result<PathBuf> {
        Ok(fs::canonicalize(git(directory, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?)?)
    };
    ensure!(common(path)? == common(&plan.repository)?
        && fs::canonicalize(git(path, &["rev-parse", "--show-toplevel"])?)? == path,
        "Merger workspace identity changed");
    Ok(Workspace {
        path: git_path(&path)?.into_owned(),
        branch: r.command.workspace_spec.as_ref().context("Workspace specification missing")?.branch.clone(),
        base_commit: plan.snapshot.context("Original publication snapshot missing")?,
    })
}

fn verify_merger(j: &Journal, record: &Record, args: &Args) -> Result<()> {
    let Some(source) = merger_parent(record)? else { return Ok(()); };
    prepare_merger(j, record, source)?;
    let workspace = execution_workspace(j, record, args, false)?;
    let path = Path::new(&workspace.path);
    ensure!(git(path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty(),
        "{MERGER_UNCOMMITTED_RESULT}");
    for reference in [format!("refs/yoloforge/publication-snapshots/{source}"), merger_target_ref(record, source)] {
        git(path, &["merge-base", "--is-ancestor", &reference, "HEAD"])
            .context("Merger resolution must contain both original results")?;
    }
    Ok(())
}

fn check_merger_target(j: &Journal, r: &Record, current: &str, published: Option<&str>) -> Result<()> {
    if let Some(source) = merger_parent(r)? {
        let pinned = merger_pin(j, r, source)?;
        ensure!(current == pinned || published == Some(current),
            "Target branch advanced after Merger preparation; resolution retained without publication");
    }
    Ok(())
}
fn target_at(target: &Path, branch: &str, parent: &str) -> Result<()> {
    ensure!(
        git(target, &["symbolic-ref", "HEAD"])? == format!("refs/heads/{branch}"),
        "Projektordner steht auf einem anderen Branch; nichts ueberschrieben"
    );
    ensure!(
        git(target, &["rev-parse", "HEAD"])? == parent,
        "Projektstand wurde inzwischen geaendert; Ergebnis bleibt im Arbeitsbereich"
    );
    Ok(())
}

pub(crate) fn unchanged_target(target: &Path, branch: &str, parent: &str) -> Result<()> {
    target_at(target, branch, parent)?;
    ensure!(
        git(target, &["status", "--porcelain", "--untracked-files=all"])?.is_empty(),
        "Projektordner enthaelt eigene Aenderungen; nichts ueberschrieben"
    );
    Ok(())
}

fn protect_local_edits(target: &Path, parent: &str, commit: &str) -> Result<()> {
    // NUL separators preserve whitespace and newlines in Git paths. Disable
    // rename detection so both ends of a rename are protected.
    let changed = git(target, &["diff", "--no-renames", "--name-only", "-z", parent, commit, "--"])?;
    let changed: Vec<_> = changed.split_terminator('\0').map(str::to_lowercase).collect();
    for args in [
        &["diff", "--no-renames", "--name-only", "-z", "--"][..],
        &["diff", "--cached", "--no-renames", "--name-only", "-z", "--"],
        &["ls-files", "--others", "--exclude-standard", "-z"],
    ] {
        let local = git(target, args)?;
        for path in local.split_terminator('\0') {
            let local = path.to_lowercase();
            ensure!(
                !changed.iter().any(|result| *result == local
                    || result.strip_prefix(&local).is_some_and(|rest| rest.starts_with('/'))
                    || local.strip_prefix(result).is_some_and(|rest| rest.starts_with('/'))),
                "{LOCAL_PUBLICATION_OVERLAP}: {}. Der geprüfte Snapshot ist erhalten; nichts wurde überschrieben.",
                format!("{path:?}")
            );
        }
    }
    Ok(())
}

/// Calculate both checkout layers without changing HEAD, the index contents, or
/// the working files. The reviewed commit must never contain either layer.
/// The caller still needs a recoverable checkout update before publishing them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LocalLayers {
    pub(crate) original_index: String,
    pub(crate) original_work: String,
    pub(crate) staged: String,
    pub(crate) unstaged: String,
}

/// Describe the recoverable boundaries of a checkout update. Anything else
/// includes concurrent user edits or a partial file write and is not safe to
/// overwrite automatically.
#[derive(Debug, PartialEq, Eq)]
enum CheckoutBoundary {
    Original,
    WorkApplied,
    IndexApplied,
    Published,
    Diverged,
}

fn tracked_checkout_layers(target: &Path, parent: &str) -> Result<(String, String, String)> {
    let work = git(target, &["stash", "create", "Factory checkout preview"])?;
    if work.is_empty() {
        let tree = git(target, &["rev-parse", &format!("{parent}^{{tree}}")])?;
        return Ok((tree.clone(), tree, work));
    }
    ensure!(git(target, &["rev-parse", &format!("{work}^1")])? == parent,
        "Der Zielcommit hat sich während der Vorschau geändert.");
    let index = git(target, &["rev-parse", &format!("{work}^2^{{tree}}")])?;
    let work_tree = git(target, &["rev-parse", &format!("{work}^{{tree}}")])?;
    Ok((index, work_tree, work))
}

impl LocalLayers {
    fn boundary(&self, parent: &str, reviewed: &str, head: &str, index: &str, work: &str) -> CheckoutBoundary {
        if head == reviewed && index == self.staged && work == self.unstaged {
            CheckoutBoundary::Published
        } else if head != parent {
            CheckoutBoundary::Diverged
        } else if index == self.original_index && work == self.original_work {
            CheckoutBoundary::Original
        } else if index == self.staged && work == self.unstaged {
            CheckoutBoundary::IndexApplied
        } else if index == self.original_index && work == self.unstaged {
            CheckoutBoundary::WorkApplied
        } else {
            CheckoutBoundary::Diverged
        }
    }

    fn recheck(&self, target: &Path, parent: &str, reviewed: &str) -> Result<()> {
        let head = git(target, &["rev-parse", "HEAD"])?;
        let (index, work, _) = tracked_checkout_layers(target, parent)?;
        ensure!(self.boundary(parent, reviewed, &head, &index, &work) == CheckoutBoundary::Original,
            "Index oder Arbeitsdateien haben sich seit der Git-Vorschau geändert. Factory muss neu prüfen.");
        Ok(())
    }

    /// Build both candidate indexes using Git, without opening the real index
    /// for writing. Verify that each candidate index reproduces its tree
    /// before the publication touches local files.
    fn prepare_indexes(&self, target: &Path) -> Result<tempfile::TempDir> {
        let directory = tempfile::tempdir()?;
        for (name, tree) in [("staged", &self.staged), ("working", &self.unstaged)] {
            let index = directory.path().join(name);
            let index_path = git_path(&index)?;
            let env = [("GIT_INDEX_FILE", index_path.as_ref())];
            git_env(target, &["-c", "core.splitIndex=false", "read-tree", tree], &env)?;
            ensure!(git_env(target, &["write-tree"], &env)? == *tree,
                "Der vorbereitete Git-Index stimmt nicht mit der Vorschau überein.");
        }
        Ok(directory)
    }

    /// Update a worktree using a separate index seeded from the expected
    /// working files, not from the user's staged tree. Unlike a forced
    /// checkout, the two-tree update checks affected files before writing.
    fn update_worktree(&self, target: &Path, work: &Path, index: &Path) -> Result<()> {
        let index_path = git_path(&index)?;
        let git_dir = git(target, &["rev-parse", "--absolute-git-dir"])?;
        let work_path = git_path(&work)?;
        let env = [
            ("GIT_DIR", git_dir.as_str()),
            ("GIT_WORK_TREE", work_path.as_ref()),
            ("GIT_INDEX_FILE", index_path.as_ref()),
        ];
        let read = |args: &[&str]| git_env(&work, args, &env);
        read(&["-c", "submodule.recurse=false", "read-tree", "-m", "-u",
            &self.original_work, &self.unstaged])?;
        ensure!(read(&["write-tree"])? == self.unstaged,
            "Git hat beim Probelauf nicht den vorgesehenen Arbeitsstand hergestellt.");
        ensure!(read(&["diff-files", "--name-only", "--"])?.is_empty(),
            "Arbeitsdateien weichen nach dem Git-Probelauf vom vorgesehenen Stand ab.");
        Ok(())
    }

    fn apply(&self, target: &Path, plan: &Plan, indexes: &Path) -> Result<()> {
        use std::io::Write;
        let branch = format!("refs/heads/{}", plan.branch);
        git(target, &["merge-base", "--is-ancestor", &plan.parent, &plan.commit])?;
        ensure!(git(target, &["ls-files", "-v"])?.lines().all(|line| line.starts_with("H ")),
            "Der lokale Index verwendet spezielle Einträge; keine automatische Aktualisierung.");
        let index = PathBuf::from(git(target, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?);
        let lock = index.with_file_name("index.lock");
        let (mut unlock, mut file) = lock_checkout_index(&lock)?;
        target_at(target, &plan.branch, &plan.parent)?;
        // Snapshot through a copy: stash create may refresh its index.
        let check = indexes.join("check");
        fs::copy(&index, &check)?;
        let check_path = git_path(&check)?;
        let env = [("GIT_INDEX_FILE", check_path.as_ref())];
        let original = git_env(target, &["stash", "create", "Factory checkout verification"], &env)?;
        ensure!(!original.is_empty()
            && git(target, &["rev-parse", &format!("{original}^2^{{tree}}")])? == self.original_index
            && git(target, &["rev-parse", &format!("{original}^{{tree}}")])? == self.original_work,
            "Lokale Änderungen haben sich seit der Vorschau geändert; Factory prüft erneut.");
        let working = indexes.join("original-working");
        let working_path = git_path(&working)?;
        let env = [("GIT_INDEX_FILE", working_path.as_ref())];
        git_env(target, &["-c", "core.splitIndex=false", "read-tree", &self.original_work], &env)?;
        git_env(target, &["update-index", "--refresh"], &env)?;
        file.write_all(&fs::read(indexes.join("staged"))?)?;
        file.sync_all()?;
        drop(file);
        self.update_worktree(target, target, &working)?;
        target_at(target, &plan.branch, &plan.parent)?;
        fs::rename(&lock, &index)?;
        // Do not unlink another Git process's lock after the rename.
        unlock.path = None;
        git(target, &["update-ref", &branch, &plan.commit, &plan.parent])?;
        Ok(())
    }

    #[cfg(test)]
    fn rehearse_worktree_update(&self, target: &Path, directory: &Path,
        before_update: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        let work = directory.join("checkout");
        fs::create_dir(&work)?;
        let index = directory.join("checkout-index");
        let git_dir = git(target, &["rev-parse", "--absolute-git-dir"])?;
        let work_path = git_path(&work)?;
        let index_path = git_path(&index)?;
        let env = [("GIT_DIR", git_dir.as_str()), ("GIT_WORK_TREE", work_path.as_ref()),
            ("GIT_INDEX_FILE", index_path.as_ref())];
        git_env(&work, &["-c", "core.splitIndex=false", "read-tree", &self.original_work], &env)?;
        git_env(&work, &["checkout-index", "--all", "--index"], &env)?;
        before_update(&work)?;
        self.update_worktree(target, &work, &index)
    }
}

fn preview_local_layers(target: &Path, parent: &str, reviewed: &str) -> Result<LocalLayers> {
    safe_checkout_filters(target)?;
    ensure!(git(target, &["ls-files", "--unmerged"])?.is_empty(),
        "Der lokale Index enthält bereits ungelöste Konflikte.");
    // `stash create` does not capture untracked or ignored files. Never
    // describe the preview as clean when one would be overwritten by checkout.
    let new_paths = git(target, &["diff", "--no-renames", "--name-only", "-z", parent, reviewed, "--"])?;
    for path in new_paths.split_terminator('\0') {
        // Include ignored files, but do not enumerate unrelated ignored
        // directories (e.g. the entire Cargo build tree). --directory also
        // bounds output when a directory obstructs an incoming file.
        let pathspec = format!(":(literal,icase){path}");
        let obstruction = git(target, &["ls-files",
            "--others", "--directory", "-z", "--", &pathspec])?;
        ensure!(obstruction.is_empty(), "Konflikt mit einer nicht getrackten Datei: {path:?}");
        for ancestor in Path::new(path).ancestors().skip(1).filter(|p| !p.as_os_str().is_empty()) {
            if fs::symlink_metadata(target.join(ancestor)).is_ok_and(|m| !m.is_dir()) {
                let ancestor = ancestor.to_str().context("Invalid checkout path")?;
                ensure!(!git(target, &["--literal-pathspecs", "ls-files", "-z", "--", ancestor])?.is_empty(),
                    "Konflikt mit einer nicht getrackten Datei: {ancestor:?}");
            }
        }
    }
    // `stash create` creates objects only; unlike `stash push` it does not
    // clean the working tree or move the shared stash ref.
    let (original_index, original_work, work) = tracked_checkout_layers(target, parent)?;
    let reviewed_tree = || git(target, &["rev-parse", &format!("{reviewed}^{{tree}}")]);
    if work.is_empty() {
        let tree = reviewed_tree()?;
        return Ok(LocalLayers { original_index, original_work, staged: tree.clone(), unstaged: tree });
    }
    let index = git(target, &["rev-parse", &format!("{work}^2")])?;
    let merge_layer = |base: &str, new_base: &str, local: &str, layer: &str| -> Result<String> {
        let (clean, output) = workspace::merge_tree(target, base, new_base, local)?;
        if !clean {
            let paths = output.lines().skip(1).take(4).collect::<Vec<_>>().join(", ");
            anyhow::bail!("Konflikt in {layer}: {paths}");
        }
        Ok(output.lines().next().context("Git hat keinen Ergebnisbaum geliefert")?.to_owned())
    };
    let staged = merge_layer(parent, reviewed, &index, "gestagten Änderungen")?;
    // merge-tree expects commits as inputs. This temporary commit has no ref
    // on main and contains only the staged preview, not a publication result.
    let staged_base = managed_commit(target, &["commit-tree", &staged, "-p", reviewed,
        "-m", "Factory staged checkout preview"])?;
    let unstaged = merge_layer(&index, &staged_base, &work, "ungestagten Änderungen")?;
    Ok(LocalLayers { original_index, original_work, staged, unstaged })
}
pub(crate) fn safe_checkout_filters(target: &Path) -> Result<()> {
    ensure!(!git(target, &["config", "--list", "--name-only"])?.lines()
        .any(|key| key.starts_with("filter.") &&
            (key.ends_with(".clean") || key.ends_with(".smudge") || key.ends_with(".process"))),
        "Lokaler Checkout verwendet Git-Filter; automatische Übernahme nicht möglich.");
    Ok(())
}

fn initialize_mirror(root: &Path, selected: &Path, spec: &WorkspaceSpec) -> Result<Workspace> {
    let import = spec.checkpoint.as_ref().context("Return checkpoint was not pinned")?;
    let parent = selected.parent().context("Mirror parent missing")?;
    let parent = fs::canonicalize(parent).context("Der Elternordner der lokalen Spiegelkopie fehlt.")?;
    let name = selected.file_name().context("Mirror folder name missing")?;
    let target = parent.join(name);
    ensure!(
        (target == selected || git_path(&target)? == git_path(selected)?)
            && fs::symlink_metadata(&target).is_err(),
        "Der Pfad der lokalen Spiegelkopie ist nicht neu oder nicht kanonisch.");
    let temp = tempfile::tempdir_in(&parent)?;
    git(temp.path(), &["init", "-b", &spec.base_branch])?;
    safe_checkout_filters(temp.path())?;
    let commit = crate::checkpoint::import_objects(temp.path(), root, import)?;
    git(temp.path(), &["reset", "--hard", &commit])?;
    ensure!(git(temp.path(), &["symbolic-ref", "HEAD"])?
        == format!("refs/heads/{}", spec.base_branch), "Mirror branch differs");
    let staged = temp.keep();
    fs::rename(&staged, &target)?;
    factory_platform::sync_dir(&parent)?;
    Ok(Workspace {
        path: selected.to_str().context("Non-UTF8 mirror path")?.into(),
        branch: spec.base_branch.clone(),
        base_commit: commit,
    })
}

pub(crate) fn return_checkpoint(root: &Path, spec: &WorkspaceSpec) -> Result<Workspace> {
    let setup = spec.setup.as_ref().context("Return checkout was not pinned")?;
    let import = spec.checkpoint.as_ref().context("Return checkpoint was not pinned")?;
    ensure!(setup.repository_source == CHECKPOINT_RETURN, "Not a checkpoint return");
    let selected = Path::new(&setup.repository_path);
    ensure!(selected.is_absolute(), "Der lokale Projektordner ist nicht absolut.");
    if matches!(fs::symlink_metadata(selected), Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
        return initialize_mirror(&fs::canonicalize(root)?, selected, spec);
    }
    ensure!(fs::symlink_metadata(selected)?.is_dir(),
        "Der lokale Projektordner wurde durch einen Link ersetzt.");
    let target = fs::canonicalize(selected)?;
    ensure!(fs::canonicalize(git(&target, &["rev-parse", "--show-toplevel"])?)? == target,
        "Der lokale Projektpfad ist nicht der Git-Checkout.");
    // Checkout filters can run arbitrary commands on data added to a remote tree.
    safe_checkout_filters(&target)?;
    let head = git(&target, &["rev-parse", "HEAD"])?;
    unchanged_target(&target, &spec.base_branch, &head)?;
    let commit = crate::checkpoint::import_objects(&target, &fs::canonicalize(root)?, import)?;
    if git(&target, &["merge-base", "--is-ancestor", &commit, &head]).is_err() {
        git(&target, &["merge-base", "--is-ancestor", &head, &commit])
            .context("Lokaler und übertragener Stand sind auseinanderentwickelt; nichts überschrieben.")?;
        unchanged_target(&target, &spec.base_branch, &head)?;
        git(&target, &["-c", "merge.autoStash=false", "-c", "submodule.recurse=false",
            "merge", "--ff-only", "--no-overwrite-ignore", &commit])
            .context("Fast-forward des lokalen Checkouts fehlgeschlagen; lokale Dateien wurden nicht erzwungen überschrieben.")?;
    }
    Ok(Workspace { path: target.display().to_string(), branch: spec.base_branch.clone(), base_commit: commit })
}
pub fn publish(j: &Journal, r: &Record, args: &Args) -> Result<Option<PathBuf>> {
    let summary = match &r.result {
        Some(CommandOutput::Agent { agent }) => &agent.summary,
        _ => "",
    };
    publish_with_summary(j, r, args, summary)
}

pub(crate) fn intent_commit_message(message: &str, intent_key: Option<&str>) -> String {
    let Some(key) = intent_key.filter(|key| !key.is_empty()) else {
        return message.into();
    };
    let message = message.trim_start();
    let prefix = format!("{key}:");
    if message.starts_with(&prefix) {
        message.into()
    } else {
        format!("{prefix} {message}")
    }
}

fn summary_commit_message(summary: &str) -> Option<String> {
    let summary: String = summary.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(12_000)
        .collect();
    let heading = summary.lines().find_map(|line| {
        let line = line.trim().trim_start_matches(['#', '-', '*', '>']).trim().trim_end_matches('*').trim_end();
        (!line.is_empty()).then_some(line)
    });
    heading.map(|heading| {
        if summary.trim() == heading && heading.chars().count() <= 72 {
            heading.into()
        } else {
            let mut subject: String = heading.chars().take(72).collect();
            if heading.chars().count() > 72 {
                subject = format!("{}…", subject.chars().take(71).collect::<String>().trim_end());
            }
            format!("{}\n\n{}", subject.trim_end(), summary.trim())
        }
    })
}
fn managed_commit(repository: &Path, args: &[&str]) -> Result<String> {
    git_env(repository, args, &[
        ("GIT_AUTHOR_NAME", "YoloForge"),
        ("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid"),
        ("GIT_COMMITTER_NAME", "YoloForge"),
        ("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid"),
    ])
}

fn publish_managed(j: &Journal, r: &Record, args: &Args, summary: &str, prepare_only: bool) -> Result<Option<PathBuf>> {
    let spec = r.command.workspace_spec.as_ref().context("Workspace specification missing")?;
    let root = args.workspace_root.as_deref().context("Workspace root missing")?;
    let previous = load(j, r.command.id)?;
    let repository = if let Some(plan) = &previous { plan.repository.clone() } else {
        let workspace = execution_workspace(j, r, args, false)?;
        workspace::common_dir(Path::new(&workspace.path))?
    };
    let approved = is_approved_publication(&r.command);
    let (work, base_commit) = if approved {
        let plan = previous.as_ref().context("Missing reviewed publication plan")?;
        let snapshot = plan.snapshot.as_ref().context("Missing reviewed snapshot")?;
        (plan.target.clone(), git(&repository, &["rev-parse", &format!("{snapshot}^1")])?)
    } else {
        let workspace = execution_workspace(j, r, args, false)?;
        let base = crate::checkpoint::publication_base(&repository,root,spec.checkpoint.as_ref(),workspace.base_commit)?;
        (PathBuf::from(workspace.path), base)
    };
    let mut plan: Plan = if let Some(plan) = previous {
        ensure!(plan.target == work && plan.repository == repository
            && plan.branch == spec.base_branch, "Managed publication binding changed");
        if plan.published {
            return Ok(Some(work));
        }
        plan
    } else {
        ensure!(git(&work, &["ls-files", "--unmerged"])?.is_empty(),
            "Arbeitsbereich enthaelt ungeloeste Konflikte");
        crate::input_files::verify_untracked(&work)?;
        let temp = tempfile::tempdir_in(root)?;
        let index = temp.path().join("index");
        let index = git_path(&index)?;
        let env = [("GIT_INDEX_FILE", index.as_ref())];
        git_env(&work, &["read-tree", "HEAD"], &env)?;
        git_env(&work, &["add", "--all", "--", "."], &env)?;
        ensure!(!git_env(&work, &["ls-files", "--stage"], &env)?.lines()
            .any(|line| line.starts_with("160000 ")),
            "Verschachtelte Repositories/Submodule werden nicht automatisch uebernommen");
        let tree = git_env(&work, &["write-tree"], &env)?;
        let (parent, snapshot_parent) = if let Some(source) = merger_parent(r)? {
            let pin = merger_pin(j, r, source)?;
            (pin, git(&work, &["rev-parse", "HEAD"])?)
        } else {
            // A reviewed publication leaves the implementation worktree
            // untouched. Its next snapshot is relative to the last approved
            // worktree tree, not the original checkout or combined target tree.
            let previous = previous_implementation(j, r, true)?;
            let base = previous.unwrap_or_else(|| base_commit.clone());
            (base.clone(), base)
        };
        let message = summary_commit_message(summary).unwrap_or_else(|| "Record task result".into());
        let message = intent_commit_message(&message, r.command.intent_key.as_deref());
        let snapshot = managed_commit(&repository, &[
            "commit-tree", &tree, "-p", &snapshot_parent, "-m", &message,
        ])?;
        let plan = Plan {
            snapshot: Some(snapshot.clone()), merger_target: None, recovery_failed_at: None,
            recovery_reported: false, checkout_preview: None, stream: r.command.stream_id,
            epoch: r.command.ownership_epoch, target: work.clone(),
            repository: repository.clone(), branch: spec.base_branch.clone(),
            parent, commit: snapshot, published: false,
        };
        save(j, r.command.id, &plan)?;
        plan
    };
    let snapshot = plan.snapshot.as_ref().context("Managed snapshot missing")?.clone();
    let snapshot_ref = format!("refs/yoloforge/publication-snapshots/{}", r.command.id);
    let existing = git(&repository, &["for-each-ref", "--format=%(objectname)", &snapshot_ref])?;
    if existing.is_empty() {
        git(&repository, &["update-ref", &snapshot_ref, &snapshot, &"0".repeat(snapshot.len())])?;
    } else {
        ensure!(existing == snapshot, "Managed publication snapshot changed");
    }
    if prepare_only {
        return Ok(Some(work));
    }
    let base_ref = format!("refs/heads/{}", spec.base_branch);
    let current = git(&repository, &["rev-parse", &base_ref])?;
    check_merger_target(j, r, &current, Some(&plan.commit))?;
    if current != plan.parent && current != plan.commit {
        ensure!(plan.commit == snapshot, "Managed base changed after result merge");
        let base = git(&repository, &["merge-base", &snapshot, &current])?;
        let (clean, output) = workspace::merge_tree(&repository, &base, &current, &snapshot)?;
        if !clean {
            return Err(PublicationConflict(
                "Parallele Ergebnisse im Factory-Repository stehen in Konflikt; beide Snapshots bleiben erhalten.".into()
            ).into());
        }
        let tree = output.lines().next().context("Merge tree missing")?;
        let message = git(&repository, &["show", "-s", "--format=%B", &snapshot])?;
        let message = intent_commit_message(&message, r.command.intent_key.as_deref());
        plan.parent = current;
        plan.commit = managed_commit(&repository, &[
            "commit-tree", tree, "-p", &plan.parent, "-p", &snapshot, "-m", &message,
        ])?;
        save(j, r.command.id, &plan)?;
    }
    let publication_ref = format!("refs/yoloforge/publications/{}", r.command.id);
    let existing = git(&repository, &["for-each-ref", "--format=%(objectname)", &publication_ref])?;
    if existing.is_empty() {
        git(&repository, &["update-ref", &publication_ref, &plan.commit, &"0".repeat(plan.commit.len())])?;
    } else {
        ensure!(existing == plan.commit, "Managed publication ref changed");
    }
    let current = git(&repository, &["rev-parse", &base_ref])?;
    if current != plan.commit {
        ensure!(current == plan.parent, "Managed project base changed during publication");
        git(&repository, &["update-ref", &base_ref, &plan.commit, &current])?;
    }
    plan.published = true;
    save(j, r.command.id, &plan)?;
    Ok(Some(work))
}

pub(crate) fn commit_tree(target: &Path, repository: &Path, args: &[&str]) -> Result<String> {
    fn identity(target: &Path, kind: &str) -> Result<(String, String)> {
        let ident = git(target, &["-c", "user.useConfigOnly=true", "var", kind])
            .context("Git-Identität im Zielrepository fehlt; bitte user.name und user.email konfigurieren")?;
        let (name, tail) = ident.rsplit_once(" <").context("Invalid Git identity")?;
        let (email, _) = tail.split_once("> ").context("Invalid Git identity")?;
        Ok((name.into(), email.into()))
    }
    let (author, author_email) = identity(target, "GIT_AUTHOR_IDENT")?;
    let (committer, committer_email) = identity(target, "GIT_COMMITTER_IDENT")?;
    git_env(repository, args, &[
        ("GIT_AUTHOR_NAME", &author),
        ("GIT_AUTHOR_EMAIL", &author_email),
        ("GIT_COMMITTER_NAME", &committer),
        ("GIT_COMMITTER_EMAIL", &committer_email),
    ])
}

pub fn publish_with_summary(j: &Journal, r: &Record, args: &Args, summary: &str) -> Result<Option<PathBuf>> {
    ensure!(!is_implementer(&r.command), "Implementer cannot publish to the target branch");
    publish_or_prepare(j, r, args, summary, false)
}

pub(crate) fn is_approved_publication(command: &RunnerCommand) -> bool {
    direct_merge_source(command).is_some()
}

/// Infrastructure failures leave this exact command and snapshot unfinished.
/// The runner retries it from its journal; no successful agent result, new
/// approval command or model turn is manufactured for a failed upload.
pub(crate) fn complete_approved_submission(
    record: &mut Record, result: Result<Option<factory_protocol::project_sync::Integration>>,
) -> Result<()> {
    let summary = match result {
        Ok(Some(_)) => INTEGRATION_WAITING_NOTE.into(),
        Ok(None) => format!("{PUBLICATION_CONFIRMED_PREFIX}\nGeprüfter Snapshot auf dem Zielbranch bestätigt."),
        Err(error) if error.is::<PublicationConflict>() => format!("{PUBLICATION_CONFLICT_PREFIX}\n{error}"),
        Err(error) => return Err(error.context("Snapshot-Übertragung wartet; derselbe Auftrag und freigegebene Snapshot bleiben erhalten")),
    };
    record.result = Some(CommandOutput::Agent { agent: AgentProgress {
        session_id: record.command.session_id(), message_id: agent_message_id(record.command.id),
        phase: AgentPhase::Succeeded, summary,
    } });
    Ok(())
}

pub(crate) fn prepare_for_review(j: &Journal, r: &Record, args: &Args, summary: &str) -> Result<Option<PathBuf>> {
    workspace::with_snapshot_git_budget(|| publish_or_prepare(j, r, args, summary, true))
}

pub(crate) struct IntegrationCandidate {
    pub repository: PathBuf,
    pub oid: String,
    pub resolution_base: Option<String>,
    pub shared_base: String,
}

pub(crate) fn integration_candidate(j: &Journal, r: &Record, args: &Args) -> Result<IntegrationCandidate> {
    if let Some(base)=project_merger_base(&r.command) {
        let expected=execution_workspace(j,r,args,false)?;
        let path=Path::new(&expected.path);
        ensure!(git(path,&["status","--porcelain","--untracked-files=normal"])?.is_empty(),"{MERGER_UNCOMMITTED_RESULT}");
        git(path,&["merge-base","--is-ancestor",base,"HEAD"])?;
        return Ok(IntegrationCandidate { repository: workspace::common_dir(path)?,
            oid: git(path,&["rev-parse","HEAD"])?, resolution_base: None, shared_base: base.into() });
    }
    if let Some((_, base, source)) = personal_merger(&r.command) {
        let expected = execution_workspace(j, r, args, false)?;
        let path = Path::new(&expected.path);
        ensure!(git(path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty(), "{MERGER_UNCOMMITTED_RESULT}");
        for parent in [base, source] { git(path, &["merge-base", "--is-ancestor", parent, "HEAD"])?; }
        return Ok(IntegrationCandidate { repository: workspace::common_dir(path)?,
            oid: git(path, &["rev-parse", "HEAD"])?, resolution_base: Some(base.to_owned()), shared_base: base.into() });
    }
    let (plan, base) = if let Some(source) = direct_merge_source(&r.command) {
        (source_plan(j, r, source)?, None)
    } else {
        verify_merger(j, r, args)?;
        let parent = merger_parent(r)?.context("Missing Merger source")?;
        let base = merger_pin(j, r, parent)?;
        let expected = execution_workspace(j, r, args, false)?;
        let plan = source_plan(j, r, parent)?;
        let oid = git(Path::new(&expected.path), &["rev-parse", "HEAD"])?;
        return Ok(IntegrationCandidate { repository: plan.repository, oid,
            resolution_base: Some(base.clone()), shared_base: base });
    };
    let snapshot = plan.snapshot.context("Missing reviewed snapshot")?;
    let source = direct_merge_source(&r.command).context("Missing reviewed source")?;
    let reference = format!("refs/yoloforge/publication-snapshots/{source}");
    ensure!(git(&plan.repository, &["rev-parse", &reference])? == snapshot, "Reviewed snapshot changed");
    Ok(IntegrationCandidate { repository: plan.repository, oid: snapshot,
        resolution_base: base, shared_base: plan.parent })
}

pub(crate) fn publish_approved(j: &Journal, r: &Record, args: &Args) -> Result<()> {
    let source = direct_merge_source(&r.command)
        .context("Invalid publication source")?;
    let plan = source_plan(j, r, source)?;
    let snapshot = plan.snapshot.as_ref().context("Missing reviewed snapshot")?;
    let reference = format!("refs/yoloforge/publication-snapshots/{source}");
    ensure!(git(&plan.repository, &["rev-parse", &reference])? == *snapshot, "Reviewed snapshot changed");
    let managed = r.command.workspace_spec.as_ref().and_then(|s| s.setup.as_ref())
        .is_some_and(|setup| managed_repository(&setup.repository_source));
    let destination = if managed { &plan.repository } else { &plan.target };
    let branch = format!("refs/heads/{}", plan.branch);
    if git(destination, &["merge-base", "--is-ancestor", snapshot, &branch]).is_ok()
        && git(&plan.repository, &["merge-base", "--is-ancestor", snapshot, &branch]).is_ok()
    {
        let commit = git(destination, &["rev-parse", "--verify", &branch])?;
        let mut confirmed = plan;
        confirmed.commit = commit;
        confirmed.published = true;
        save(j, r.command.id, &confirmed)?;
        return Ok(());
    }
    j.insert_publication_if_absent(r.command.id, &plan)?;
    publish_with_summary(j, r, args, "")?.context("Missing publication destination")?;
    Ok(())
}

fn snapshot_workspace(j: &Journal, r: &Record, args: &Args, prepare_only: bool) -> Result<Workspace> {
    let workspace = if prepare_only && is_implementer(&r.command) {
        let root = args.workspace_root.as_deref().context("Workspace root missing")?;
        workspace::existing_for_snapshot(j, &r.command, args.repositories.as_deref(), root)
    } else {
        execution_workspace(j, r, args, false)
    };
    workspace.context("Ausführungs-Worktree konnte nicht geprüft werden")
}

/// Remove only the original worktree, after its exact contents are accounted
/// for by the confirmed merge. A later edit is never part of that proof.
pub(crate) fn cleanup_merged_worktree(j: &Journal, r: &Record, args: &Args) -> Result<()> {
    if direct_merge_source(&r.command).is_none() && !reviewed_merger(&r.command) {
        return Ok(());
    }
    let plan = load(j, r.command.id)?.filter(|p| p.published).context("Missing confirmed merge")?;
    let snapshot = plan.snapshot.as_deref().context("Missing merged snapshot")?;
    let root = args.workspace_root.as_deref().context("Workspace root missing")?;
    let workspace = workspace::existing_for_snapshot(j, &r.command, args.repositories.as_deref(), root)?;
    let path = Path::new(&workspace.path);
    ensure!(workspace::common_dir(path)? == workspace::common_dir(&plan.repository)?,
        "Merged worktree repository differs from the journal");
    let branch = format!("refs/heads/{}", plan.branch);
    let target = if r.command.workspace_spec.as_ref().and_then(|w| w.setup.as_ref())
        .is_some_and(|s| managed_repository(&s.repository_source)) { &plan.repository } else { &plan.target };
    git(target, &["merge-base", "--is-ancestor", &plan.commit, &branch])?;
    safe_checkout_filters(path)?;
    ensure!(git(path, &["ls-files", "--unmerged"])?.is_empty(), "Worktree has unresolved changes");
    crate::input_files::verify_untracked(path)?;
    ensure!(git(path, &["ls-files", "--others", "--ignored", "--exclude-standard", "--", ".", ":(exclude).factory-inputs"])?.is_empty(),
        "Worktree contains ignored files that were not merged");
    let dir = tempfile::tempdir_in(root)?;
    let index = dir.path().join("index");
    let index = git_path(&index)?;
    let env = [("GIT_INDEX_FILE", index.as_ref())];
    git_env(path, &["read-tree", "HEAD"], &env)?;
    git_env(path, &["add", "--all", "--", "."], &env)?;
    let tree = git_env(path, &["write-tree"], &env)?;
    ensure!(tree == git(path, &["rev-parse", &format!("{snapshot}^{{tree}}")])?,
        "Worktree has changes outside the merged snapshot");
    // Staging can contain a version not present in either HEAD or the files.
    let staged = git(path, &["write-tree"])?;
    ensure!(staged == tree || staged == git(path, &["rev-parse", "HEAD^{tree}"])?,
        "Worktree index contains separate unmerged changes");
    git(&plan.repository, &["worktree", "remove", "--force", "--", &git_path(path)?])?;
    Ok(())
}

fn publish_or_prepare(j: &Journal, r: &Record, args: &Args, summary: &str, prepare_only: bool) -> Result<Option<PathBuf>> {
    ensure!(!factory_protocol::directs::is_chat(&r.command),
        "Chats have no automatic Git review, snapshot or publication");
    // Publication already journaled may be recovering after it advanced the
    // target. In that case the existing plan is the durable proof.
    let already_planned: bool = j.has_publication(r.command.id)?;
    if !already_planned {
        verify_merger(j, r, args)?;
    }
    let spec = r
        .command
        .workspace_spec
        .as_ref()
        .context("Workspace specification missing")?;
    let Some(setup) = &spec.setup else {
        return Ok(None);
    };
    if managed_repository(&setup.repository_source) && setup.repository_path.is_empty() {
        return publish_managed(j, r, args, summary, prepare_only);
    }
    // Remote URLs and Factory-managed storage have no user-selected local output folder.
    let source = Path::new(&setup.repository_source);
    if !source.is_absolute() || !setup.repository_path.is_empty() {
        return Ok(None);
    }
    let root = args
        .workspace_root
        .as_deref()
        .context("Workspace root missing")?;
    let repository = workspace::repository(j, spec, args.repositories.as_deref(), root)?;
    // The requested repository is pinned by the runner workspace binding.
    // The review snapshot needs no access to the destination index or HEAD.
    let target = if prepare_only { source.to_path_buf() } else {
        let target = fs::canonicalize(source).context("Projektordner fehlt")?;
        ensure!(fs::canonicalize(git(&target, &["rev-parse", "--show-toplevel"])?)? == target,
            "Projektordner ist kein eigenstaendiges Repository");
        target
    };
    let reviewed = is_approved_publication(&r.command) || reviewed_merger(&r.command);
    let mut plan: Plan = if let Some(plan) = load(j, r.command.id)? {
        ensure!(
            (plan.target == target
                || reviewed && fs::canonicalize(&plan.target).ok().as_ref() == Some(&target)
                || prepare_only && fs::canonicalize(&target).ok().as_ref() == Some(&plan.target))
                && plan.repository == repository
                && plan.branch == spec.base_branch,
            "Publication binding changed"
        );
        if plan.published {
            return Ok(Some(target));
        }
        plan
    } else {
        ensure!(!is_approved_publication(&r.command), "Missing reviewed publication plan");
        let workspace = snapshot_workspace(j, r, args, prepare_only)?;
        let base = crate::checkpoint::publication_base(&repository,root,spec.checkpoint.as_ref(),workspace.base_commit)?;
        let current = if prepare_only { base.clone() } else if reviewed {
            git(&target, &["rev-parse", "--verify", &format!("refs/heads/{}", spec.base_branch)])?
        } else { git(&target, &["rev-parse", "HEAD"])? };
        check_merger_target(j, r, &current, None)?;
        let parent = if merger_parent(r)?.is_some() { current.clone() } else {
            previous_implementation(j, r, false)?.unwrap_or(base)
        };
        if !prepare_only && !reviewed {
            target_at(&target, &spec.base_branch, &current)?;
        }
        if spec.target_git.is_some() {
            unchanged_target(&target, &spec.base_branch, &current)?;
        }
        let work = Path::new(&workspace.path);
        crate::input_files::verify_untracked(work)?;
        ensure!(
            git(work, &["ls-files", "--unmerged"])?.is_empty(),
            "Arbeitsbereich enthaelt ungeloeste Konflikte"
        );
        let temp = tempfile::tempdir_in(root)?;
        let index = temp.path().join("index");
        let index = git_path(&index)?;
        let env = [("GIT_INDEX_FILE", index.as_ref())];
        git_env(work, &["read-tree", "HEAD"], &env).context("Snapshot-Index konnte nicht initialisiert werden")?;
        git_env(work, &["add", "--all", "--", "."], &env).context("Dateien konnten nicht in den Snapshot-Index aufgenommen werden")?;
        ensure!(
            !git_env(work, &["ls-files", "--stage"], &env)?
                .lines()
                .any(|line| line.starts_with("160000 ")),
            "Verschachtelte Repositories/Submodule werden nicht automatisch uebernommen"
        );
        let tree = git_env(work, &["write-tree"], &env).context("Snapshot-Baum konnte nicht gespeichert werden")?;
        if spec.target_git.is_some() {
            ensure!(tree != git(work, &["rev-parse", &format!("{parent}^{{tree}}")])?,
                "Arbeitsbereich enthält keine Änderungen für die angeforderte Übernahme");
        }
        let head = git(work, &["rev-parse", "HEAD"])?;
        // A targeted follow-up may have merged the observed target into its
        // execution branch and committed a real resolution. Preserve that
        // ancestry so Git need not rediscover the already resolved conflict.
        let mut parents = vec!["-p", parent.as_str()];
        if head != parent && git(work, &["merge-base", "--is-ancestor", &current, &head]).is_ok() {
            parents.extend(["-p", head.as_str()]);
        }
        let mut commit_args = vec!["commit-tree", tree.as_str()];
        commit_args.extend(parents);
        let requested_message = spec.target_git.as_ref().and_then(|plan| plan.commit_message.clone());
        let message = if let Some(message) = requested_message.or_else(|| summary_commit_message(summary)) {
            message
        } else {
            let changes = git(work, &["diff", "--stat", &parent, &tree, "--"])?;
            if changes.is_empty() {
                "Record task result".into()
            } else {
                format!("Update project files\n\n{changes}")
            }
        };
        let message = intent_commit_message(&message, r.command.intent_key.as_deref());
        commit_args.extend(["-m", message.as_str()]);
        // Taking custody of a reviewed candidate must not depend on the
        // target checkout's branch, index, or configured Git author.
        let commit = if prepare_only || reviewed { managed_commit(work, &commit_args) }
            else { commit_tree(&target, work, &commit_args) }
            .context("Snapshot-Commit konnte nicht erstellt werden")?;
        let plan = Plan {
            snapshot: Some(commit.clone()),
            merger_target: None,
            recovery_failed_at: None,
            recovery_reported: false,
            checkout_preview: None,
            stream: r.command.stream_id,
            epoch: r.command.ownership_epoch,
            target: target.clone(),
            repository: repository.clone(),
            branch: spec.base_branch.clone(),
            parent,
            commit,
            published: false,
        };
        save(j, r.command.id, &plan)?;
        plan
    };
    if let Some(snapshot) = &plan.snapshot {
        // Retain the immutable source even if combining it reports conflicts.
        let reference = format!("refs/yoloforge/publication-snapshots/{}", r.command.id);
        let existing = git(
            &repository,
            &["for-each-ref", "--format=%(objectname)", &reference],
        )?;
        if existing.is_empty() {
            git(
                &repository,
                &[
                    "update-ref",
                    &reference,
                    snapshot,
                    &"0".repeat(snapshot.len()),
                ],
            )?;
        } else {
            ensure!(existing == *snapshot, "Publication snapshot ref changed");
        }
        if prepare_only {
            return Ok(Some(target));
        }
        let current = if reviewed { git(&target, &["rev-parse", "--verify", &format!("refs/heads/{}", plan.branch)])? }
            else { git(&target, &["rev-parse", "HEAD"])? };
        check_merger_target(j, r, &current, Some(&plan.commit))?;
        if current != plan.parent && current != plan.commit {
            ensure!(
                plan.commit == *snapshot,
                "Projektstand nach gepinnter Zusammenfuehrung geaendert; Ergebnis erhalten"
            );
            if !reviewed { target_at(&target, &plan.branch, &current)?; }
            git(
                &repository,
                &[
                    "fetch",
                    "--refmap=",
                    "--no-tags",
                    "--no-write-fetch-head",
                    "--no-auto-maintenance",
                    &git_path(&target)?,
                    &current,
                ],
            )?;
            let base = git(&repository, &["merge-base", snapshot, &current])?;
            let (clean, output) = workspace::merge_tree(&repository, &base, &current, snapshot)?;
            if !clean {
                let details = output.lines().skip(1).collect::<Vec<_>>().join("\n");
                let details = details
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .take(4096)
                    .collect::<String>();
                return Err(PublicationConflict(format!("Paralleler Ergebniskonflikt. Ziel: {}; Basis: {}; Zielcommit: {}; Ergebnissnapshot: {}. Betroffene Dateien / Git-Diagnose:\n{}\nNacharbeit in derselben Session: Zielcommit in den Ausfuehrungsbranch mergen, Konflikte dort loesen und die Aufloesung committen; beide Ergebnisse bewahren und Tests ausfuehren. Nicht den Projektordner bearbeiten. Danach neuer Folgeauftrag statt Aenderung des gepinnten Snapshots.", target.display(), base, current, snapshot, details)).into());
            }
            let tree = output.lines().next().context("Merge tree missing")?;
            let message = git(&repository, &["show", "-s", "--format=%B", snapshot])?;
            let message = intent_commit_message(&message, r.command.intent_key.as_deref());
            let args = [
                "commit-tree", tree, "-p", &current, "-p", snapshot, "-m", &message,
            ];
            let commit = if reviewed { managed_commit(&repository, &args) } else { commit_tree(&target, &repository, &args) }?;
            plan.parent = current;
            plan.commit = commit;
            save(j, r.command.id, &plan)?;
        }
    }
    let reference = format!("refs/yoloforge/publications/{}", r.command.id);
    let existing = git(
        &repository,
        &["for-each-ref", "--format=%(objectname)", &reference],
    )?;
    if existing.is_empty() {
        git(
            &repository,
            &[
                "update-ref",
                &reference,
                &plan.commit,
                &"0".repeat(plan.commit.len()),
            ],
        )?;
    } else {
        ensure!(existing == plan.commit, "Publication ref changed");
    }
    promote_reviewed_checkout(j, r.command.id, &mut plan, &reference, spec.target_git.is_some(), reviewed)?;
    plan.published = true;
    save(j, r.command.id, &plan)?;
    Ok(Some(target))
}

fn promote_reviewed_checkout(j: &Journal, id: CommandId, plan: &mut Plan, reference: &str, explicit_git: bool, reviewed: bool) -> Result<()> {
    let _sync_lock=factory_platform::checkout::lock(plan.target.to_str()
        .context("Checkout path is not UTF-8")?)?;
    #[cfg(unix)]
    if cfg!(test) && reviewed && !explicit_git && plan.checkout_preview.is_some() {
        let index = PathBuf::from(git(&plan.target, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?);
        recover_checkout_lock(&index.with_file_name("index.lock"))?;
    }
    if cfg!(test) && reviewed && !explicit_git {
        if let Some(layers) = &plan.checkout_preview {
            if finish_applied_checkout(plan, layers)? {
                return Ok(());
            }
        }
    }
    let pinned = plan.clone();
    promote_local(&pinned.target, &pinned.repository, &pinned, reference, explicit_git, reviewed, |layers| {
        if plan.checkout_preview.as_ref() != Some(layers) {
            plan.checkout_preview = Some(layers.clone());
            save(j, id, plan)?;
        }
        Ok(())
    })
}

/// Complete a publication whose working files are already installed. Never
/// reconstruct the files in this case, even if the index still needs updating.
fn finish_applied_checkout(plan: &Plan, layers: &LocalLayers) -> Result<bool> {
    use std::io::Write;
    let target = &plan.target;
    if target_at(target, &plan.branch, &plan.parent).is_err() {
        return Ok(false);
    }
    let (index, work, _) = tracked_checkout_layers(target, &plan.parent)?;
    let boundary = layers.boundary(&plan.parent, &plan.commit, &plan.parent, &index, &work);
    if !matches!(boundary, CheckoutBoundary::WorkApplied | CheckoutBoundary::IndexApplied) {
        return Ok(false);
    }
    let install_index = boundary == CheckoutBoundary::WorkApplied;
    let prepared = install_index.then(|| layers.prepare_indexes(target)).transpose()?;
    let index_path = PathBuf::from(git(target, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?);
    let lock = index_path.with_file_name("index.lock");
    let (mut guard, mut file) = lock_checkout_index(&lock)?;
    let copied = tempfile::NamedTempFile::new()?;
    fs::copy(&index_path, copied.path())?;
    let copied_path = git_path(copied.path())?;
    let env = [("GIT_INDEX_FILE", copied_path.as_ref())];
    let saved = git_env(target, &["stash", "create", "Factory checkout recovery verification"], &env)?;
    ensure!(!saved.is_empty()
        && git(target, &["rev-parse", &format!("{saved}^1")])? == plan.parent
        && git(target, &["rev-parse", &format!("{saved}^2^{{tree}}")])? == index
        && git(target, &["rev-parse", &format!("{saved}^{{tree}}")])? == layers.unstaged,
        "Lokale Änderungen haben sich seit der Wiederaufnahmeprüfung geändert.");
    target_at(target, &plan.branch, &plan.parent)?;
    git(target, &["merge-base", "--is-ancestor", &plan.parent, &plan.commit])?;
    if let Some(prepared) = prepared {
        file.write_all(&fs::read(prepared.path().join("staged"))?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&lock, &index_path)?;
        guard.path = None;
    }
    git(target, &["update-ref", &format!("refs/heads/{}", plan.branch), &plan.commit, &plan.parent])?;
    Ok(true)
}

struct CheckoutIndexLock {
    path: Option<PathBuf>,
    #[cfg(unix)]
    proof: Option<PathBuf>,
    #[cfg(unix)]
    _lease: fs::File,
}
impl Drop for CheckoutIndexLock {
    fn drop(&mut self) {
        if let Some(lock) = self.path.take() { let _ = fs::remove_file(lock); }
        #[cfg(unix)]
        if let Some(proof) = self.proof.take() { let _ = fs::remove_file(proof); }
    }
}

#[cfg(unix)]
fn checkout_lock_proof(path: &Path) -> PathBuf {
    path.with_file_name("yoloforge-checkout-index.lock")
}

#[cfg(unix)]
fn matches_checkout_lock(path: &Path, file: &fs::File) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path).ok().zip(file.metadata().ok()).is_some_and(|(path, file)|
        path.is_file() && path.ino() == file.ino() && path.dev() == file.dev())
}

#[cfg(unix)]
fn recover_checkout_lock(path: &Path) -> Result<()> {
    let proof = checkout_lock_proof(path);
    let file = match fs::OpenOptions::new().read(true).write(true).open(&proof) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    fs2::FileExt::try_lock_exclusive(&file).context("Ein Factory-Checkout-Update läuft bereits.")?;
    if matches_checkout_lock(&proof, &file) {
        if matches_checkout_lock(path, &file) {
            fs::remove_file(path)?;
        }
        fs::remove_file(&proof)?;
    }
    Ok(())
}

fn lock_checkout_index(path: &Path) -> Result<(CheckoutIndexLock, fs::File)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let proof = checkout_lock_proof(path);
        let lease = fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&proof)?;
        fs2::FileExt::try_lock_exclusive(&lease)?;
        ensure!(matches_checkout_lock(&proof, &lease), "Factory-Indexsperre wurde zwischenzeitlich ersetzt.");
        let mut guard = CheckoutIndexLock { path: None, proof: Some(proof.clone()), _lease: lease };
        fs::hard_link(&proof, path).context("Der lokale Git-Index ist gesperrt; Factory versucht es erneut.")?;
        guard.path = Some(path.to_path_buf());
        let file = guard._lease.try_clone()?;
        Ok((guard, file))
    }
    #[cfg(not(unix))]
    {
    let file = fs::OpenOptions::new().write(true).create_new(true).open(path)
        .context("Der lokale Git-Index ist gesperrt; Factory versucht es erneut.")?;
    Ok((CheckoutIndexLock { path: Some(path.to_path_buf()) }, file))
    }
}

#[cfg(all(test, unix))]
#[test]
fn checkout_lock_recovery_never_removes_live_or_foreign_locks() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("index.lock");
    let (mut guard, file) = lock_checkout_index(&path).unwrap();
    assert!(recover_checkout_lock(&path).is_err());
    assert!(path.exists());
    // Model the lock files left by a killed process, with the OS lease gone.
    guard.path = None;
    guard.proof = None;
    // Other parallel tests may be between fork and exec with an inherited fd.
    // Release the lease explicitly to model the stated post-crash condition.
    fs2::FileExt::unlock(&file).unwrap();
    drop(file);
    drop(guard);
    recover_checkout_lock(&path).unwrap();
    assert!(!path.exists());
    fs::write(&path, "foreign Git lock").unwrap();
    assert!(lock_checkout_index(&path).is_err());
    recover_checkout_lock(&path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "foreign Git lock");
}

fn promote_local(target: &Path, repository: &Path, plan: &Plan, reference: &str, explicit_git: bool, reviewed: bool,
    mut record_preview: impl FnMut(&LocalLayers) -> Result<()>,
) -> Result<()> {
    let base = format!("refs/heads/{}", plan.branch);
    let target_head = git(target, &["rev-parse", if reviewed { &base } else { "HEAD" }])?;
    let target_checked_out = git(target, &["symbolic-ref", "-q", "HEAD"]).ok().as_deref() == Some(&base);
    if reviewed && !target_checked_out {
        if target_head != plan.commit {
            ensure!(target_head == plan.parent, "Target branch advanced during reviewed publication");
            // This is a non-forced fetch: Git refuses non-fast-forwards and
            // refuses any branch checked out in any linked worktree.
            git(target, &["fetch", "--no-tags", "--no-write-fetch-head", "--no-auto-maintenance",
                "--refmap=", &git_path(repository)?, &format!("{reference}:{base}")])
                .context("Cannot advance the inactive target branch without switching or overwriting a checkout")?;
        }
    } else {
        if target_head != plan.commit {
            target_at(target, &plan.branch, &plan.parent)?;
            git(
                target,
                &[
                    "fetch",
                    "--no-tags",
                    "--refmap=",
                    "--no-write-fetch-head",
                    "--no-auto-maintenance",
                    &git_path(repository)?,
                    reference,
                ],
            )?;
            // Recheck after fetch. Git itself refuses overlapping dirty/untracked files at checkout.
            target_at(target, &plan.branch, &plan.parent)?;
            let mut autostash = false;
            if explicit_git {
                unchanged_target(target, &plan.branch, &plan.parent)?;
            } else {
                if let Err(overlap) = protect_local_edits(target, &plan.parent, &plan.commit) {
                    if reviewed && overlap.to_string().contains(LOCAL_PUBLICATION_OVERLAP) {
                        match preview_local_layers(target, &plan.parent, &plan.commit) {
                            Ok(layers) => {
                                let indexes = layers.prepare_indexes(target)?;
                                layers.recheck(target, &plan.parent, &plan.commit)?;
                                record_preview(&layers)?;
                                let reviewed_tree = git(target, &["rev-parse", &format!("{}^{{tree}}", plan.commit)])?;
                                let staged_diff = git(target, &["diff", "--cached", "--name-only", "-z", "--"])?;
                                // Git's autostash reapplies unstaged edits, but
                                // does not reliably preserve staging. Do not
                                // use it when the real index contains edits.
                                if layers.staged != reviewed_tree || !staged_diff.is_empty() {
                                    ensure!(cfg!(test),
                                        "{LOCAL_PUBLICATION_CLEAN_PREVIEW} Git hat beide lokalen Ebenen konfliktfrei geprüft. Die getrennte Aktualisierung des Checkouts bleibt bis zum Absturztest deaktiviert; lokale Änderungen sind unverändert.");
                                    layers.apply(target, plan, indexes.path())
                                        .with_context(|| format!("{LOCAL_PUBLICATION_CLEAN_PREVIEW} Git-Vorschau war konfliktfrei; lokaler Checkout konnte nicht sicher aktualisiert werden."))?;
                                    return Ok(());
                                }
                                layers.recheck(target, &plan.parent, &plan.commit)?;
                                autostash = true;
                            }
                            Err(error) => anyhow::bail!("{overlap} {error}"),
                        }
                    } else {
                        return Err(overlap);
                    }
                }
            }
            git(
                target,
                &[
                    "-c",
                    if autostash { "merge.autoStash=true" } else { "merge.autoStash=false" },
                    "-c",
                    "submodule.recurse=false",
                    "merge",
                    "--ff-only",
                    "--no-overwrite-ignore",
                    "--no-edit",
                    &plan.commit,
                ],
            )?;
        }
        ensure!(
            git(target, &["symbolic-ref", "HEAD"])? == base,
            "Target branch changed during publication"
        );
    }
    git(&target, &["merge-base", "--is-ancestor", &plan.commit, &base])
        .context("Target branch does not contain the published result")?;
    let current = git(&repository, &["rev-parse", &base])?;
    if current != plan.commit {
        ensure!(
            current == plan.parent
                || (plan.snapshot.is_some()
                    && git(
                        &repository,
                        &["merge-base", "--is-ancestor", &current, &plan.parent]
                    )
                    .is_ok()),
            "Managed project base changed during publication"
        );
        git(&repository, &["update-ref", &base, &plan.commit, &current])?;
    }
    Ok(())
}

pub(crate) fn published_unchanged_tree(journal: &Journal, id: CommandId) -> Result<bool> {
    let Some(plan) = load(journal, id)? else { return Ok(false); };
    let Some(snapshot) = plan.snapshot else { return Ok(false); };
    let tree = git(&plan.repository, &["rev-parse", &format!("{snapshot}^{{tree}}")])?;
    let parent_tree = git(&plan.repository, &["rev-parse", &format!("{snapshot}^1^{{tree}}")])?;
    Ok(tree == parent_tree)
}

pub(crate) fn review_diff(journal: &Journal, id: CommandId) -> Result<String> {
    let plan = load(journal, id)?.context("Missing review snapshot plan")?;
    let snapshot = plan.snapshot.context("Missing review snapshot")?;
    let parent = format!("{snapshot}^1");
    let mut diff = git(&plan.repository, &["diff", "--no-ext-diff", "--no-textconv", "--no-color",
        &parent, &snapshot, "--"]).or_else(|_| {
        git(&plan.repository, &["diff", "--stat", "--no-ext-diff", "--no-textconv", "--no-color",
            &parent, &snapshot, "--"]).map(|stat| format!("[Patch unavailable; diff stat only]\n{stat}"))
    })?;
    if diff.len() > 12_000 {
        let mut end = 12_000;
        while !diff.is_char_boundary(end) { end -= 1; }
        diff.truncate(end);
        diff.push_str("\n[Diff truncated]");
    }
    Ok(diff)
}

/// Read only an already completed workflow snapshot. Never prepare, commit,
/// fetch or publish anything for statistics; Chats have no such operation.
pub(crate) fn statistics_snapshot(journal:&Journal,command:&RunnerCommand)->Result<Option<(PathBuf,String)>> {
    if !factory_protocol::statistics::intent_snapshot_allowed(command) {return Ok(None);}
    let Some(plan)=load(journal,command.id)? else {return Ok(None);};
    let commit=plan.snapshot.or_else(||plan.published.then_some(plan.commit));
    Ok(commit.map(|commit|(plan.repository,commit)))
}

/// A Direct confirmation covers the previewed tree, not edits made afterwards.
pub(crate) fn verify_direct_discard_tree(journal: &Journal, command: CommandId, workspace: &Workspace,
    root: &Path) -> Result<()> {
    let path=Path::new(&workspace.path);
    let snapshot=load(journal,command)?.and_then(|p|p.snapshot).unwrap_or_else(||workspace.base_commit.clone());
    safe_checkout_filters(path)?;
    crate::input_files::verify_untracked(path)?;
    let index=tempfile::tempdir_in(root)?;
    let index_path=git_path(&index.path().join("preview-index"))?.into_owned();
    let env=[("GIT_INDEX_FILE",index_path.as_str())];
    let expected=git(path,&["rev-parse",&format!("{snapshot}^{{tree}}")])?;
    let head=git(path,&["rev-parse","HEAD^{tree}"])?;
    let staged=git(path,&["write-tree"])?;
    git_env(path,&["read-tree","HEAD"],&env)?;
    git_env(path,&["add","--all","--",".",":(exclude).factory-inputs"],&env)?;
    let tree=git_env(path,&["write-tree"],&env)?;
    ensure!(tree==expected && (staged==expected || staged==head),"Direct worktree changed after the confirmed preview");
    Ok(())
}

#[test]
fn direct_discard_rejects_worktree_edits_after_confirmation() {
    let root=tempfile::tempdir().unwrap();
    let path=root.path().join("work");
    std::fs::create_dir(&path).unwrap();
    git(&path,&["init","-b","main"]).unwrap();
    std::fs::write(path.join("tracked"),"confirmed").unwrap();
    git(&path,&["add","tracked"]).unwrap();
    git(&path,&["-c","user.name=Test","-c","user.email=test@example.invalid","commit","-m","confirmed"]).unwrap();
    let workspace=Workspace {path:path.display().to_string(),branch:"main".into(),base_commit:git(&path,&["rev-parse","HEAD"]).unwrap()};
    let journal=Journal::open(&root.path().join("journal"),"http://127.0.0.1:1",RunnerId::new()).unwrap();
    let id=CommandId::new();
    verify_direct_discard_tree(&journal,id,&workspace,root.path()).unwrap();
    std::fs::write(path.join("tracked"),"new local changes").unwrap();
    assert!(verify_direct_discard_tree(&journal,id,&workspace,root.path()).is_err());
    assert_eq!(std::fs::read_to_string(path.join("tracked")).unwrap(),"new local changes");
}

pub(crate) fn recovery_candidate(journal: &Journal, position: usize) -> Result<Option<CommandId>> {
    journal.publication_recovery_candidate(position)
}

pub(crate) fn review_snapshot_candidate(journal: &Journal, position: usize) -> Result<Option<CommandId>> {
    journal.review_snapshot_candidate(position)
}

pub(crate) fn recover_review_snapshot(
    journal: &Journal, id: CommandId, grant_id: RequestId, args: &Args,
) -> Result<factory_protocol::ReportRecoveredReviewSnapshot> {
    workspace::with_snapshot_git_budget(|| recover_review_snapshot_in_budget(journal, id, grant_id, args))
}

fn recover_review_snapshot_in_budget(
    journal: &Journal, id: CommandId, grant_id: RequestId, args: &Args,
) -> Result<factory_protocol::ReportRecoveredReviewSnapshot> {
    let record = journal.record(id)?.context("Missing implementation record")?;
    ensure!(record.reported && !record.recovery_required && !record.command.requires_target_git()
        && is_implementer(&record.command)
        && record.command.agent_spec.as_ref().is_some_and(|s| !s.read_only),
        "Not a recoverable review snapshot");
    let Some(CommandOutput::Agent { agent }) = &record.result else {
        anyhow::bail!("Missing implementation result");
    };
    ensure!(agent.phase == AgentPhase::Succeeded && publication_was_blocked(&agent.summary),
        "Implementation did not finish with a snapshot failure");
    let report = agent.summary.split_once("\n\nAgentenergebnis:\n")
        .map_or(agent.summary.as_str(), |(_, report)| report);
    prepare_for_review(journal, &record, args, report)?.context("Missing review snapshot destination")?;
    let plan: Plan = load(journal, id)?.context("Missing review publication plan")?;
    ensure!(!plan.published, "Review snapshot was already published");
    Ok(factory_protocol::ReportRecoveredReviewSnapshot {
        request_id: RequestId::new(),
        grant_id,
        ownership_epoch: record.command.ownership_epoch,
        snapshot_commit: plan.snapshot.context("Missing saved snapshot ID")?,
        unchanged_tree: published_unchanged_tree(journal, id)?,
    })
}

pub(crate) fn acknowledge_recovery(journal: &Journal, id: CommandId) -> Result<()> {
    journal.acknowledge_publication_recovery(id)
}

pub(crate) fn recover_prepared(
    journal: &Journal, id: CommandId, grant_id: RequestId,
) -> Result<Option<factory_protocol::ReportRecoveredPublication>> {
    use sha2::{Digest, Sha256};
    let Some(record) = journal.record(id)? else { return Ok(None); };
    if factory_protocol::directs::is_chat(&record.command) { return Ok(None); }
    let Some(spec) = record.command.workspace_spec.as_ref() else { return Ok(None); };
    let Some(setup) = spec.setup.as_ref() else { return Ok(None); };
    if !record.reported || record.recovery_required || record.command.requires_target_git()
        || is_implementer(&record.command)
        || record.command.agent_spec.as_ref().is_some_and(|s| s.defer_publication)
        || !setup.repository_path.is_empty() || !Path::new(&setup.repository_source).is_absolute()
        || !matches!(&record.result, Some(CommandOutput::Agent { agent })
            if agent.phase == AgentPhase::Succeeded && publication_was_blocked(&agent.summary)
                && !agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX))
    {
        return Ok(None);
    }
    let Some(mut plan) = load(journal, id)? else { return Ok(None); };
    let Some(snapshot) = plan.snapshot.clone() else { return Ok(None); };
    ensure!(plan.stream == record.command.stream_id && plan.epoch == record.command.ownership_epoch
        && plan.branch == spec.base_branch && fs::canonicalize(&setup.repository_source)? == plan.target,
        "Recovery publication binding changed");
    let reference = format!("refs/yoloforge/publications/{id}");
    // Only finish a candidate that reached the durable publication ref.
    // Never read or snapshot today's execution worktree during recovery.
    if git(&plan.repository, &["for-each-ref", "--format=%(objectname)", &reference])? != plan.commit
        || git(&plan.repository, &["for-each-ref", "--format=%(objectname)",
            &format!("refs/yoloforge/publication-snapshots/{id}")])? != snapshot
    {
        return Ok(None);
    }
    git(&plan.repository, &["merge-base", "--is-ancestor", &snapshot, &plan.commit])?;
    let branch = format!("refs/heads/{}", plan.branch);
    let mut head = git(&plan.target, &["rev-parse", "--verify", &branch])?;
    if git(&plan.target, &["merge-base", "--is-ancestor", &plan.commit, &head]).is_err() {
        if plan.published || head != plan.parent { return Ok(None); }
        target_at(&plan.target, &plan.branch, &plan.parent)?;
        safe_checkout_filters(&plan.target)?;
        let state = git(&plan.target, &["status", "--porcelain", "-z", "--untracked-files=normal", "--ignored=matching"])?;
        // Editing a conflicting hunk need not change porcelain status at all.
        // Include both layers so the pinned publication can be retried after
        // the overlap becomes compatible, without asking for another merge.
        let staged = git(&plan.target, &["diff", "--cached", "--binary", "--no-ext-diff", "--no-textconv", "--"])?;
        let unstaged = git(&plan.target, &["diff", "--binary", "--no-ext-diff", "--no-textconv", "--"])?;
        let mut digest = Sha256::new();
        for layer in [&state, &staged, &unstaged] {
            digest.update(layer.len().to_le_bytes());
            digest.update(layer.as_bytes());
        }
        let fingerprint = format!("{head}:{:x}", digest.finalize());
        if plan.recovery_failed_at.as_deref() == Some(&fingerprint) { return Ok(None); }
        if let Err(error) = promote_reviewed_checkout(journal, id, &mut plan, &reference, false,
            is_approved_publication(&record.command) || reviewed_merger(&record.command)) {
            plan.recovery_failed_at = Some(fingerprint);
            save(journal, id, &plan)?;
            return Err(error);
        }
        plan.published = true;
        save(journal, id, &plan)?;
        head = git(&plan.target, &["rev-parse", "--verify", &branch])?;
    }
    git(&plan.target, &["merge-base", "--is-ancestor", &plan.commit, &head])?;
    Ok(Some(factory_protocol::ReportRecoveredPublication {
        request_id: RequestId::new(), grant_id, ownership_epoch: plan.epoch, base_branch: plan.branch,
        snapshot_commit: snapshot, target_commit: head,
    }))
}

/// Sync also has to confirm no-op results. Unlike published_commit (used for
/// tag/push execution), this proof must not require a tree change.
pub(crate) fn publication_sync_source(j: &Journal, id: CommandId) -> Result<(PathBuf, String)> {
    let plan = load(j, id)?.context("Bestätigter Veröffentlichungsplan fehlt")?;
    ensure!(plan.published, "Ergebnis wurde noch nicht übernommen");
    ensure!(git(&plan.repository, &["cat-file", "-t", &plan.commit])? == "commit",
        "Veröffentlichter Commit fehlt im Runner-Repository");
    Ok((plan.repository, plan.commit))
}

pub(crate) fn published_commit(j: &Journal, id: CommandId) -> Result<String> {
    let plan: Plan = load(j, id)?.context("Bestätigter Veröffentlichungsplan fehlt")?;
    ensure!(plan.published, "Ergebnis wurde nicht übernommen");
    ensure!(git(&plan.target, &["rev-parse", &format!("{}^{{tree}}", plan.commit)])?
        != git(&plan.target, &["rev-parse", &format!("{}^{{tree}}", plan.parent)])?,
        "Übernahme enthält keine Änderungen; kein Tag oder Push ausgelöst");
    Ok(plan.commit)
}

/// The Merger publishes from a detached worktree, not from the stream's
/// original workspace. Export the confirmed commit rather than that old HEAD.
pub(crate) fn managed_export_commit(j: &Journal, command: &RunnerCommand, repository: &Path) -> Result<Option<String>> {
    let Some(plan) = j.latest_published_for_stream(command.stream_id, command.ownership_epoch)? else {
        return Ok(None);
    };
    let base = &command.workspace_spec.as_ref().context("Workspace specification missing")?.base_branch;
    ensure!(plan.branch == *base && workspace::common_dir(&plan.repository)? == repository,
        "Managed publication does not match the checkpoint repository");
    git(repository, &["merge-base", "--is-ancestor", &plan.commit, &format!("refs/heads/{base}")])
        .context("Published result is no longer on the managed base branch")?;
    Ok(Some(plan.commit))
}

pub(crate) fn verify_integrated_snapshot(record: &Record, snapshot: &str) -> Result<(String, String)> {
    ensure!(matches!(snapshot.len(), 40 | 64) && snapshot.bytes().all(|b| b.is_ascii_hexdigit()),
        "Expected a full Git commit ID");
    let spec = record.command.workspace_spec.as_ref().context("Workspace specification missing")?;
    let setup = spec.setup.as_ref().filter(|s| s.repository_path.is_empty())
        .context("No direct project checkout configured")?;
    let target = Path::new(&setup.repository_source);
    ensure!(target.is_absolute(), "No local project checkout configured");
    let source = format!("refs/yoloforge/consolidation/{}", record.command.stream_id);
    ensure!(git(target, &["rev-parse", "--verify", &format!("{source}^{{commit}}")])? == snapshot,
        "Snapshot does not match the archived source for this stream");
    let branch = format!("refs/heads/{}", spec.base_branch);
    let commit = git(target, &["rev-parse", "--verify", &format!("{branch}^{{commit}}")])?;
    git(target, &["merge-base", "--is-ancestor", snapshot, &commit])
        .context("Archived snapshot is not integrated into the configured target branch")?;
    Ok((spec.base_branch.clone(), commit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn interrupted_snapshot_is_never_an_integration_source_even_after_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("journal");
        let runner = RunnerId::new();
        let command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
            "agent_spec":{"role":"implementer","prompt":"Finish feature","profile":ExecutionProfile::default()}
        })).unwrap();
        let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
        let mut source = journal.receive(command.clone()).unwrap();
        source.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id:command.session_id(),message_id:agent_message_id(command.id),
            phase:AgentPhase::Succeeded,
            summary:format!("{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}\nPartial work"),
        }});
        journal.save(&source).unwrap();
        drop(journal);
        let journal = Journal::open(&path, "http://factory.invalid", runner).unwrap();
        let error = source_plan(&journal, &source, command.id).unwrap_err();
        assert!(error.to_string().contains("Interrupted implementation must resume"),
            "Reject the intermediate execution before reading or publishing a snapshot: {error:#}");
    }

    #[test]
    fn intent_prefix_preserves_the_message_and_is_not_duplicated() {
        let body = "Bla blupp\n\nDetails";
        let prefixed = "YOLO-123: Bla blupp\n\nDetails";
        assert_eq!(intent_commit_message(body, Some("YOLO-123")), prefixed);
        assert_eq!(intent_commit_message("\n  \nBla blupp\n\nDetails", Some("YOLO-123")), prefixed);
        assert_eq!(intent_commit_message(prefixed, Some("YOLO-123")), prefixed);
        assert_eq!(intent_commit_message(body, None), body);
    }
    struct Fixture {
        _dir: tempfile::TempDir,
        journal: Journal,
        args: Args,
        record: Record,
        work: PathBuf,
        target: PathBuf,
    }
    async fn fixture() -> Fixture {
        fixture_with(|_|{}).await
    }
    async fn fixture_with(configure:impl FnOnce(&mut RunnerCommand)) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("work");
        let path = dir.path().join("journal");
        let target = dir.path().join("project");
        let runner = RunnerId::new();
        let project = ProjectId::new();
        let stream = StreamId::new();
        let args = Args::parse_from([
            "runner",
            "--id",
            &runner.to_string(),
            "--name",
            "test",
            "--journal",
            path.to_str().unwrap(),
            "--workspace-root",
            root.to_str().unwrap(),
        ]);
        let mut command:RunnerCommand=serde_json::from_value(serde_json::json!({"id":CommandId::new(),"stream_id":stream,"runner_id":runner,"ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,"workspace_spec":{"project_id":project,"branch":format!("factory/{stream}"),"base_branch":"main","setup":{"runner_id":runner,"repository_source":target.to_str().unwrap(),"repository_path":"","service_registration":"","harness":null}}})).unwrap();
        configure(&mut command);
        let journal = Journal::open(&path, &args.server, runner).unwrap();
        let mut record = journal.receive(command).unwrap();
        crate::managed::ensure_repository(&journal, &mut record, &args)
            .await
            .unwrap();
        git(&target, &["config", "--local", "user.name", "Local Developer"]).unwrap();
        git(&target, &["config", "--local", "user.email", "developer@example.invalid"]).unwrap();
        let CommandOutput::Workspace { workspace } =
            workspace::prepare(&journal, &record.command, None, &root)
        else {
            panic!()
        };
        let work = PathBuf::from(workspace.path);
        fs::write(work.join(".gitignore"), "target/\n").unwrap();
        fs::create_dir(work.join("target")).unwrap();
        fs::write(work.join("target/build-artifact"), "exclude").unwrap();
        fs::write(work.join("result.txt"), "result").unwrap();
        Fixture {
            _dir: dir,
            journal,
            args,
            record,
            work,
            target,
        }
    }

    #[test]
    fn approved_submission_transport_retries_preserve_identity_across_runner_restart() {
        let directory=tempfile::tempdir().unwrap();
        let path=directory.path().join("journal.sqlite3");
        let runner=RunnerId::new();
        let command:RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
            "agent_spec":{"role":"merger","prompt":format!("{DIRECT_MERGE_PREFIX}{}",CommandId::new()),
                "profile":ExecutionProfile::default()}
        })).unwrap();
        let id=command.id;
        let journal=Journal::open(&path,"http://factory.invalid",runner).unwrap();
        let record=journal.receive(command).unwrap();
        let original=serde_json::to_value(&record).unwrap();
        drop(journal);
        for attempt in 0..12 {
            let journal=Journal::open(&path,"http://factory.invalid",runner).unwrap();
            let mut record=journal.record(id).unwrap().unwrap();
            let error:anyhow::Error=match attempt%5 {
                0=>factory_protocol::client::ClientError::Transport.into(),
                1=>factory_protocol::client::ClientError::RequestTimeout.into(),
                2=>factory_protocol::client::ClientError::InvalidResponse.into(),
                3=>factory_protocol::client::ClientError::Http {
                    status:"400".parse().unwrap(),code:Some(factory_protocol::ErrorCode::InvalidRequest),
                    current_revision:None,
                    detail:None,
                }.into(),
                _=>anyhow::anyhow!("{PUBLICATION_CONFLICT_PREFIX}\nA diagnostic is not a typed Git conflict"),
            };
            assert!(complete_approved_submission(&mut record,Err(error)).is_err());
            assert_eq!(serde_json::to_value(&record).unwrap(),original);
            assert!(record.agent.is_none(), "Technical delivery must never start a model");
            journal.save(&record).unwrap();
        }
        let journal=Journal::open(&path,"http://factory.invalid",runner).unwrap();
        let mut record=journal.record(id).unwrap().unwrap();
        let receipt=serde_json::from_value(serde_json::json!({
            "sequence":1,"source":"intent/source","oid":"a".repeat(40),"status":"queued"
        })).unwrap();
        complete_approved_submission(&mut record,Ok(Some(receipt))).unwrap();
        journal.save(&record).unwrap();
        let restored=journal.record(id).unwrap().unwrap();
        assert_eq!(restored.command.id,id);
        assert!(restored.agent.is_none());
        assert!(matches!(restored.result,Some(CommandOutput::Agent {agent})
            if agent.summary==INTEGRATION_WAITING_NOTE));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn write_tree_timeouts_retry_only_snapshot_and_survive_journal_restart() {
        let mut f = fixture_with(|command| {
            command.agent_spec = Some(serde_json::from_value(serde_json::json!({
                "prompt":"Implement change", "profile":ExecutionProfile::default(), "defer_publication":true
            })).unwrap());
        }).await;
        let id = f.record.command.id;
        let before = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        workspace::SIMULATE_WRITE_TREE_TIMEOUT.set(true);
        let error = prepare_for_review(&f.journal, &f.record, &f.args, "Implemented once").unwrap_err();
        assert!(format!("{error:#}").contains("Git write-tree timed out after 30s"));
        f.record.reported = true;
        f.record.recovery_required = false;
        f.record.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id: f.record.command.session_id(), message_id: agent_message_id(id),
            phase: AgentPhase::Succeeded,
            summary: format!("{PUBLICATION_BLOCKED_PREFIX}\n{error:#}\n\nAgentenergebnis:\nImplemented once"),
        }});
        f.journal.save(&f.record).unwrap();
        drop(f.journal);
        let journal = Journal::open(f.args.journal.as_deref().unwrap(), &f.args.server, f.args.id).unwrap();
        assert_eq!(review_snapshot_candidate(&journal, 0).unwrap(), Some(id));
        let preserved = journal.record(id).unwrap().unwrap().result;
        for _ in 0..2 {
            workspace::SIMULATE_WRITE_TREE_TIMEOUT.set(true);
            assert!(recover_review_snapshot(&journal, id, RequestId::new(), &f.args).is_err());
            assert_eq!(journal.record(id).unwrap().unwrap().result, preserved);
            assert_eq!(review_snapshot_candidate(&journal, 0).unwrap(), Some(id));
            assert_eq!(recovery_candidate(&journal, 0).unwrap(), None);
        }
        let proof = recover_review_snapshot(&journal, id, RequestId::new(), &f.args).unwrap();
        let replay = recover_review_snapshot(&journal, id, RequestId::new(), &f.args).unwrap();
        assert_eq!(proof.snapshot_commit, replay.snapshot_commit);
        assert_eq!(git(&f.work, &["show", &format!("{}:result.txt", proof.snapshot_commit)]).unwrap(), "result");
        assert_eq!(journal.record(id).unwrap().unwrap().result, preserved);
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), before);
        assert!(published_commit(&journal, id).is_err());
        acknowledge_recovery(&journal, id).unwrap();
        acknowledge_recovery(&journal, id).unwrap();
        assert_eq!(review_snapshot_candidate(&journal, 0).unwrap(), None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn chat_cannot_prepare_or_publish_git_result() {
        let f = fixture_with(|command| {
            command.agent_spec = Some(serde_json::from_value(serde_json::json!({
                "role": factory_protocol::directs::ROLE,
                "prompt": "Factory instructions",
                "user_prompt": "Keep these edits",
                "profile": ExecutionProfile::default()
            })).unwrap());
        }).await;
        let head = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
        let status = git(&f.work, &["status", "--porcelain=v1"]).unwrap();
        assert!(prepare_for_review(&f.journal, &f.record, &f.args, "Direct").is_err());
        assert!(publish_with_summary(&f.journal, &f.record, &f.args, "Direct").is_err());
        assert!(!f.journal.has_publication(f.record.command.id).unwrap());
        assert!(f.record.checkpoint.is_none());
        assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(git(&f.work, &["status", "--porcelain=v1"]).unwrap(), status);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn implementer_without_defer_flag_cannot_publish_and_can_only_prepare_snapshot() {
        let mut f = fixture().await;
        f.record.command.agent_spec = Some(serde_json::from_value(serde_json::json!({
            "prompt": "Implement change", "profile": ExecutionProfile::default()
        })).unwrap());
        let before = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        assert!(implementer_needs_review_snapshot(&f.record.command));
        assert!(publish_with_summary(&f.journal, &f.record, &f.args, "").is_err());
        assert!(prepare_for_review(&f.journal, &f.record, &f.args, "").unwrap().is_some());
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), before);
        assert!(!f.target.join("result.txt").exists());
        assert!(published_commit(&f.journal, f.record.command.id).is_err());
        assert!(publication_sync_source(&f.journal, f.record.command.id).is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn publication_sync_proof_accepts_confirmed_noop_without_granting_a_tag_or_push() {
        let f = fixture().await;
        publish(&f.journal, &f.record, &f.args).unwrap();
        let (repository, commit) = publication_sync_source(&f.journal, f.record.command.id).unwrap();
        let mut plan = load(&f.journal, f.record.command.id).unwrap().unwrap();
        assert_eq!(repository, plan.repository);
        assert_eq!(commit, plan.commit);
        let noop = CommandId::new();
        plan.commit = plan.parent.clone();
        save(&f.journal, noop, &plan).unwrap();
        assert_eq!(publication_sync_source(&f.journal, noop).unwrap().1, plan.parent);
        assert!(published_commit(&f.journal, noop).is_err(),
            "Sync proof must not relax the existing no-op tag/push guard");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn confirmed_direct_merge_removes_only_the_unchanged_worktree() {
        let mut f = fixture().await;
        f.record.command.intent_key = Some("YOLO-123".into());
        fs::remove_dir_all(f.work.join("target")).unwrap();
        f.record.command.agent_spec = Some(serde_json::from_value(serde_json::json!({
            "prompt": "Implement change", "profile": ExecutionProfile::default()
        })).unwrap());
        prepare_for_review(&f.journal, &f.record, &f.args, "").unwrap();
        let mut command = f.record.command.clone();
        command.id = CommandId::new();
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{}", f.record.command.id);
        let merger = f.journal.receive(command).unwrap();
        assert!(cleanup_merged_worktree(&f.journal, &merger, &f.args).is_err());
        publish_approved(&f.journal, &merger, &f.args).unwrap();
        assert_eq!(git(&f.target, &["log", "-1", "--format=%s"]).unwrap(), "YOLO-123: Update project files");
        fs::write(f.work.join("later.txt"), "not merged").unwrap();
        assert!(cleanup_merged_worktree(&f.journal, &merger, &f.args).is_err());
        assert!(f.work.join("later.txt").is_file());
        fs::remove_file(f.work.join("later.txt")).unwrap();
        cleanup_merged_worktree(&f.journal, &merger, &f.args).unwrap();
        assert!(!f.work.exists());
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "result");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn checkout_preview_keeps_staged_and_unstaged_edits_out_of_the_reviewed_commit() {
        let f = fixture().await;
        let path = f.target.join("layers.txt");
        let content = (0..30).map(|i| format!("line {i:02}\n")).collect::<String>();
        fs::write(&path, &content).unwrap();
        git(&f.target, &["add", "layers.txt"]).unwrap();
        let base = managed_commit(&f.target, &["commit-tree",
            &git(&f.target, &["write-tree"]).unwrap(), "-p",
            &git(&f.target, &["rev-parse", "HEAD"]).unwrap(), "-m", "Base layers"]).unwrap();
        git(&f.target, &["merge", "--ff-only", &base]).unwrap();
        let intent = content.replace("line 02", "intent result");
        fs::write(&path, &intent).unwrap();
        git(&f.target, &["add", "layers.txt"]).unwrap();
        let reviewed = managed_commit(&f.target, &["commit-tree",
            &git(&f.target, &["write-tree"]).unwrap(), "-p", &base, "-m", "Reviewed intent"]).unwrap();
        let staged = content.replace("line 12", "private staged edit");
        let working = staged.replace("line 25", "private unstaged edit");
        // A large ignored build directory must not consume the Git output
        // budget when inspecting an unrelated tracked file.
        fs::create_dir(f.target.join("build-cache")).unwrap();
        fs::write(f.target.join(".git/info/exclude"), "/build-cache/\n").unwrap();
        for i in 0..4500 {
            fs::write(f.target.join("build-cache").join(format!("{i:04}-{}", "x".repeat(230))), "").unwrap();
        }
        assert!(git(&f.target, &["ls-files", "--others", "-z"]).unwrap_err()
            .to_string().contains("inspection limit"));
        fs::write(&path, &staged).unwrap();
        git(&f.target, &["add", "layers.txt"]).unwrap();
        fs::write(&path, &working).unwrap();
        let layers = preview_local_layers(&f.target, &base, &reviewed).unwrap();
        let (new_index, new_work) = (&layers.staged, &layers.unstaged);
        let restored: LocalLayers = serde_json::from_str(&serde_json::to_string(&layers).unwrap()).unwrap();
        let indexes = restored.prepare_indexes(&f.target).unwrap();
        restored.rehearse_worktree_update(&f.target, indexes.path(), |_| Ok(())).unwrap();
        assert_eq!(fs::read_to_string(indexes.path().join("checkout/layers.txt")).unwrap(),
            working.replace("line 02", "intent result"));
        let raced = tempfile::tempdir().unwrap();
        let later_edit = working.replace("line 02", "edit after preview");
        let error = restored.rehearse_worktree_update(&f.target, raced.path(), |work| {
            fs::write(work.join("layers.txt"), &later_edit)?;
            Ok(())
        }).unwrap_err();
        assert!(error.to_string().contains("not uptodate"), "{error:#}");
        assert_eq!(fs::read_to_string(raced.path().join("checkout/layers.txt")).unwrap(), later_edit);
        for (name, expected) in [
            ("staged", staged.replace("line 02", "intent result")),
            ("working", working.replace("line 02", "intent result")),
        ] {
            let index = indexes.path().join(name);
            assert_eq!(git_env(&f.target, &["show", ":layers.txt"],
                &[("GIT_INDEX_FILE", git_path(&index).unwrap().as_ref())]).unwrap(), expected.trim_end());
        }
        for (head, index, work, expected) in [
            (&base, &layers.original_index, &layers.original_work, CheckoutBoundary::Original),
            (&base, &layers.original_index, new_work, CheckoutBoundary::WorkApplied),
            (&base, new_index, new_work, CheckoutBoundary::IndexApplied),
            (&reviewed, new_index, new_work, CheckoutBoundary::Published),
            (&reviewed, new_index, &layers.original_work, CheckoutBoundary::Diverged),
        ] {
            assert_eq!(restored.boundary(&base, &reviewed, head, index, work), expected);
        }
        assert_eq!(git(&f.target, &["show", &format!("{new_index}:layers.txt")]).unwrap(),
            staged.replace("line 02", "intent result").trim_end());
        assert_eq!(git(&f.target, &["show", &format!("{new_work}:layers.txt")]).unwrap(),
            working.replace("line 02", "intent result").trim_end());
        assert_eq!(git(&f.target, &["show", &format!("{reviewed}:layers.txt")]).unwrap(), intent.trim_end());
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), base);
        assert_eq!(git(&f.target, &["show", ":layers.txt"]).unwrap(), staged.trim_end());
        assert_eq!(fs::read_to_string(&path).unwrap(), working);
        let reference = "refs/yoloforge/test-reviewed";
        git(&f.target, &["update-ref", reference, &reviewed]).unwrap();
        let mut plan = Plan {
            snapshot: Some(reviewed.clone()), merger_target: None, recovery_failed_at: None,
            recovery_reported: false, checkout_preview: None, stream: f.record.command.stream_id,
            epoch: f.record.command.ownership_epoch, target: f.target.clone(),
            repository: f.target.clone(), branch: "main".into(), parent: base.clone(),
            commit: reviewed.clone(), published: false,
        };
        let id = f.record.command.id;
        let foreign_lock = f.target.join(".git/index.lock");
        fs::write(&foreign_lock, "other git process").unwrap();
        let error = promote_reviewed_checkout(&f.journal, id, &mut plan, reference, false, true).unwrap_err();
        assert!(!error.to_string().is_empty());
        assert_eq!(fs::read_to_string(&foreign_lock).unwrap(), "other git process");
        fs::remove_file(&foreign_lock).unwrap();
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), base);
        assert_eq!(git(&f.target, &["show", ":layers.txt"]).unwrap(), staged.trim_end());
        assert_eq!(fs::read_to_string(&path).unwrap(), working);
        fs::write(&path, working.replace("line 02", "overlapping private edit")).unwrap();
        assert!(layers.recheck(&f.target, &base, &reviewed).is_err());
        let error = preview_local_layers(&f.target, &base, &reviewed).unwrap_err().to_string();
        assert!(error.contains("Konflikt in ungestagten Änderungen") && error.contains("layers.txt"), "{error}");
        git(&f.target, &["add", "layers.txt"]).unwrap();
        let error = preview_local_layers(&f.target, &base, &reviewed).unwrap_err().to_string();
        assert!(error.contains("Konflikt in gestagten Änderungen") && error.contains("layers.txt"), "{error}");

        fs::write(&path, &staged).unwrap();
        git(&f.target, &["add", "layers.txt"]).unwrap();
        fs::write(&path, &working).unwrap();
        promote_reviewed_checkout(&f.journal, id, &mut plan, reference, false, true).unwrap();
        let saved = load(&f.journal, id).unwrap().unwrap();
        assert_eq!(saved.checkout_preview.as_ref(), Some(&layers));
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), reviewed);
        assert_eq!(git(&f.target, &["show", "HEAD:layers.txt"]).unwrap(), intent.trim_end());
        assert_eq!(git(&f.target, &["show", ":layers.txt"]).unwrap(),
            staged.replace("line 02", "intent result").trim_end());
        assert_eq!(fs::read_to_string(&path).unwrap(), working.replace("line 02", "intent result"));
        git(&f.target, &["update-ref", "refs/heads/main", &base, &reviewed]).unwrap();
        git(&f.target, &["read-tree", &layers.original_index]).unwrap();
        let mut reopened = load(&f.journal, id).unwrap().unwrap();
        promote_reviewed_checkout(&f.journal, id, &mut reopened, reference, false, true).unwrap();
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), reviewed);
        assert_eq!(git(&f.target, &["show", ":layers.txt"]).unwrap(),
            staged.replace("line 02", "intent result").trim_end());
        assert_eq!(fs::read_to_string(&path).unwrap(), working.replace("line 02", "intent result"));
        assert_eq!(git(&f.target, &["diff", "--cached", "--name-only"]).unwrap(), "layers.txt");
        assert_eq!(git(&f.target, &["diff", "--name-only"]).unwrap(), "layers.txt");
        // Simulate a stop after the index and files were installed, just
        // before the final compare-and-swap of the branch.
        git(&f.target, &["update-ref", "refs/heads/main", &base, &reviewed]).unwrap();
        let mut reopened = load(&f.journal, id).unwrap().unwrap();
        promote_reviewed_checkout(&f.journal, id, &mut reopened, reference, false, true).unwrap();
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), reviewed);
        assert_eq!(git(&f.target, &["show", ":layers.txt"]).unwrap(),
            staged.replace("line 02", "intent result").trim_end());
        assert_eq!(fs::read_to_string(&path).unwrap(), working.replace("line 02", "intent result"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dirty_target_does_not_prevent_review_and_merge_uses_only_the_reviewed_snapshot() {
        let mut f = fixture_with(|command|{
            command.agent_spec=Some(serde_json::from_value(serde_json::json!({
                "prompt":"Implement change","profile":ExecutionProfile::default(),"defer_publication":true
            })).unwrap());
        }).await;
        let before = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        fs::write(f.target.join("result.txt"), "local edit").unwrap();
        git(&f.work, &["switch", "--detach"]).unwrap();
        git(&f.work, &["add", "--", "result.txt"]).unwrap();
        git(&f.work, &["-c", "user.name=Test Runner", "-c", "user.email=runner@example.invalid",
            "commit", "-m", "Detached implementation result"]).unwrap();
        let detached_head = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
        f.record.reported = true;
        f.record.recovery_required = false;
        f.record.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id: f.record.command.session_id(),
            message_id: agent_message_id(f.record.command.id),
            phase: AgentPhase::Succeeded,
            summary: format!("{PUBLICATION_BLOCKED_PREFIX}\nSnapshot failed\n\nAgentenergebnis:\nReviewed result"),
        }});
        f.journal.save(&f.record).unwrap();
        assert!(execution_workspace(&f.journal, &f.record, &f.args, false).is_err());
        assert_eq!(review_snapshot_candidate(&f.journal, 0).unwrap(), Some(f.record.command.id));
        assert_eq!(recovery_candidate(&f.journal, 0).unwrap(), None);
        let proof = recover_review_snapshot(&f.journal, f.record.command.id, RequestId::new(), &f.args).unwrap();
        assert!(!proof.unchanged_tree);
        let diff = review_diff(&f.journal, f.record.command.id).unwrap();
        assert!(diff.contains("+++ b/result.txt") && diff.contains("+result"), "{diff}");
        assert!(!diff.contains("local edit"), "Review the immutable candidate, not the target checkout");
        assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), detached_head);
        assert_eq!(git(&f.work, &["rev-parse", "--symbolic-full-name", "HEAD"]).unwrap(), "HEAD");
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), before);
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "local edit");
        assert!(published_commit(&f.journal, f.record.command.id).is_err());

        let mut command = f.record.command.clone();
        command.id = CommandId::new();
        command.agent_spec = Some(serde_json::from_value(serde_json::json!({
            "role": MERGER_ROLE,
            "prompt": format!("{DIRECT_MERGE_PREFIX}{}", f.record.command.id),
            "profile": ExecutionProfile::default()
        })).unwrap());
        let merge = f.journal.receive(command).unwrap();
        let failure = publish_approved(&f.journal, &merge, &f.args).unwrap_err().to_string();
        assert!(failure.contains(LOCAL_PUBLICATION_OVERLAP) && failure.contains("result.txt"), "{failure}");
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "local edit");
        git(&f.target, &["switch", "-c", "personal-work"]).unwrap();
        fs::write(f.work.join("result.txt"), "post-review edit").unwrap();
        publish_approved(&f.journal, &merge, &f.args).unwrap();
        publish_approved(&f.journal, &merge, &f.args).unwrap();
        assert_eq!(git(&f.target, &["show", "main:result.txt"]).unwrap(), "result");
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "local edit");
        assert_eq!(fs::read_to_string(f.work.join("result.txt")).unwrap(), "post-review edit");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn reviewed_merge_retries_against_a_new_target_in_the_same_worktree() {
        let f = fixture().await;
        let (source, source_work) = parallel(&f);
        fs::write(source_work.join("result.txt"), "reviewed change").unwrap();
        prepare_for_review(&f.journal, &source, &f.args, "Implemented").unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        let mut approved = source.command.clone();
        approved.id = CommandId::new();
        approved.agent_spec = Some(serde_json::from_value(serde_json::json!({
            "role":MERGER_ROLE,"prompt":format!("{DIRECT_MERGE_PREFIX}{}", source.command.id),"profile":ExecutionProfile::default()
        })).unwrap());
        let approved = f.journal.receive(approved).unwrap();
        assert!(publish_approved(&f.journal, &approved, &f.args).unwrap_err().is::<PublicationConflict>());
        let attempt = || {
            let mut command = merger_command(&approved.command);
            command.agent_spec.as_mut().unwrap().prompt.push_str(&format!(
                "\n{MERGER_RECOVERY_PROMPT_MARKER}\n{REVIEWED_MERGER_POLICY}"));
            f.journal.receive(command).unwrap()
        };
        let first = attempt();
        let first_work = execution_workspace(&f.journal, &first, &f.args, true).unwrap();
        git(&source_work, &["add", "--all"]).unwrap();
        managed_commit(&source_work, &["commit", "-m", "Save worktree changes"]).unwrap();
        managed_commit(&source_work, &["merge", "-s", "ours", "--no-edit", &first_work.base_commit]).unwrap();
        let first_pin = merger_pin(&f.journal, &first, approved.command.id).unwrap();
        let resolve = |workspace: &Workspace, pin: &str| {
            let work = Path::new(&workspace.path);
            assert!(managed_commit(work, &["merge", "--no-edit", pin]).is_err());
            fs::write(work.join("result.txt"), "combined change").unwrap();
            git(work, &["add", "--", "result.txt"]).unwrap();
            managed_commit(work, &["commit", "-m", "resolve reviewed change"]).unwrap();
        };
        resolve(&first_work, &first_pin);
        fs::write(f.target.join("parallel.txt"), "new target change").unwrap();
        git(&f.target, &["add", "--", "parallel.txt"]).unwrap();
        managed_commit(&f.target, &["commit", "-m", "advance target"]).unwrap();
        let new_target = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        assert!(publish(&f.journal, &first, &f.args).is_err());
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), new_target);

        let second = attempt();
        let second_work = execution_workspace(&f.journal, &second, &f.args, true).unwrap();
        let second_pin = merger_pin(&f.journal, &second, approved.command.id).unwrap();
        assert_eq!(second_pin, new_target);
        assert_eq!(first_work.path, second_work.path);
        assert_eq!(merger_pin(&f.journal, &first, approved.command.id).unwrap(), first_pin);
        managed_commit(&source_work, &["merge", "--no-edit", &second_pin]).unwrap();
        publish(&f.journal, &second, &f.args).unwrap();
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "combined change");
        assert_eq!(fs::read_to_string(f.target.join("parallel.txt")).unwrap(), "new target change");
        assert_eq!(fs::read_to_string(source_work.join("result.txt")).unwrap(), "combined change");
        for ancestor in [new_target.as_str(), &second_work.base_commit] {
            git(&f.target, &["merge-base", "--is-ancestor", ancestor, "HEAD"]).unwrap();
        }

        let mut continuation = source.command.clone();
        continuation.id = CommandId::new();
        let continuation = f.journal.receive(continuation).unwrap();
        fs::write(source_work.join("followup.txt"), "follow-up").unwrap();
        prepare_for_review(&f.journal, &continuation, &f.args, "Follow-up").unwrap();
        let next = load(&f.journal, continuation.command.id).unwrap().unwrap();
        assert_eq!(next.parent, published_commit(&f.journal, second.command.id).unwrap());
        let mut publication = approved.command.clone();
        publication.id = CommandId::new();
        publication.agent_spec.as_mut().unwrap().prompt = format!("{DIRECT_MERGE_PREFIX}{}", continuation.command.id);
        let publication = f.journal.receive(publication).unwrap();
        publish_approved(&f.journal, &publication, &f.args).unwrap();
        assert_eq!(fs::read_to_string(f.target.join("parallel.txt")).unwrap(), "new target change");
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "combined change");
        assert_eq!(fs::read_to_string(f.target.join("followup.txt")).unwrap(), "follow-up");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn approved_snapshot_updates_an_unchecked_branch_without_touching_local_work() {
        let f = fixture().await;
        let before = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        git(&f.target, &["switch", "-c", "personal"]).unwrap();
        fs::write(f.target.join("result.txt"), "personal untracked work").unwrap();
        prepare_for_review(&f.journal, &f.record, &f.args, "Implemented").unwrap();
        assert_eq!(git(&f.target, &["rev-parse", "refs/heads/main"]).unwrap(), before);
        let mut command = f.record.command.clone();
        command.id = CommandId::new();
        command.agent_spec = Some(serde_json::from_value(serde_json::json!({
            "role":MERGER_ROLE,"prompt":format!("{DIRECT_MERGE_PREFIX}{}", f.record.command.id),"profile":ExecutionProfile::default()
        })).unwrap());
        let publication = f.journal.receive(command).unwrap();
        fs::rename(&f.work, f.work.with_extension("saved")).unwrap();
        let candidate = integration_candidate(&f.journal, &publication, &f.args).unwrap();
        assert_eq!(candidate.shared_base, before);
        assert!(candidate.resolution_base.is_none(),
            "An upload prerequisite must not turn an approved snapshot into a conflict resolution");
        assert_eq!(candidate.oid, source_plan(&f.journal, &publication, f.record.command.id)
            .unwrap().snapshot.unwrap());
        publish_approved(&f.journal, &publication, &f.args).unwrap();
        assert_eq!(git(&f.target, &["symbolic-ref", "--short", "HEAD"]).unwrap(), "personal");
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), before);
        assert_eq!(git(&f.target, &["show", "main:result.txt"]).unwrap(), "result");
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "personal untracked work");
    }
    fn parallel(f: &Fixture) -> (Record, PathBuf) {
        let mut command = f.record.command.clone();
        command.id = CommandId::new();
        command.stream_id = StreamId::new();
        command.workspace_spec.as_mut().unwrap().branch = format!("factory/{}", command.stream_id);
        let record = f.journal.receive(command).unwrap();
        let CommandOutput::Workspace { workspace } = workspace::prepare(
            &f.journal,
            &record.command,
            None,
            f.args.workspace_root.as_deref().unwrap(),
        ) else {
            panic!("parallel workspace failed")
        };
        (record, PathBuf::from(workspace.path))
    }

    fn merger_command(source: &RunnerCommand) -> RunnerCommand {
        let mut command = source.clone();
        command.id = CommandId::new();
        command.state = CommandState::Pending;
        command.agent_spec = Some(serde_json::from_value(serde_json::json!({
            "prompt": format!("{MERGE_PARENT_PREFIX}{}", source.id),
            "role": MERGER_ROLE,
            "profile": ExecutionProfile::default(),
        })).unwrap());
        command
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn factory_managed_results_advance_the_base_without_resetting_the_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("work");
        let journal_path = dir.path().join("journal");
        let runner = RunnerId::new();
        let project = ProjectId::new();
        let stream = StreamId::new();
        let args = Args::parse_from([
            "runner", "--id", &runner.to_string(), "--name", "test",
            "--journal", journal_path.to_str().unwrap(),
            "--workspace-root", root.to_str().unwrap(),
        ]);
        let command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":stream,"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "intent_key":"APP-42",
            "workspace_spec":{"project_id":project,"branch":format!("factory/{stream}"),
            "base_branch":"main","setup":{"runner_id":runner,
            "repository_source":"factory:managed","repository_path":"",
            "service_registration":"","harness":null}}
        })).unwrap();
        let journal = Journal::open(&journal_path, &args.server, runner).unwrap();
        let mut record = journal.receive(command).unwrap();
        crate::managed::ensure_repository(&journal, &mut record, &args).await.unwrap();
        let CommandOutput::Workspace { workspace } = workspace::prepare(
            &journal, &record.command, None, &root,
        ) else { panic!("managed workspace failed") };
        let work = PathBuf::from(workspace.path);
        fs::write(work.join("result.txt"), "remote result").unwrap();
        let mut parallel = record.command.clone();
        parallel.id = CommandId::new();
        parallel.stream_id = StreamId::new();
        parallel.workspace_spec.as_mut().unwrap().branch = format!("factory/{}", parallel.stream_id);
        let source = journal.receive(parallel).unwrap();
        let CommandOutput::Workspace { workspace: parallel_work } =
            workspace::prepare(&journal, &source.command, None, &root)
        else { panic!("parallel managed workspace failed") };
        let original = Path::new(&parallel_work.path);
        fs::write(original.join("result.txt"), "parallel result").unwrap();
        let published = publish_with_summary(&journal, &record, &args, "Remote result")
            .unwrap().unwrap();
        assert_eq!(published, work);
        assert_eq!(git(&work, &["show", "-s", "--format=%s", "main"]).unwrap(), "APP-42: Remote result");
        assert_eq!(git(&work, &["status", "--porcelain", "--untracked-files=all"]).unwrap(), "?? result.txt");
        let repository = workspace::repository(
            &journal, record.command.workspace_spec.as_ref().unwrap(), None, &root,
        ).unwrap();
        assert_eq!(git(&repository, &["show", "main:result.txt"]).unwrap(), "remote result");
        assert_ne!(git(&work, &["rev-parse", "HEAD"]).unwrap(),
            git(&repository, &["rev-parse", "main"]).unwrap());
        assert!(publish_with_summary(&journal, &record, &args, "Remote result").is_ok());
        assert!(publish(&journal, &source, &args).unwrap_err().is::<PublicationConflict>());
        let merger = journal.receive(merger_command(&source.command)).unwrap();
        let isolated = execution_workspace(&journal, &merger, &args, true).unwrap();
        git(original, &["add", "--all"]).unwrap();
        managed_commit(original, &["commit", "-m", "Save worktree changes"]).unwrap();
        managed_commit(original, &["merge", "-s", "ours", "--no-edit", &isolated.base_commit]).unwrap();
        let isolated = Path::new(&isolated.path);
        let target = git(&repository, &["rev-parse", "main"]).unwrap();
        assert!(managed_commit(isolated, &["merge", "--no-edit", &target]).is_err());
        fs::write(isolated.join("result.txt"), "merged result").unwrap();
        git(isolated, &["add", "--", "result.txt"]).unwrap();
        managed_commit(isolated, &["commit", "-m", "resolve conflict"]).unwrap();
        publish(&journal, &merger, &args).unwrap();
        assert_eq!(git(&repository, &["show", "main:result.txt"]).unwrap(), "merged result");
        assert_eq!(fs::read_to_string(original.join("result.txt")).unwrap(), "merged result");
        assert_eq!(managed_export_commit(&journal, &merger.command, &workspace::common_dir(&repository).unwrap()).unwrap(),
            Some(git(&repository, &["rev-parse", "main"]).unwrap()));
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn split_git_tags_the_published_commit_and_reconciles_without_a_second_tag() {
        let mut f = fixture_with(|command|{
            command.intent_key=Some("YOLO-123".into());
            command.workspace_spec.as_mut().unwrap().target_git=Some(TargetGitPlan{
                commit:true,commit_message:Some("User-selected subject".into()),tag:Some(TargetTag::Patch),
                ..Default::default()
            });
        }).await;
        // This fixture simulates a locally owned execution, not recovery after
        // losing the accepted command's write-ahead journal.
        f.record.recovery_required = false;
        let before = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
        fs::write(f.target.join("dirty"), "user file").unwrap();
        assert!(publish(&f.journal, &f.record, &f.args).is_err());
        assert!(published_commit(&f.journal, f.record.command.id).is_err());
        assert_eq!(git(&f.target, &["tag", "--list"]).unwrap(), "");
        fs::remove_file(f.target.join("dirty")).unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        let commit = published_commit(&f.journal, f.record.command.id).unwrap();
        assert_eq!(git(&f.target, &["log", "-1", "--format=%s"]).unwrap(), "YOLO-123: User-selected subject");
        assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), before);
        assert_ne!(before, commit);
        assert!(crate::target_git::execute(&f.journal, &mut f.record, Some(&commit)).0);
        assert_eq!(git(&f.target, &["rev-parse", "v0.1.0"]).unwrap(), commit);
        let mut replay = f.journal.receive(f.record.command.clone()).unwrap();
        assert!(crate::target_git::execute(&f.journal, &mut replay, Some(&commit)).0);
        assert_eq!(git(&f.target, &["tag", "--list"]).unwrap(), "v0.1.0");
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn parallel_disjoint_results_combine_and_continuations_do_not_erase_other_work() {
        let f = fixture().await;
        let (mut second, work) = parallel(&f);
        second.command.intent_key = Some("YOLO-124".into());
        fs::write(work.join("other.txt"), "second result").unwrap();
        let head = git(&work, &["rev-parse", "HEAD"]).unwrap();
        let index = git(&work, &["ls-files", "--stage"]).unwrap();
        publish_with_summary(&f.journal, &f.record, &f.args, "Add first result").unwrap();
        let first = git(&f.target, &["show", "-s", "--format=%an%n%ae%n%cn%n%ce%n%s"]).unwrap();
        assert_eq!(first, "Local Developer\ndeveloper@example.invalid\nLocal Developer\ndeveloper@example.invalid\nAdd first result");
        publish_with_summary(
            &f.journal, &second, &f.args, "### Add second result\n\nWrite the parallel output to other.txt.",
        ).unwrap();
        let combined = git(&f.target, &["show", "-s", "--format=%an%n%ae%n%s%n%b"]).unwrap();
        assert!(combined.starts_with("Local Developer\ndeveloper@example.invalid\nYOLO-124: Add second result\n"));
        assert!(combined.contains("Write the parallel output to other.txt."));
        assert_eq!(
            fs::read_to_string(f.target.join("result.txt")).unwrap(),
            "result"
        );
        assert_eq!(
            fs::read_to_string(f.target.join("other.txt")).unwrap(),
            "second result"
        );
        assert_eq!(git(&work, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(git(&work, &["ls-files", "--stage"]).unwrap(), index);
        let combined = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        publish(&f.journal, &second, &f.args).unwrap();
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), combined);
        second.command.id = CommandId::new();
        fs::write(work.join("other.txt"), "second followup").unwrap();
        publish(&f.journal, &second, &f.args).unwrap();
        assert_eq!(
            fs::read_to_string(f.target.join("result.txt")).unwrap(),
            "result"
        );
        assert_eq!(
            fs::read_to_string(f.target.join("other.txt")).unwrap(),
            "second followup"
        );
        let mut first = f.record.clone();
        first.command.id = CommandId::new();
        fs::write(f.work.join("result.txt"), "first followup").unwrap();
        publish(&f.journal, &first, &f.args).unwrap();
        assert_eq!(
            fs::read_to_string(f.target.join("result.txt")).unwrap(),
            "first followup"
        );
        assert_eq!(
            fs::read_to_string(f.target.join("other.txt")).unwrap(),
            "second followup"
        );
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn automatic_merge_never_executes_repository_merge_drivers() {
        let f = fixture().await;
        let (second, work) = parallel(&f);
        let marker = f._dir.path().join("driver-ran");
        // Concurrent add/add uses the custom driver if it is not overridden.
        fs::write(f.work.join(".gitattributes"), "result.txt merge=hostile\n").unwrap();
        fs::write(work.join(".gitattributes"), "result.txt merge=hostile\n").unwrap();
        fs::write(work.join("result.txt"), "other").unwrap();
        git(
            &work,
            &[
                "config",
                "merge.hostile.driver",
                &format!("touch {}; true", marker.display()),
            ],
        )
        .unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        assert!(publish(&f.journal, &second, &f.args).is_err());
        assert!(!marker.exists());
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn same_file_nonoverlapping_changes_merge_but_delete_modify_conflicts() {
        for deletion in [false, true] {
            let mut f = fixture().await;
            let original = "first\nsecond\nthird\nfourth\nfifth\nsixth\nlast\n";
            fs::write(f.work.join("result.txt"), original).unwrap();
            publish(&f.journal, &f.record, &f.args).unwrap();
            let (second, work) = parallel(&f);
            fs::write(
                work.join("result.txt"),
                original.replace("last", "last changed"),
            )
            .unwrap();
            f.record.command.id = CommandId::new();
            if deletion {
                fs::remove_file(f.work.join("result.txt")).unwrap();
            } else {
                fs::write(
                    f.work.join("result.txt"),
                    original.replace("first", "first changed"),
                )
                .unwrap();
            }
            publish(&f.journal, &f.record, &f.args).unwrap();
            if deletion {
                let error = publish(&f.journal, &second, &f.args).unwrap_err();
                assert!(error.downcast_ref::<PublicationConflict>().is_some());
                assert!(error.to_string().contains("result.txt"));
                assert!(!f.target.join("result.txt").exists());
            } else {
                publish(&f.journal, &second, &f.args).unwrap();
                assert_eq!(
                    fs::read_to_string(f.target.join("result.txt")).unwrap(),
                    original
                        .replace("first", "first changed")
                        .replace("last", "last changed")
                );
            }
        }
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn merger_publishes_both_parents_from_the_implementer_worktree() {
        let f = fixture().await;
        let (source, original_work) = parallel(&f);
        fs::write(original_work.join("result.txt"), "competing result").unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        let target = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        fs::write(f.target.join(".gitignore"), "target/\n# local staged edit\n").unwrap();
        git(&f.target, &["add", "--", ".gitignore"]).unwrap();
        fs::write(f.target.join(".gitignore"), "target/\n# local unstaged edit\n").unwrap();
        fs::write(f.target.join(" local notes"), "untracked user file").unwrap();
        fs::write(f.target.join("result.txt"), "unpublished user changes").unwrap();
        let staged = git(&f.target, &["diff", "--cached", "--", ".gitignore"]).unwrap();
        assert!(publish(&f.journal, &source, &f.args).unwrap_err().is::<PublicationConflict>());
        let mut merger = f.journal.receive(merger_command(&source.command)).unwrap();
        let workspace = execution_workspace(&f.journal, &merger, &f.args, true).unwrap();
        let work = Path::new(&workspace.path);
        assert_eq!(fs::canonicalize(work).unwrap(), fs::canonicalize(&original_work).unwrap());
        assert!(publish(&f.journal, &merger, &f.args).is_err());
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target);
        git(work, &["add", "--all"]).unwrap();
        managed_commit(work, &["commit", "-m", "Save worktree changes"]).unwrap();
        managed_commit(work, &["merge", "-s", "ours", "--no-edit", &workspace.base_commit]).unwrap();
        assert!(managed_commit(work, &["merge", "--no-edit", &target]).is_err());
        fs::write(work.join("result.txt"), "combined result").unwrap();
        git(work, &["add", "--", "result.txt"]).unwrap();
        managed_commit(work, &["commit", "-m", "resolve conflict"]).unwrap();
        let error = publish(&f.journal, &merger, &f.args).unwrap_err();
        assert!(error.to_string().contains("überschneiden"), "{error}");
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target);
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "unpublished user changes");
        assert_eq!(git(&f.target, &["diff", "--cached", "--", ".gitignore"]).unwrap(), staged);
        assert!(published_commit(&f.journal, merger.command.id).is_err());
        merger.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id: merger.command.session_id(), message_id: agent_message_id(merger.command.id),
            phase: AgentPhase::Succeeded, summary: format!("{PUBLICATION_BLOCKED_PREFIX}\n{error}"),
        }});
        merger.reported = true;
        f.journal.save(&merger).unwrap();
        assert_eq!(recovery_candidate(&f.journal, 0).unwrap(), Some(merger.command.id));
        assert!(recover_prepared(&f.journal, merger.command.id, RequestId::new()).is_err());
        assert!(recover_prepared(&f.journal, merger.command.id, RequestId::new()).unwrap().is_none());
        let journal_path = f.args.journal.as_ref().unwrap().clone();
        drop(f.journal);
        let journal = Journal::open(&journal_path, &f.args.server, f.args.id).unwrap();
        assert_eq!(recovery_candidate(&journal, 0).unwrap(), Some(merger.command.id));
        assert!(recover_prepared(&journal, merger.command.id, RequestId::new()).unwrap().is_none());
        fs::write(work.join("result.txt"), "later edit in merger worktree").unwrap();
        // Simulate the user moving the overlapping edit out of the checkout.
        git(&f.target, &["restore", "--", "result.txt"]).unwrap();
        let proof = recover_prepared(&journal, merger.command.id, RequestId::new()).unwrap().unwrap();
        let replay = recover_prepared(&journal, merger.command.id, RequestId::new()).unwrap().unwrap();
        assert_eq!(proof.target_commit, replay.target_commit);
        assert_eq!(proof.snapshot_commit, replay.snapshot_commit);
        acknowledge_recovery(&journal, merger.command.id).unwrap();
        assert!(recovery_candidate(&journal, 0).unwrap().is_none());
        let head = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(proof.target_commit, head);
        for commit in [&target, &workspace.base_commit] {
            git(&f.target, &["merge-base", "--is-ancestor", commit, &head]).unwrap();
        }
        assert_eq!(fs::read_to_string(f.target.join("result.txt")).unwrap(), "combined result");
        assert_eq!(fs::read_to_string(original_work.join("result.txt")).unwrap(), "later edit in merger worktree");
        assert_eq!(fs::read_to_string(work.join("result.txt")).unwrap(), "later edit in merger worktree");
        assert_eq!(git(&f.target, &["diff", "--cached", "--", ".gitignore"]).unwrap(), staged);
        assert_eq!(fs::read_to_string(f.target.join(".gitignore")).unwrap(), "target/\n# local unstaged edit\n");
        assert_eq!(fs::read_to_string(f.target.join(" local notes")).unwrap(), "untracked user file");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn parallel_conflict_retains_snapshot_and_explicit_followup_can_resolve_it() {
        let f = fixture().await;
        let (mut second, work) = parallel(&f);
        fs::write(work.join("result.txt"), "competing result").unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        let target = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        let error = publish(&f.journal, &second, &f.args)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("Paralleler Ergebniskonflikt") && error.contains("result.txt"),
            "{error}"
        );
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target);
        assert_eq!(
            fs::read_to_string(work.join("result.txt")).unwrap(),
            "competing result"
        );
        // Restart cannot silently replace the original candidate with later edits.
        fs::write(work.join("result.txt"), "later edits").unwrap();
        let args = f.args.clone();
        let journal_path = args.journal.as_ref().unwrap().clone();
        drop(f.journal);
        let journal = Journal::open(&journal_path, &args.server, args.id).unwrap();
        assert!(publish(&journal, &second, &args)
            .unwrap_err()
            .to_string()
            .contains("Paralleler Ergebniskonflikt"));
        // Targeted follow-up combines both histories in its own execution branch.
        git(&work, &["add", "--all"]).unwrap();
        git(
            &work,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-m",
                "retain second result",
            ],
        )
        .unwrap();
        assert!(git(
            &work,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "merge",
                "--no-edit",
                &target
            ]
        )
        .is_err());
        fs::write(work.join("result.txt"), "result plus competing result").unwrap();
        git(&work, &["add", "--all"]).unwrap();
        git(
            &work,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-m",
                "resolve both results",
            ],
        )
        .unwrap();
        second.command.id = CommandId::new();
        publish(&journal, &second, &args).unwrap();
        assert_eq!(
            fs::read_to_string(f.target.join("result.txt")).unwrap(),
            "result plus competing result"
        );
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn publishes_ignored_aware_snapshot_and_next_task_sees_result_without_mutating_execution_index(
    ) {
        let f = fixture().await;
        let head = git(&f.work, &["rev-parse", "HEAD"]).unwrap();
        let index = git(&f.work, &["ls-files", "--stage"]).unwrap();
        assert_eq!(
            publish(&f.journal, &f.record, &f.args).unwrap(),
            Some(f.target.canonicalize().unwrap())
        );
        assert_eq!(
            fs::read_to_string(f.target.join("result.txt")).unwrap(),
            "result"
        );
        assert!(!f.target.join("target").exists());
        assert_eq!(git(&f.work, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(git(&f.work, &["ls-files", "--stage"]).unwrap(), index);
        let target_head = git(&f.target, &["rev-parse", "HEAD"]).unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        assert_eq!(git(&f.target, &["rev-parse", "HEAD"]).unwrap(), target_head);
        let mut next = f.record.command.clone();
        next.id = CommandId::new();
        next.stream_id = StreamId::new();
        next.workspace_spec.as_mut().unwrap().branch = format!("factory/{}", next.stream_id);
        let CommandOutput::Workspace { workspace } = workspace::prepare(
            &f.journal,
            &next,
            None,
            f.args.workspace_root.as_deref().unwrap(),
        ) else {
            panic!()
        };
        assert_eq!(
            fs::read_to_string(Path::new(&workspace.path).join("result.txt")).unwrap(),
            "result"
        );
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn target_edits_block_publication_and_completed_replay_preserves_later_user_edits() {
        let f = fixture().await;
        fs::write(f.target.join("result.txt"), "user").unwrap();
        assert!(publish(&f.journal, &f.record, &f.args).is_err());
        assert_eq!(
            fs::read_to_string(f.target.join("result.txt")).unwrap(),
            "user"
        );
        fs::remove_file(f.target.join("result.txt")).unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        fs::write(f.target.join("result.txt"), "later user edit").unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        assert_eq!(
            fs::read_to_string(f.target.join("result.txt")).unwrap(),
            "later user edit"
        );
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn refuses_to_overwrite_ignored_target_files_when_result_starts_tracking_them() {
        let mut f = fixture().await;
        fs::write(f.work.join(".gitignore"), "target/\nprivate.txt\n").unwrap();
        publish(&f.journal, &f.record, &f.args).unwrap();
        fs::write(f.target.join("private.txt"), "user data").unwrap();
        fs::write(f.work.join(".gitignore"), "target/\n").unwrap();
        fs::write(f.work.join("private.txt"), "agent output").unwrap();
        f.record.command.id = CommandId::new();
        assert!(publish(&f.journal, &f.record, &f.args).is_err());
        assert_eq!(
            fs::read_to_string(f.target.join("private.txt")).unwrap(),
            "user data"
        );
    }
    #[tokio::test(flavor = "multi_thread")]
    async fn resumes_pinned_snapshot_after_target_fast_forward_without_resnapshotting_new_edits() {
        let f = fixture().await;
        publish(&f.journal, &f.record, &f.args).unwrap();
        let mut plan: Plan = load(&f.journal, f.record.command.id).unwrap().unwrap();
        plan.published = false;
        save(&f.journal, f.record.command.id, &plan).unwrap();
        git(
            &plan.repository,
            &["update-ref", "refs/heads/main", &plan.parent, &plan.commit],
        )
        .unwrap();
        fs::write(f.work.join("result.txt"), "later agent edit").unwrap();
        let args = f.args.clone();
        let record = f.record.clone();
        let target = f.target.clone();
        let path = args.journal.as_ref().unwrap().clone();
        drop(f.journal);
        let journal = Journal::open(&path, &args.server, args.id).unwrap();
        publish(&journal, &record, &args).unwrap();
        assert_eq!(
            fs::read_to_string(target.join("result.txt")).unwrap(),
            "result"
        );
        assert_eq!(
            git(&plan.repository, &["rev-parse", "main"]).unwrap(),
            plan.commit
        );
        let mut continuation = record;
        continuation.command.id = CommandId::new();
        publish(&journal, &continuation, &args).unwrap();
        assert_eq!(
            fs::read_to_string(target.join("result.txt")).unwrap(),
            "later agent edit"
        );
    }
}
