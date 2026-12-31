use super::*;

pub(crate) fn published_unchanged_tree(journal: &Journal, id: CommandId) -> Result<bool> {
    let Some(plan) = load(journal, id)? else {
        return Ok(false);
    };
    let Some(snapshot) = plan.snapshot else {
        return Ok(false);
    };
    let tree = git(
        &plan.repository,
        &["rev-parse", &format!("{snapshot}^{{tree}}")],
    )?;
    let parent_tree = git(
        &plan.repository,
        &["rev-parse", &format!("{snapshot}^1^{{tree}}")],
    )?;
    Ok(tree == parent_tree)
}

pub(crate) fn review_diff(journal: &Journal, id: CommandId) -> Result<String> {
    let plan = load(journal, id)?.context("Missing review snapshot plan")?;
    let snapshot = plan.snapshot.context("Missing review snapshot")?;
    let parent = format!("{snapshot}^1");
    let mut diff = git(
        &plan.repository,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            &parent,
            &snapshot,
            "--",
        ],
    )
    .or_else(|_| {
        git(
            &plan.repository,
            &[
                "diff",
                "--stat",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                &parent,
                &snapshot,
                "--",
            ],
        )
        .map(|stat| format!("[Patch unavailable; diff stat only]\n{stat}"))
    })?;
    if diff.len() > 12_000 {
        let mut end = 12_000;
        while !diff.is_char_boundary(end) {
            end -= 1;
        }
        diff.truncate(end);
        diff.push_str("\n[Diff truncated]");
    }
    Ok(diff)
}

/// Read only an already completed workflow snapshot. Never prepare, commit,
/// fetch or publish anything for statistics; Chats have no such operation.
pub(crate) fn statistics_snapshot(
    journal: &Journal,
    command: &RunnerCommand,
) -> Result<Option<(PathBuf, String)>> {
    if !factory_protocol::statistics::intent_snapshot_allowed(command) {
        return Ok(None);
    }
    let Some(plan) = load(journal, command.id)? else {
        return Ok(None);
    };
    let commit = plan
        .snapshot
        .or_else(|| plan.published.then_some(plan.commit));
    Ok(commit.map(|commit| (plan.repository, commit)))
}

/// A Direct confirmation covers the previewed tree, not edits made afterwards.
pub(crate) fn verify_direct_discard_tree(
    journal: &Journal,
    command: CommandId,
    workspace: &Workspace,
    root: &Path,
) -> Result<()> {
    let path = Path::new(&workspace.path);
    let snapshot = load(journal, command)?
        .and_then(|p| p.snapshot)
        .unwrap_or_else(|| workspace.base_commit.clone());
    safe_checkout_filters(path)?;
    crate::input_files::verify_untracked(path)?;
    let index = tempfile::tempdir_in(root)?;
    let index_path = git_path(&index.path().join("preview-index"))?.into_owned();
    let env = [("GIT_INDEX_FILE", index_path.as_str())];
    let expected = git(path, &["rev-parse", &format!("{snapshot}^{{tree}}")])?;
    let head = git(path, &["rev-parse", "HEAD^{tree}"])?;
    let staged = git(path, &["write-tree"])?;
    git_env(path, &["read-tree", "HEAD"], &env)?;
    git_env(
        path,
        &["add", "--all", "--", ".", ":(exclude).factory-inputs"],
        &env,
    )?;
    let tree = git_env(path, &["write-tree"], &env)?;
    ensure!(
        tree == expected && (staged == expected || staged == head),
        "Direct worktree changed after the confirmed preview"
    );
    Ok(())
}

pub(crate) fn recovery_candidate(journal: &Journal, position: usize) -> Result<Option<CommandId>> {
    journal.publication_recovery_candidate(position)
}

pub(crate) fn review_snapshot_candidate(
    journal: &Journal,
    position: usize,
) -> Result<Option<CommandId>> {
    journal.review_snapshot_candidate(position)
}

pub(crate) fn recover_review_snapshot(
    journal: &Journal,
    id: CommandId,
    grant_id: RequestId,
    args: &Args,
) -> Result<factory_protocol::ReportRecoveredReviewSnapshot> {
    workspace::with_snapshot_git_budget(|| {
        recover_review_snapshot_in_budget(journal, id, grant_id, args)
    })
}

