use super::*;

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

pub(super) fn summary_commit_message(summary: &str) -> Option<String> {
    let summary: String = summary
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(12_000)
        .collect();
    let heading = summary.lines().find_map(|line| {
        let line = line
            .trim()
            .trim_start_matches(['#', '-', '*', '>'])
            .trim()
            .trim_end_matches('*')
            .trim_end();
        (!line.is_empty()).then_some(line)
    });
    heading.map(|heading| {
        if summary.trim() == heading && heading.chars().count() <= 72 {
            heading.into()
        } else {
            let mut subject: String = heading.chars().take(72).collect();
            if heading.chars().count() > 72 {
                subject = format!(
                    "{}…",
                    subject.chars().take(71).collect::<String>().trim_end()
                );
            }
            format!("{}\n\n{}", subject.trim_end(), summary.trim())
        }
    })
}

pub(super) fn managed_commit(repository: &Path, args: &[&str]) -> Result<String> {
    git_env(
        repository,
        args,
        &[
            ("GIT_AUTHOR_NAME", "YoloForge"),
            ("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid"),
            ("GIT_COMMITTER_NAME", "YoloForge"),
            ("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid"),
        ],
    )
}

pub(super) fn publish_managed(
    j: &Journal,
    r: &Record,
    args: &Args,
    summary: &str,
    prepare_only: bool,
) -> Result<Option<PathBuf>> {
    let spec = r
        .command
        .workspace_spec
        .as_ref()
        .context("Workspace specification missing")?;
    let root = args
        .workspace_root
        .as_deref()
        .context("Workspace root missing")?;
    let previous = load(j, r.command.id)?;
    let repository = if let Some(plan) = &previous {
        plan.repository.clone()
    } else {
        let workspace = execution_workspace(j, r, args, false)?;
        workspace::common_dir(Path::new(&workspace.path))?
    };
    let approved = is_approved_publication(&r.command);
    let (work, base_commit) = if approved {
        let plan = previous
            .as_ref()
            .context("Missing reviewed publication plan")?;
        let snapshot = plan
            .snapshot
            .as_ref()
            .context("Missing reviewed snapshot")?;
        (
            plan.target.clone(),
            git(&repository, &["rev-parse", &format!("{snapshot}^1")])?,
        )
    } else {
        let workspace = execution_workspace(j, r, args, false)?;
        let base = crate::checkpoint::publication_base(
            &repository,
            root,
            spec.checkpoint.as_ref(),
            workspace.base_commit,
        )?;
        (PathBuf::from(workspace.path), base)
    };
    let mut plan: Plan = if let Some(plan) = previous {
        ensure!(
            plan.target == work && plan.repository == repository && plan.branch == spec.base_branch,
            "Managed publication binding changed"
        );
        if plan.published {
            return Ok(Some(work));
        }
        plan
    } else {
        ensure!(
            git(&work, &["ls-files", "--unmerged"])?.is_empty(),
            "Arbeitsbereich enthaelt ungeloeste Konflikte"
        );
        let temp = tempfile::tempdir_in(root)?;
        let index = temp.path().join("index");
        let index = git_path(&index)?;
        let env = [("GIT_INDEX_FILE", index.as_ref())];
        crate::input_files::stage_snapshot(&work, &env)?;
        ensure!(
            !git_env(&work, &["ls-files", "--stage"], &env)?
                .lines()
                .any(|line| line.starts_with("160000 ")),
            "Verschachtelte Repositories/Submodule werden nicht automatisch uebernommen"
        );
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
        let message =
            summary_commit_message(summary).unwrap_or_else(|| "Record task result".into());
        let message = intent_commit_message(&message, r.command.intent_key.as_deref());
        let snapshot = managed_commit(
            &repository,
            &["commit-tree", &tree, "-p", &snapshot_parent, "-m", &message],
        )?;
        let plan = Plan {
            snapshot: Some(snapshot.clone()),
            merger_target: None,
            recovery_failed_at: None,
            recovery_reported: false,
            checkout_preview: None,
            stream: r.command.stream_id,
            epoch: r.command.ownership_epoch,
            target: work.clone(),
            repository: repository.clone(),
            branch: spec.base_branch.clone(),
            parent,
            commit: snapshot,
            published: false,
        };
        save(j, r.command.id, &plan)?;
        plan
    };
    let snapshot = plan
        .snapshot
        .as_ref()
        .context("Managed snapshot missing")?
        .clone();
    let snapshot_ref = format!("refs/yoloforge/publication-snapshots/{}", r.command.id);
    let existing = git(
        &repository,
        &["for-each-ref", "--format=%(objectname)", &snapshot_ref],
    )?;
    if existing.is_empty() {
        git(
            &repository,
            &[
                "update-ref",
                &snapshot_ref,
                &snapshot,
                &"0".repeat(snapshot.len()),
            ],
        )?;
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
        ensure!(
            plan.commit == snapshot,
            "Managed base changed after result merge"
        );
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
        plan.commit = managed_commit(
            &repository,
            &[
                "commit-tree",
                tree,
                "-p",
                &plan.parent,
                "-p",
                &snapshot,
                "-m",
                &message,
            ],
        )?;
        save(j, r.command.id, &plan)?;
    }
    let publication_ref = format!("refs/yoloforge/publications/{}", r.command.id);
    let existing = git(
        &repository,
        &["for-each-ref", "--format=%(objectname)", &publication_ref],
    )?;
    if existing.is_empty() {
        git(
            &repository,
            &[
                "update-ref",
                &publication_ref,
                &plan.commit,
                &"0".repeat(plan.commit.len()),
            ],
        )?;
    } else {
        ensure!(existing == plan.commit, "Managed publication ref changed");
    }
    let current = git(&repository, &["rev-parse", &base_ref])?;
    if current != plan.commit {
        ensure!(
            current == plan.parent,
            "Managed project base changed during publication"
        );
        git(
            &repository,
            &["update-ref", &base_ref, &plan.commit, &current],
        )?;
    }
    plan.published = true;
    save(j, r.command.id, &plan)?;
    Ok(Some(work))
}

pub(crate) fn commit_tree(target: &Path, repository: &Path, args: &[&str]) -> Result<String> {
    fn identity(target: &Path, kind: &str) -> Result<(String, String)> {
        let ident = git(target, &["-c", "user.useConfigOnly=true", "var", kind]).context(
            "Git-Identität im Zielrepository fehlt; bitte user.name und user.email konfigurieren",
        )?;
        let (name, tail) = ident.rsplit_once(" <").context("Invalid Git identity")?;
        let (email, _) = tail.split_once("> ").context("Invalid Git identity")?;
        Ok((name.into(), email.into()))
    }
    let (author, author_email) = identity(target, "GIT_AUTHOR_IDENT")?;
    let (committer, committer_email) = identity(target, "GIT_COMMITTER_IDENT")?;
    git_env(
        repository,
        args,
        &[
            ("GIT_AUTHOR_NAME", &author),
            ("GIT_AUTHOR_EMAIL", &author_email),
            ("GIT_COMMITTER_NAME", &committer),
            ("GIT_COMMITTER_EMAIL", &committer_email),
        ],
    )
}
