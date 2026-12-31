#[cfg(test)]
fn align_selected(path: &Path, cache: &Path, branch: &str, head: &str) -> Result<()> {
    let reference = format!("refs/heads/{branch}");
    let before = tip(path, &reference).context("Lokaler Basisbranch fehlt")?;
    fetch(path, cache, head)?;
    git(
        path,
        &[
            "update-ref",
            &format!("refs/yoloforge/sync-backups/{before}"),
            &before,
        ],
    )?;
    let worktrees = git(path, &["worktree", "list", "--porcelain", "-z"])?;
    let mut worktree = None;
    for field in worktrees.split('\0') {
        if let Some(raw) = field.strip_prefix("worktree ") {
            worktree = Some(PathBuf::from(raw));
        }
        if field.strip_prefix("branch ") == Some(reference.as_str()) {
            let checkout = worktree.context("Worktree des Basisbranches fehlt")?;
            // This also backs up staged/unstaged edits when HEAD already matches.
            checkout::update(&checkout, branch, &before, head)?;
            return verify_synced_checkout(&checkout, branch, head);
        }
    }
    // Preserve a user's active feature branch; only replace the shared-base ref.
    git(path, &["update-ref", &reference, head, &before])?;
    Ok(())
}