pub(super) fn recover_review_snapshot_in_budget(
    journal: &Journal,
    id: CommandId,
    grant_id: RequestId,
    args: &Args,
) -> Result<factory_protocol::ReportRecoveredReviewSnapshot> {
    let record = journal
        .record(id)?
        .context("Missing implementation record")?;
    ensure!(
        record.reported
            && !record.recovery_required
            && !record.command.requires_target_git()
            && is_implementer(&record.command)
            && record
                .command
                .agent_spec
                .as_ref()
                .is_some_and(|s| !s.read_only),
        "Not a recoverable review snapshot"
    );
    let Some(CommandOutput::Agent { agent }) = &record.result else {
        anyhow::bail!("Missing implementation result");
    };
    ensure!(
        agent.phase == AgentPhase::Succeeded && publication_was_blocked(&agent.summary),
        "Implementation did not finish with a snapshot failure"
    );
    let report = agent
        .summary
        .split_once("\n\nAgentenergebnis:\n")
        .map_or(agent.summary.as_str(), |(_, report)| report);
    prepare_for_review(journal, &record, args, report)?
        .context("Missing review snapshot destination")?;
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
    journal: &Journal,
    id: CommandId,
    grant_id: RequestId,
) -> Result<Option<factory_protocol::ReportRecoveredPublication>> {
    use sha2::{Digest, Sha256};
    let Some(record) = journal.record(id)? else {
        return Ok(None);
    };
    if factory_protocol::directs::is_chat(&record.command) {
        return Ok(None);
    }
    let Some(spec) = record.command.workspace_spec.as_ref() else {
        return Ok(None);
    };
    let Some(setup) = spec.setup.as_ref() else {
        return Ok(None);
    };
    if !record.reported
        || record.recovery_required
        || record.command.requires_target_git()
        || is_implementer(&record.command)
        || record
            .command
            .agent_spec
            .as_ref()
            .is_some_and(|s| s.defer_publication)
        || !setup.repository_path.is_empty()
        || !Path::new(&setup.repository_source).is_absolute()
        || !matches!(&record.result, Some(CommandOutput::Agent { agent })
            if agent.phase == AgentPhase::Succeeded && publication_was_blocked(&agent.summary)
                && !agent.summary.starts_with(PUBLICATION_CONFLICT_PREFIX))
    {
        return Ok(None);
    }
    let Some(mut plan) = load(journal, id)? else {
        return Ok(None);
    };
    let Some(snapshot) = plan.snapshot.clone() else {
        return Ok(None);
    };
    ensure!(
        plan.stream == record.command.stream_id
            && plan.epoch == record.command.ownership_epoch
            && plan.branch == spec.base_branch
            && fs::canonicalize(&setup.repository_source)? == plan.target,
        "Recovery publication binding changed"
    );
    let reference = format!("refs/yoloforge/publications/{id}");
    // Only finish a candidate that reached the durable publication ref.
    // Never read or snapshot today's execution worktree during recovery.
    if git(
        &plan.repository,
        &["for-each-ref", "--format=%(objectname)", &reference],
    )? != plan.commit
        || git(
            &plan.repository,
            &[
                "for-each-ref",
                "--format=%(objectname)",
                &format!("refs/yoloforge/publication-snapshots/{id}"),
            ],
        )? != snapshot
    {
        return Ok(None);
    }
    git(
        &plan.repository,
        &["merge-base", "--is-ancestor", &snapshot, &plan.commit],
    )?;
    let branch = format!("refs/heads/{}", plan.branch);
    let mut head = git(&plan.target, &["rev-parse", "--verify", &branch])?;
    if git(
        &plan.target,
        &["merge-base", "--is-ancestor", &plan.commit, &head],
    )
    .is_err()
    {
        if plan.published || head != plan.parent {
            return Ok(None);
        }
        target_at(&plan.target, &plan.branch, &plan.parent)?;
        safe_checkout_filters(&plan.target)?;
        let state = git(
            &plan.target,
            &[
                "status",
                "--porcelain",
                "-z",
                "--untracked-files=normal",
                "--ignored=matching",
            ],
        )?;
        // Editing a conflicting hunk need not change porcelain status at all.
        // Include both layers so the pinned publication can be retried after
        // the overlap becomes compatible, without asking for another merge.
        let staged = git(
            &plan.target,
            &[
                "diff",
                "--cached",
                "--binary",
                "--no-ext-diff",
                "--no-textconv",
                "--",
            ],
        )?;
        let unstaged = git(
            &plan.target,
            &["diff", "--binary", "--no-ext-diff", "--no-textconv", "--"],
        )?;
        let mut digest = Sha256::new();
        for layer in [&state, &staged, &unstaged] {
            digest.update(layer.len().to_le_bytes());
            digest.update(layer.as_bytes());
        }
        let fingerprint = format!("{head}:{:x}", digest.finalize());
        if plan.recovery_failed_at.as_deref() == Some(&fingerprint) {
            return Ok(None);
        }
        if let Err(error) = promote_reviewed_checkout(
            journal,
            id,
            &mut plan,
            &reference,
            false,
            is_approved_publication(&record.command) || reviewed_merger(&record.command),
        ) {
            plan.recovery_failed_at = Some(fingerprint);
            save(journal, id, &plan)?;
            return Err(error);
        }
        plan.published = true;
        save(journal, id, &plan)?;
        head = git(&plan.target, &["rev-parse", "--verify", &branch])?;
    }
    git(
        &plan.target,
        &["merge-base", "--is-ancestor", &plan.commit, &head],
    )?;
    Ok(Some(factory_protocol::ReportRecoveredPublication {
        request_id: RequestId::new(),
        grant_id,
        ownership_epoch: plan.epoch,
        base_branch: plan.branch,
        snapshot_commit: snapshot,
        target_commit: head,
    }))
}

