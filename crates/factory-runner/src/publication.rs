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

    
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/publication/support/impl_LocalLayers.rs"));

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
}

pub(crate) fn integration_candidate(j: &Journal, r: &Record, args: &Args) -> Result<IntegrationCandidate> {
    if let Some(base)=project_merger_base(&r.command) {
        let expected=execution_workspace(j,r,args,false)?;
        let path=Path::new(&expected.path);
        ensure!(git(path,&["status","--porcelain","--untracked-files=normal"])?.is_empty(),"{MERGER_UNCOMMITTED_RESULT}");
        git(path,&["merge-base","--is-ancestor",base,"HEAD"])?;
        return Ok(IntegrationCandidate { repository: workspace::common_dir(path)?,
            oid: git(path,&["rev-parse","HEAD"])?, resolution_base: None });
    }
    if let Some((_, base, source)) = personal_merger(&r.command) {
        let expected = execution_workspace(j, r, args, false)?;
        let path = Path::new(&expected.path);
        ensure!(git(path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty(), "{MERGER_UNCOMMITTED_RESULT}");
        for parent in [base, source] { git(path, &["merge-base", "--is-ancestor", parent, "HEAD"])?; }
        return Ok(IntegrationCandidate { repository: workspace::common_dir(path)?,
            oid: git(path, &["rev-parse", "HEAD"])?, resolution_base: Some(base.to_owned()) });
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
            resolution_base: Some(base) });
    };
    let snapshot = plan.snapshot.context("Missing reviewed snapshot")?;
    let source = direct_merge_source(&r.command).context("Missing reviewed source")?;
    let reference = format!("refs/yoloforge/publication-snapshots/{source}");
    ensure!(git(&plan.repository, &["rev-parse", &reference])? == snapshot, "Reviewed snapshot changed");
    Ok(IntegrationCandidate { repository: plan.repository, oid: snapshot,
        resolution_base: base })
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

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/publication/support/checkout_lock_recovery_never_removes_live_or_foreign_locks.rs"));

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

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/publication/support/direct_discard_rejects_worktree_edits_after_confirmation.rs"));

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
#[path = "../tests/unit/publication/tests.rs"]
mod tests;
