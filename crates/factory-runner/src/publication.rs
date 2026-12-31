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
    format!(
        "refs/yoloforge/merger-targets/{}",
        if per_attempt_merger(record) {
            record.command.id
        } else {
            source
        }
    )
}

fn merger_pin(j: &Journal, record: &Record, source: CommandId) -> Result<String> {
    let plan = source_plan(j, record, source)?;
    if per_attempt_merger(record) {
        return git(
            &plan.repository,
            &["rev-parse", "--verify", &merger_target_ref(record, source)],
        );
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
    if direct_merge_source(&record.command).is_some()
        || personal_merger(&record.command).is_some()
        || project_merger_base(&record.command).is_some()
    {
        return Ok(None);
    }
    let Some(spec) = record
        .command
        .agent_spec
        .as_ref()
        .filter(|s| s.role == MERGER_ROLE)
    else {
        return Ok(None);
    };
    Ok(Some(
        spec.prompt
            .lines()
            .next()
            .and_then(|line| line.strip_prefix(MERGE_PARENT_PREFIX))
            .context("Merger source command missing")?
            .parse()
            .map_err(|_| anyhow::anyhow!("Invalid Merger source command"))?,
    ))
}

// Conflict resolution now lives in the original worktree. A continuation
// after a resolution must diff from the combined tree, not the old snapshot.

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

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/publication/support/impl_LocalLayers.rs"
));

fn initialize_mirror(root: &Path, selected: &Path, spec: &WorkspaceSpec) -> Result<Workspace> {
    let import = spec
        .checkpoint
        .as_ref()
        .context("Return checkpoint was not pinned")?;
    let parent = selected.parent().context("Mirror parent missing")?;
    let parent =
        fs::canonicalize(parent).context("Der Elternordner der lokalen Spiegelkopie fehlt.")?;
    let name = selected.file_name().context("Mirror folder name missing")?;
    let target = parent.join(name);
    ensure!(
        (target == selected || git_path(&target)? == git_path(selected)?)
            && fs::symlink_metadata(&target).is_err(),
        "Der Pfad der lokalen Spiegelkopie ist nicht neu oder nicht kanonisch."
    );
    let temp = tempfile::tempdir_in(&parent)?;
    git(temp.path(), &["init", "-b", &spec.base_branch])?;
    safe_checkout_filters(temp.path())?;
    let commit = crate::checkpoint::import_objects(temp.path(), root, import)?;
    git(temp.path(), &["reset", "--hard", &commit])?;
    ensure!(
        git(temp.path(), &["symbolic-ref", "HEAD"])? == format!("refs/heads/{}", spec.base_branch),
        "Mirror branch differs"
    );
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
    let setup = spec
        .setup
        .as_ref()
        .context("Return checkout was not pinned")?;
    let import = spec
        .checkpoint
        .as_ref()
        .context("Return checkpoint was not pinned")?;
    ensure!(
        setup.repository_source == CHECKPOINT_RETURN,
        "Not a checkpoint return"
    );
    let selected = Path::new(&setup.repository_path);
    ensure!(
        selected.is_absolute(),
        "Der lokale Projektordner ist nicht absolut."
    );
    if matches!(fs::symlink_metadata(selected), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return initialize_mirror(&fs::canonicalize(root)?, selected, spec);
    }
    ensure!(
        fs::symlink_metadata(selected)?.is_dir(),
        "Der lokale Projektordner wurde durch einen Link ersetzt."
    );
    let target = fs::canonicalize(selected)?;
    ensure!(
        fs::canonicalize(git(&target, &["rev-parse", "--show-toplevel"])?)? == target,
        "Der lokale Projektpfad ist nicht der Git-Checkout."
    );
    // Checkout filters can run arbitrary commands on data added to a remote tree.
    safe_checkout_filters(&target)?;
    let head = git(&target, &["rev-parse", "HEAD"])?;
    unchanged_target(&target, &spec.base_branch, &head)?;
    let commit = crate::checkpoint::import_objects(&target, &fs::canonicalize(root)?, import)?;
    if git(&target, &["merge-base", "--is-ancestor", &commit, &head]).is_err() {
        git(&target, &["merge-base", "--is-ancestor", &head, &commit]).context(
            "Lokaler und übertragener Stand sind auseinanderentwickelt; nichts überschrieben.",
        )?;
        unchanged_target(&target, &spec.base_branch, &head)?;
        git(&target, &["-c", "merge.autoStash=false", "-c", "submodule.recurse=false",
            "merge", "--ff-only", "--no-overwrite-ignore", &commit])
            .context("Fast-forward des lokalen Checkouts fehlgeschlagen; lokale Dateien wurden nicht erzwungen überschrieben.")?;
    }
    Ok(Workspace {
        path: target.display().to_string(),
        branch: spec.base_branch.clone(),
        base_commit: commit,
    })
}
pub fn publish(j: &Journal, r: &Record, args: &Args) -> Result<Option<PathBuf>> {
    let summary = match &r.result {
        Some(CommandOutput::Agent { agent }) => &agent.summary,
        _ => "",
    };
    publish_with_summary(j, r, args, summary)
}

