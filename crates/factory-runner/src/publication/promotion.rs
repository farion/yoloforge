use super::*;

pub(super) fn promote_reviewed_checkout(
    j: &Journal,
    id: CommandId,
    plan: &mut Plan,
    reference: &str,
    explicit_git: bool,
    reviewed: bool,
) -> Result<()> {
    let _sync_lock = factory_platform::checkout::lock(
        plan.target.to_str().context("Checkout path is not UTF-8")?,
    )?;
    #[cfg(unix)]
    if cfg!(test) && reviewed && !explicit_git && plan.checkout_preview.is_some() {
        let index = PathBuf::from(git(
            &plan.target,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
        )?);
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
    promote_local(
        &pinned.target,
        &pinned.repository,
        &pinned,
        reference,
        explicit_git,
        reviewed,
        |layers| {
            if plan.checkout_preview.as_ref() != Some(layers) {
                plan.checkout_preview = Some(layers.clone());
                save(j, id, plan)?;
            }
            Ok(())
        },
    )
}

/// Complete a publication whose working files are already installed. Never
/// reconstruct the files in this case, even if the index still needs updating.
pub(super) fn finish_applied_checkout(plan: &Plan, layers: &LocalLayers) -> Result<bool> {
    use std::io::Write;
    let target = &plan.target;
    if target_at(target, &plan.branch, &plan.parent).is_err() {
        return Ok(false);
    }
    let (index, work, _) = tracked_checkout_layers(target, &plan.parent)?;
    let boundary = layers.boundary(&plan.parent, &plan.commit, &plan.parent, &index, &work);
    if !matches!(
        boundary,
        CheckoutBoundary::WorkApplied | CheckoutBoundary::IndexApplied
    ) {
        return Ok(false);
    }
    let install_index = boundary == CheckoutBoundary::WorkApplied;
    let prepared = install_index
        .then(|| layers.prepare_indexes(target))
        .transpose()?;
    let index_path = PathBuf::from(git(
        target,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )?);
    let lock = index_path.with_file_name("index.lock");
    let (mut guard, mut file) = lock_checkout_index(&lock)?;
    let copied = tempfile::NamedTempFile::new()?;
    fs::copy(&index_path, copied.path())?;
    let copied_path = git_path(copied.path())?;
    let env = [("GIT_INDEX_FILE", copied_path.as_ref())];
    let saved = git_env(
        target,
        &["stash", "create", "Factory checkout recovery verification"],
        &env,
    )?;
    ensure!(
        !saved.is_empty()
            && git(target, &["rev-parse", &format!("{saved}^1")])? == plan.parent
            && git(target, &["rev-parse", &format!("{saved}^2^{{tree}}")])? == index
            && git(target, &["rev-parse", &format!("{saved}^{{tree}}")])? == layers.unstaged,
        "Lokale Änderungen haben sich seit der Wiederaufnahmeprüfung geändert."
    );
    target_at(target, &plan.branch, &plan.parent)?;
    git(
        target,
        &["merge-base", "--is-ancestor", &plan.parent, &plan.commit],
    )?;
    if let Some(prepared) = prepared {
        file.write_all(&fs::read(prepared.path().join("staged"))?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&lock, &index_path)?;
        guard.path = None;
    }
    git(
        target,
        &[
            "update-ref",
            &format!("refs/heads/{}", plan.branch),
            &plan.commit,
            &plan.parent,
        ],
    )?;
    Ok(true)
}

impl Drop for CheckoutIndexLock {
    fn drop(&mut self) {
        if let Some(lock) = self.path.take() {
            let _ = fs::remove_file(lock);
        }
        #[cfg(unix)]
        if let Some(proof) = self.proof.take() {
            let _ = fs::remove_file(proof);
        }
    }
}

#[cfg(unix)]
pub(super) fn checkout_lock_proof(path: &Path) -> PathBuf {
    path.with_file_name("yoloforge-checkout-index.lock")
}

#[cfg(unix)]
pub(super) fn matches_checkout_lock(path: &Path, file: &fs::File) -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path)
        .ok()
        .zip(file.metadata().ok())
        .is_some_and(|(path, file)| {
            path.is_file() && path.ino() == file.ino() && path.dev() == file.dev()
        })
}

#[cfg(unix)]
pub(super) fn recover_checkout_lock(path: &Path) -> Result<()> {
    let proof = checkout_lock_proof(path);
    let file = match fs::OpenOptions::new().read(true).write(true).open(&proof) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    fs2::FileExt::try_lock_exclusive(&file)
        .context("Ein Factory-Checkout-Update läuft bereits.")?;
    if matches_checkout_lock(&proof, &file) {
        if matches_checkout_lock(path, &file) {
            fs::remove_file(path)?;
        }
        fs::remove_file(&proof)?;
    }
    Ok(())
}

pub(super) fn lock_checkout_index(path: &Path) -> Result<(CheckoutIndexLock, fs::File)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let proof = checkout_lock_proof(path);
        let lease = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&proof)?;
        fs2::FileExt::try_lock_exclusive(&lease)?;
        ensure!(
            matches_checkout_lock(&proof, &lease),
            "Factory-Indexsperre wurde zwischenzeitlich ersetzt."
        );
        let mut guard = CheckoutIndexLock {
            path: None,
            proof: Some(proof.clone()),
            _lease: lease,
        };
        fs::hard_link(&proof, path)
            .context("Der lokale Git-Index ist gesperrt; Factory versucht es erneut.")?;
        guard.path = Some(path.to_path_buf());
        let file = guard._lease.try_clone()?;
        Ok((guard, file))
    }
    #[cfg(not(unix))]
    {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .context("Der lokale Git-Index ist gesperrt; Factory versucht es erneut.")?;
        Ok((
            CheckoutIndexLock {
                path: Some(path.to_path_buf()),
            },
            file,
        ))
    }
}

pub(super) fn promote_local(
    target: &Path,
    repository: &Path,
    plan: &Plan,
    reference: &str,
    explicit_git: bool,
    reviewed: bool,
    mut record_preview: impl FnMut(&LocalLayers) -> Result<()>,
) -> Result<()> {
    let base = format!("refs/heads/{}", plan.branch);
    let target_head = git(
        target,
        &["rev-parse", if reviewed { &base } else { "HEAD" }],
    )?;
    let target_checked_out =
        git(target, &["symbolic-ref", "-q", "HEAD"]).ok().as_deref() == Some(&base);
    if reviewed && !target_checked_out {
        if target_head != plan.commit {
            ensure!(
                target_head == plan.parent,
                "Target branch advanced during reviewed publication"
            );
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
                                let reviewed_tree = git(
                                    target,
                                    &["rev-parse", &format!("{}^{{tree}}", plan.commit)],
                                )?;
                                let staged_diff =
                                    git(target, &["diff", "--cached", "--name-only", "-z", "--"])?;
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
                    if autostash {
                        "merge.autoStash=true"
                    } else {
                        "merge.autoStash=false"
                    },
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
    git(
        &target,
        &["merge-base", "--is-ancestor", &plan.commit, &base],
    )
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
