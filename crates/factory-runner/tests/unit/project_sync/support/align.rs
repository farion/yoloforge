#[cfg(test)]
fn align(path: &Path, cache: &Path, branch: &str, oid: &str, replaced: Option<&str>) -> Result<()> {
    let reference = format!("refs/heads/{branch}");
    let before = tip(path, &reference)
        .context("Zielbranch fehlt; Branch im Projektordner anlegen und erneut synchronisieren")?;
    if before != oid {
        fetch(path, cache, oid)?;
    }
    let forward =
        before == oid || git(path, &["merge-base", "--is-ancestor", &before, oid]).is_ok();
    ensure!(forward || replaced == Some(before.as_str()),
        "Zielbranch {branch} weicht vom gemeinsamen Projektstand ab. Git-Konflikte auflösen und den Merge committen; Factory synchronisiert danach automatisch erneut");
    // A bare legacy/cache repository may have main checked out in a linked
    // worktree. Updating just its ref would leave that checkout's index stale.
    let worktrees = git(path, &["worktree", "list", "--porcelain", "-z"])?;
    let mut worktree = None;
    let mut checkout = None;
    for field in worktrees.split('\0') {
        if let Some(raw) = field.strip_prefix("worktree ") {
            worktree = Some(PathBuf::from(raw));
        }
        if field.strip_prefix("branch ") == Some(reference.as_str()) {
            checkout = worktree.clone();
        }
    }
    if let Some(path) = checkout.as_deref() {
        if before == oid {
            return verify_synced_checkout(path, branch, oid);
        }
        crate::publication::safe_checkout_filters(path)?;
        crate::publication::unchanged_target(path, branch, &before)
            .context("Lokale Änderungen zuerst sichern oder committen; danach wird automatisch erneut synchronisiert")?;
        if forward {
            git(
                path,
                &[
                    "-c",
                    "merge.autoStash=false",
                    "-c",
                    "submodule.recurse=false",
                    "merge",
                    "--ff-only",
                    "--no-overwrite-ignore",
                    oid,
                ],
            )?;
        } else {
            git(
                path,
                &[
                    "update-ref",
                    &format!("refs/yoloforge/sync-backups/{before}"),
                    &before,
                ],
            )?;
            crate::publication::unchanged_target(path, branch, &before)?;
            ensure!(
                git(
                    path,
                    &["ls-files", "--others", "--ignored", "--exclude-standard"]
                )?
                .is_empty(),
                "Ignorierte Dateien vorhanden; lokalen Branch manuell angleichen"
            );
            git(path, &["read-tree", "-m", "-u", &before, oid])?;
            git(
                path,
                &[
                    "update-ref",
                    "-m",
                    "Factory: gewählten Projektstand übernehmen",
                    &reference,
                    oid,
                    &before,
                ],
            )?;
        }
        return verify_synced_checkout(path, branch, oid);
    }
    if before == oid {
        return Ok(());
    }
    // Do not switch a user's active feature branch. Its main ref can be
    // advanced safely only when no worktree currently has it checked out.
    if !forward {
        git(
            path,
            &[
                "update-ref",
                &format!("refs/yoloforge/sync-backups/{before}"),
                &before,
            ],
        )?;
    }
    git(
        path,
        &[
            "update-ref",
            "-m",
            "Factory project sync",
            &reference,
            oid,
            &before,
        ],
    )?;
    ensure!(
        tip(path, &reference).as_deref() == Some(oid),
        "Zielbranch wurde während des Sync erneut geändert; automatische Wiederholung folgt"
    );
    Ok(())
}