pub fn publish_with_summary(
    j: &Journal,
    r: &Record,
    args: &Args,
    summary: &str,
) -> Result<Option<PathBuf>> {
    ensure!(
        !is_implementer(&r.command),
        "Implementer cannot publish to the target branch"
    );
    publish_or_prepare(j, r, args, summary, false)
}

pub(crate) fn is_approved_publication(command: &RunnerCommand) -> bool {
    direct_merge_source(command).is_some()
}

/// Infrastructure failures leave this exact command and snapshot unfinished.
/// The runner retries it from its journal; no successful agent result, new
/// approval command or model turn is manufactured for a failed upload.
pub(crate) fn complete_approved_submission(
    record: &mut Record,
    result: Result<Option<factory_protocol::project_sync::Integration>>,
) -> Result<()> {
    let summary = match result {
        Ok(Some(_)) => INTEGRATION_WAITING_NOTE.into(),
        Ok(None) => format!("{PUBLICATION_CONFIRMED_PREFIX}\nGeprüfter Snapshot auf dem Zielbranch bestätigt."),
        Err(error) if error.is::<PublicationConflict>() => format!("{PUBLICATION_CONFLICT_PREFIX}\n{error}"),
        Err(error) => return Err(error.context("Snapshot-Übertragung wartet; derselbe Auftrag und freigegebene Snapshot bleiben erhalten")),
    };
    record.result = Some(CommandOutput::Agent {
        agent: AgentProgress {
            session_id: record.command.session_id(),
            message_id: agent_message_id(record.command.id),
            phase: AgentPhase::Succeeded,
            summary,
        },
    });
    Ok(())
}

pub(crate) fn prepare_for_review(
    j: &Journal,
    r: &Record,
    args: &Args,
    summary: &str,
) -> Result<Option<PathBuf>> {
    workspace::with_snapshot_git_budget(|| publish_or_prepare(j, r, args, summary, true))
}

pub(crate) struct IntegrationCandidate {
    pub repository: PathBuf,
    pub oid: String,
    pub resolution_base: Option<String>,
}

struct CheckoutIndexLock {
    path: Option<PathBuf>,
    #[cfg(unix)]
    proof: Option<PathBuf>,
    #[cfg(unix)]
    _lease: fs::File,
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/publication/support/checkout_lock_recovery_never_removes_live_or_foreign_locks.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/publication/support/direct_discard_rejects_worktree_edits_after_confirmation.rs"
));

#[cfg(test)]
#[path = "../tests/unit/publication/tests.rs"]
mod tests;

#[path = "publication/checkout_layers.rs"]
mod checkout_layers;
#[path = "publication/managed.rs"]
mod managed;
#[path = "publication/merger.rs"]
mod merger;
#[path = "publication/promotion.rs"]
mod promotion;
#[path = "publication/publish.rs"]
mod publish;
#[path = "publication/recovery.rs"]
mod recovery;
use checkout_layers::preview_local_layers;
use checkout_layers::tracked_checkout_layers;
pub(crate) use checkout_layers::{configured_filters, safe_checkout_filters};
pub(crate) use managed::commit_tree;
pub(crate) use managed::intent_commit_message;
use managed::managed_commit;
use managed::publish_managed;
use managed::summary_commit_message;
use merger::check_merger_target;
pub(crate) use merger::execution_workspace;
use merger::previous_implementation;
use merger::protect_local_edits;
pub(crate) use merger::reviewed_repository;
use merger::source_plan;
use merger::target_at;
pub(crate) use merger::unchanged_target;
use merger::verify_merger;
use promotion::lock_checkout_index;
use promotion::promote_reviewed_checkout;
#[cfg(unix)]
#[cfg(unix)]
#[cfg(unix)]
#[cfg(test)]
use promotion::recover_checkout_lock;
pub(crate) use publish::integration_candidate;
pub(crate) use publish::publish_approved;
use publish::publish_or_prepare;
pub(crate) use recovery::acknowledge_recovery;
pub(crate) use recovery::managed_export_commit;
pub(crate) use recovery::publication_sync_source;
pub(crate) use recovery::published_commit;
pub(crate) use recovery::published_unchanged_tree;
pub(crate) use recovery::recover_prepared;
pub(crate) use recovery::recover_review_snapshot;
pub(crate) use recovery::recovery_candidate;
pub(crate) use recovery::review_diff;
pub(crate) use recovery::review_snapshot_candidate;
pub(crate) use recovery::statistics_snapshot;
pub(crate) use recovery::verify_direct_discard_tree;
pub(crate) use recovery::verify_integrated_snapshot;