/// Sync also has to confirm no-op results. Unlike published_commit (used for
/// tag/push execution), this proof must not require a tree change.
pub(crate) fn publication_sync_source(j: &Journal, id: CommandId) -> Result<(PathBuf, String)> {
    let plan = load(j, id)?.context("Bestätigter Veröffentlichungsplan fehlt")?;
    ensure!(plan.published, "Ergebnis wurde noch nicht übernommen");
    ensure!(
        git(&plan.repository, &["cat-file", "-t", &plan.commit])? == "commit",
        "Veröffentlichter Commit fehlt im Runner-Repository"
    );
    Ok((plan.repository, plan.commit))
}

pub(crate) fn published_commit(j: &Journal, id: CommandId) -> Result<String> {
    let plan: Plan = load(j, id)?.context("Bestätigter Veröffentlichungsplan fehlt")?;
    ensure!(plan.published, "Ergebnis wurde nicht übernommen");
    ensure!(
        git(
            &plan.target,
            &["rev-parse", &format!("{}^{{tree}}", plan.commit)]
        )? != git(
            &plan.target,
            &["rev-parse", &format!("{}^{{tree}}", plan.parent)]
        )?,
        "Übernahme enthält keine Änderungen; kein Tag oder Push ausgelöst"
    );
    Ok(plan.commit)
}

/// The Merger publishes from a detached worktree, not from the stream's
/// original workspace. Export the confirmed commit rather than that old HEAD.
pub(crate) fn managed_export_commit(
    j: &Journal,
    command: &RunnerCommand,
    repository: &Path,
) -> Result<Option<String>> {
    let Some(plan) = j.latest_published_for_stream(command.stream_id, command.ownership_epoch)?
    else {
        return Ok(None);
    };
    let base = &command
        .workspace_spec
        .as_ref()
        .context("Workspace specification missing")?
        .base_branch;
    ensure!(
        plan.branch == *base && workspace::common_dir(&plan.repository)? == repository,
        "Managed publication does not match the checkpoint repository"
    );
    git(
        repository,
        &[
            "merge-base",
            "--is-ancestor",
            &plan.commit,
            &format!("refs/heads/{base}"),
        ],
    )
    .context("Published result is no longer on the managed base branch")?;
    Ok(Some(plan.commit))
}

pub(crate) fn verify_integrated_snapshot(
    record: &Record,
    snapshot: &str,
) -> Result<(String, String)> {
    ensure!(
        matches!(snapshot.len(), 40 | 64) && snapshot.bytes().all(|b| b.is_ascii_hexdigit()),
        "Expected a full Git commit ID"
    );
    let spec = record
        .command
        .workspace_spec
        .as_ref()
        .context("Workspace specification missing")?;
    let setup = spec
        .setup
        .as_ref()
        .filter(|s| s.repository_path.is_empty())
        .context("No direct project checkout configured")?;
    let target = Path::new(&setup.repository_source);
    ensure!(target.is_absolute(), "No local project checkout configured");
    let source = format!("refs/yoloforge/consolidation/{}", record.command.stream_id);
    ensure!(
        git(
            target,
            &["rev-parse", "--verify", &format!("{source}^{{commit}}")]
        )? == snapshot,
        "Snapshot does not match the archived source for this stream"
    );
    let branch = format!("refs/heads/{}", spec.base_branch);
    let commit = git(
        target,
        &["rev-parse", "--verify", &format!("{branch}^{{commit}}")],
    )?;
    git(target, &["merge-base", "--is-ancestor", snapshot, &commit])
        .context("Archived snapshot is not integrated into the configured target branch")?;
    Ok((spec.base_branch.clone(), commit))
}
