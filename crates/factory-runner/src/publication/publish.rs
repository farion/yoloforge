use super::*;

pub(crate) fn integration_candidate(
    j: &Journal,
    r: &Record,
    args: &Args,
) -> Result<IntegrationCandidate> {
    if let Some(base) = project_merger_base(&r.command) {
        let expected = execution_workspace(j, r, args, false)?;
        let path = Path::new(&expected.path);
        ensure!(
            git(path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty(),
            "{MERGER_UNCOMMITTED_RESULT}"
        );
        git(path, &["merge-base", "--is-ancestor", base, "HEAD"])?;
        return Ok(IntegrationCandidate {
            repository: workspace::common_dir(path)?,
            oid: git(path, &["rev-parse", "HEAD"])?,
            resolution_base: None,
        });
    }
    if let Some((_, base, source)) = personal_merger(&r.command) {
        let expected = execution_workspace(j, r, args, false)?;
        let path = Path::new(&expected.path);
        ensure!(
            git(path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty(),
            "{MERGER_UNCOMMITTED_RESULT}"
        );
        for parent in [base, source] {
            git(path, &["merge-base", "--is-ancestor", parent, "HEAD"])?;
        }
        return Ok(IntegrationCandidate {
            repository: workspace::common_dir(path)?,
            oid: git(path, &["rev-parse", "HEAD"])?,
            resolution_base: Some(base.to_owned()),
        });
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
        return Ok(IntegrationCandidate {
            repository: plan.repository,
            oid,
            resolution_base: Some(base),
        });
    };
    let snapshot = plan.snapshot.context("Missing reviewed snapshot")?;
    let source = direct_merge_source(&r.command).context("Missing reviewed source")?;
    let reference = format!("refs/yoloforge/publication-snapshots/{source}");
    ensure!(
        git(&plan.repository, &["rev-parse", &reference])? == snapshot,
        "Reviewed snapshot changed"
    );
    Ok(IntegrationCandidate {
        repository: plan.repository,
        oid: snapshot,
        resolution_base: base,
    })
}

pub(crate) fn publish_approved(j: &Journal, r: &Record, args: &Args) -> Result<()> {
    let source = direct_merge_source(&r.command).context("Invalid publication source")?;
    let plan = source_plan(j, r, source)?;
    let snapshot = plan
        .snapshot
        .as_ref()
        .context("Missing reviewed snapshot")?;
    let reference = format!("refs/yoloforge/publication-snapshots/{source}");
    ensure!(
        git(&plan.repository, &["rev-parse", &reference])? == *snapshot,
        "Reviewed snapshot changed"
    );
    let managed = r
        .command
        .workspace_spec
        .as_ref()
        .and_then(|s| s.setup.as_ref())
        .is_some_and(|setup| managed_repository(&setup.repository_source));
    let destination = if managed {
        &plan.repository
    } else {
        &plan.target
    };
    let branch = format!("refs/heads/{}", plan.branch);
    if git(
        destination,
        &["merge-base", "--is-ancestor", snapshot, &branch],
    )
    .is_ok()
        && git(
            &plan.repository,
            &["merge-base", "--is-ancestor", snapshot, &branch],
        )
        .is_ok()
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

pub(super) fn snapshot_workspace(
    j: &Journal,
    r: &Record,
    args: &Args,
    prepare_only: bool,
) -> Result<Workspace> {
    let workspace = if prepare_only && is_implementer(&r.command) {
        let root = args
            .workspace_root
            .as_deref()
            .context("Workspace root missing")?;
        workspace::existing_for_snapshot(j, &r.command, args.repositories.as_deref(), root)
    } else {
        execution_workspace(j, r, args, false)
    };
    workspace.context("Ausführungs-Worktree konnte nicht geprüft werden")
}

pub(super) fn publish_or_prepare(
    j: &Journal,
    r: &Record,
    args: &Args,
    summary: &str,
    prepare_only: bool,
) -> Result<Option<PathBuf>> {
    ensure!(
        !factory_protocol::directs::is_chat(&r.command),
        "Chats have no automatic Git review, snapshot or publication"
    );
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
    let target = if prepare_only {
        source.to_path_buf()
    } else {
        let target = fs::canonicalize(source).context("Projektordner fehlt")?;
        ensure!(
            fs::canonicalize(git(&target, &["rev-parse", "--show-toplevel"])?)? == target,
            "Projektordner ist kein eigenstaendiges Repository"
        );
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
        ensure!(
            !is_approved_publication(&r.command),
            "Missing reviewed publication plan"
        );
        let workspace = snapshot_workspace(j, r, args, prepare_only)?;
        let base = crate::checkpoint::publication_base(
            &repository,
            root,
            spec.checkpoint.as_ref(),
            workspace.base_commit,
        )?;
        let current = if prepare_only {
            base.clone()
        } else if reviewed {
            git(
                &target,
                &[
                    "rev-parse",
                    "--verify",
                    &format!("refs/heads/{}", spec.base_branch),
                ],
            )?
        } else {
            git(&target, &["rev-parse", "HEAD"])?
        };
        check_merger_target(j, r, &current, None)?;
        let parent = if merger_parent(r)?.is_some() {
            current.clone()
        } else {
            previous_implementation(j, r, false)?.unwrap_or(base)
        };
        if !prepare_only && !reviewed {
            target_at(&target, &spec.base_branch, &current)?;
        }
        if spec.target_git.is_some() {
            unchanged_target(&target, &spec.base_branch, &current)?;
        }
        let work = Path::new(&workspace.path);
        ensure!(
            git(work, &["ls-files", "--unmerged"])?.is_empty(),
            "Arbeitsbereich enthaelt ungeloeste Konflikte"
        );
        let temp = tempfile::tempdir_in(root)?;
        let index = temp.path().join("index");
        let index = git_path(&index)?;
        let env = [("GIT_INDEX_FILE", index.as_ref())];
        crate::input_files::stage_snapshot(work, &env)?;
        ensure!(
            !git_env(work, &["ls-files", "--stage"], &env)?
                .lines()
                .any(|line| line.starts_with("160000 ")),
            "Verschachtelte Repositories/Submodule werden nicht automatisch uebernommen"
        );
        let tree = git_env(work, &["write-tree"], &env)
            .context("Snapshot-Baum konnte nicht gespeichert werden")?;
        if spec.target_git.is_some() {
            ensure!(
                tree != git(work, &["rev-parse", &format!("{parent}^{{tree}}")])?,
                "Arbeitsbereich enthält keine Änderungen für die angeforderte Übernahme"
            );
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
        let requested_message = spec
            .target_git
            .as_ref()
            .and_then(|plan| plan.commit_message.clone());
        let message =
            if let Some(message) = requested_message.or_else(|| summary_commit_message(summary)) {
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
        let commit = if prepare_only || reviewed {
            managed_commit(work, &commit_args)
        } else {
            commit_tree(&target, work, &commit_args)
        }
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
        let current = if reviewed {
            git(
                &target,
                &[
                    "rev-parse",
                    "--verify",
                    &format!("refs/heads/{}", plan.branch),
                ],
            )?
        } else {
            git(&target, &["rev-parse", "HEAD"])?
        };
        check_merger_target(j, r, &current, Some(&plan.commit))?;
        if current != plan.parent && current != plan.commit {
            ensure!(
                plan.commit == *snapshot,
                "Projektstand nach gepinnter Zusammenfuehrung geaendert; Ergebnis erhalten"
            );
            if !reviewed {
                target_at(&target, &plan.branch, &current)?;
            }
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
                "commit-tree",
                tree,
                "-p",
                &current,
                "-p",
                snapshot,
                "-m",
                &message,
            ];
            let commit = if reviewed {
                managed_commit(&repository, &args)
            } else {
                commit_tree(&target, &repository, &args)
            }?;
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
    promote_reviewed_checkout(
        j,
        r.command.id,
        &mut plan,
        &reference,
        spec.target_git.is_some(),
        reviewed,
    )?;
    plan.published = true;
    save(j, r.command.id, &plan)?;
    Ok(Some(target))
}
