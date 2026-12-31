use super::*;

pub(super) fn previous_implementation(
    j: &Journal,
    record: &Record,
    managed: bool,
) -> Result<Option<String>> {
    let Some((plan, command)) = j.previous_published(
        record.command.stream_id,
        record.command.ownership_epoch,
        managed,
    )?
    else {
        return Ok(None);
    };
    if reviewed_merger(&command.command) {
        return Ok(Some(plan.commit));
    }
    Ok(Some(plan.snapshot.unwrap_or(plan.commit)))
}

pub(super) fn source_plan(j: &Journal, record: &Record, source: CommandId) -> Result<Plan> {
    let execution = j
        .record(source)?
        .context("Original implementation record unavailable")?;
    ensure!(
        !session_stopped_without_result(&execution.result),
        "Interrupted implementation must resume before integration"
    );
    let plan: Plan =
        load(j, source)?.context("Original publication snapshot unavailable on this runner")?;
    ensure!(
        !plan.published
            && plan.stream == record.command.stream_id
            && plan.epoch == record.command.ownership_epoch,
        "Merger source no longer belongs to this execution"
    );
    Ok(plan)
}

pub(super) fn prepare_merger(j: &Journal, record: &Record, source: CommandId) -> Result<()> {
    let mut plan = source_plan(j, record, source)?;
    let snapshot = plan
        .snapshot
        .as_deref()
        .context("Original publication snapshot missing")?;
    let snapshot_ref = format!("refs/yoloforge/publication-snapshots/{source}");
    ensure!(
        git(&plan.repository, &["rev-parse", &snapshot_ref])? == snapshot,
        "Original publication snapshot changed"
    );
    let target_ref = merger_target_ref(record, source);
    let pinned = git(
        &plan.repository,
        &["for-each-ref", "--format=%(objectname)", &target_ref],
    )?;
    if per_attempt_merger(record) && !pinned.is_empty() {
        return Ok(());
    }
    let managed = record
        .command
        .workspace_spec
        .as_ref()
        .and_then(|s| s.setup.as_ref())
        .is_some_and(|s| managed_repository(&s.repository_source));
    let current = if let Some(base) = reviewed_integration_base(&record.command) {
        ensure!(
            git(&plan.repository, &["cat-file", "-t", base])? == "commit",
            "Pinned Factory base unavailable"
        );
        base.to_owned()
    } else if managed {
        git(
            &plan.repository,
            &["rev-parse", &format!("refs/heads/{}", plan.branch)],
        )?
    } else {
        let current = if per_attempt_merger(record) {
            git(
                &plan.target,
                &[
                    "rev-parse",
                    "--verify",
                    &format!("refs/heads/{}", plan.branch),
                ],
            )?
        } else {
            let head = git(&plan.target, &["rev-parse", "HEAD"])?;
            target_at(&plan.target, &plan.branch, &head)?;
            head
        };
        git(
            &plan.repository,
            &[
                "fetch",
                "--refmap=",
                "--no-tags",
                "--no-write-fetch-head",
                &git_path(&plan.target)?,
                &current,
            ],
        )?;
        current
    };
    if !per_attempt_merger(record) {
        match &plan.merger_target {
            Some(pinned) => ensure!(
                pinned == &current,
                "Target branch changed after Merger was prepared"
            ),
            None => {
                plan.merger_target = Some(current.clone());
                save(j, source, &plan)?;
            }
        }
    }
    if pinned.is_empty() {
        git(
            &plan.repository,
            &[
                "update-ref",
                &target_ref,
                &current,
                &"0".repeat(current.len()),
            ],
        )?;
    } else {
        ensure!(
            pinned == current,
            "Target branch changed after Merger was prepared"
        );
    }
    Ok(())
}

pub(crate) fn reviewed_repository(j: &Journal, record: &Record) -> Result<PathBuf> {
    let source = merger_parent(record)?.context("Missing reviewed source")?;
    Ok(source_plan(j, record, source)?.repository)
}

