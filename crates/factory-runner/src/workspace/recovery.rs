use super::*;
use std::io::{Seek, Write};

/// Called only after matching the journal, worktree, repository and branch.
pub(super) fn resume_checkout(plan: &Plan) -> Result<()> {
    let path = &plan.path;
    let head = git(path, &["rev-parse", "HEAD"])?;
    if head != plan.commit {
        git(path, &["merge-base", "--is-ancestor", &plan.commit, &head])
            .context("Workspace branch no longer descends from the planned commit")?;
    }

    // Git installs the initial index atomically after writing the checkout.
    // Once installed, even missing files can be intentional local deletions.
    let index = PathBuf::from(git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )?);
    if index.try_exists()? {
        ensure!(
            fs::symlink_metadata(&index)?.is_file(),
            "Invalid workspace index"
        );
        git_bulk(path, &["ls-files", "--unmerged", "-z"])?;
        return Ok(());
    }

    // Build the missing initial index separately so another interruption
    // leaves the same recoverable state. Never force a checkout over edits.
    let dir = tempfile::tempdir_in(index.parent().context("Missing Git index directory")?)?;
    let pending = dir.path().join("index");
    let name = git_path(&pending)?;
    let env = [("GIT_INDEX_FILE", name.as_ref())];
    git_env(path, &["read-tree", &head], &env)?;
    let timeout = Duration::from_secs(15 * 60);
    let (_, missing) = git_bytes_with_input(
        path,
        &["ls-files", "--deleted", "-z"],
        &env,
        timeout,
        false,
        Stdio::null(),
        None,
    )?;
    if !missing.is_empty() {
        let mut input = tempfile::tempfile()?;
        input.write_all(&missing)?;
        input.rewind()?;
        git_status_with_input(
            path,
            &["checkout-index", "-z", "--stdin"],
            &env,
            timeout,
            false,
            input.into(),
        )?;
    }
    ensure!(
        git(path, &["rev-parse", "HEAD"])? == head,
        "Workspace HEAD changed during checkout"
    );
    tempfile::TempPath::try_from_path(pending)?.persist_noclobber(index)?;
    Ok(())
}