pub(crate) fn execution_workspace(
    j: &Journal,
    r: &Record,
    args: &Args,
    prepare: bool,
) -> Result<Workspace> {
    if factory_protocol::project_sync::is_checkout_repair(&r.command) {
        return crate::checkout_repair::workspace(
            &r.command,
            args.workspace_root
                .as_deref()
                .context("Workspace root missing")?,
        );
    }
    if factory_protocol::directs::is_chat(&r.command) {
        return workspace::chat_workspace(
            j,
            &r.command,
            args.workspace_root
                .as_deref()
                .context("Workspace root missing")?,
        );
    }
    if let Some(spec) = r
        .command
        .workspace_spec
        .as_ref()
        .filter(|s| s.branch == factory_protocol::releases::AGENT_WORKSPACE)
    {
        return crate::releases::agent_workspace(spec);
    }
    let root = args
        .workspace_root
        .as_deref()
        .context("Workspace root missing")?;
    let Some(source) = merger_parent(r)? else {
        return workspace::existing(j, &r.command, args.repositories.as_deref(), root);
    };
    let plan = source_plan(j, r, source)?;
    if prepare {
        prepare_merger(j, r, source)?;
    }
    let existing =
        workspace::existing_for_snapshot(j, &r.command, args.repositories.as_deref(), root)?;
    let path = Path::new(&existing.path);
    let common = |directory: &Path| -> Result<PathBuf> {
        Ok(fs::canonicalize(git(
            directory,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?)?)
    };
    ensure!(
        common(path)? == common(&plan.repository)?
            && fs::canonicalize(git(path, &["rev-parse", "--show-toplevel"])?)? == path,
        "Merger workspace identity changed"
    );
    Ok(Workspace {
        path: git_path(&path)?.into_owned(),
        branch: r
            .command
            .workspace_spec
            .as_ref()
            .context("Workspace specification missing")?
            .branch
            .clone(),
        base_commit: plan
            .snapshot
            .context("Original publication snapshot missing")?,
    })
}

pub(super) fn verify_merger(j: &Journal, record: &Record, args: &Args) -> Result<()> {
    let Some(source) = merger_parent(record)? else {
        return Ok(());
    };
    prepare_merger(j, record, source)?;
    let workspace = execution_workspace(j, record, args, false)?;
    let path = Path::new(&workspace.path);
    ensure!(
        git(path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty(),
        "{MERGER_UNCOMMITTED_RESULT}"
    );
    for reference in [
        format!("refs/yoloforge/publication-snapshots/{source}"),
        merger_target_ref(record, source),
    ] {
        git(path, &["merge-base", "--is-ancestor", &reference, "HEAD"])
            .context("Merger resolution must contain both original results")?;
    }
    Ok(())
}

pub(super) fn check_merger_target(
    j: &Journal,
    r: &Record,
    current: &str,
    published: Option<&str>,
) -> Result<()> {
    if let Some(source) = merger_parent(r)? {
        let pinned = merger_pin(j, r, source)?;
        ensure!(current == pinned || published == Some(current),
            "Target branch advanced after Merger preparation; resolution retained without publication");
    }
    Ok(())
}

pub(super) fn target_at(target: &Path, branch: &str, parent: &str) -> Result<()> {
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

pub(super) fn protect_local_edits(target: &Path, parent: &str, commit: &str) -> Result<()> {
    // NUL separators preserve whitespace and newlines in Git paths. Disable
    // rename detection so both ends of a rename are protected.
    let changed = git(
        target,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            parent,
            commit,
            "--",
        ],
    )?;
    let changed: Vec<_> = changed
        .split_terminator('\0')
        .map(str::to_lowercase)
        .collect();
    for args in [
        &["diff", "--no-renames", "--name-only", "-z", "--"][..],
        &[
            "diff",
            "--cached",
            "--no-renames",
            "--name-only",
            "-z",
            "--",
        ],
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
