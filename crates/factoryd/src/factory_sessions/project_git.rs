//! The Factory's one persistent working directory belongs to its own Git
//! repository. Native linked-worktree metadata keeps HEAD and index private.
use anyhow::{ensure, Context, Result};
use std::path::Path;

pub(super) fn configure(
    repo: &Path,
    git: &mut impl FnMut(&Path, &[&str]) -> Result<String>,
) -> Result<()> {
    for (key, value) in [
        ("user.name", "YoloForge"),
        ("user.email", "factory@yoloforge.invalid"),
        ("core.hooksPath", "/dev/null"),
    ] {
        git(repo, &["config", "--local", key, value])?;
    }
    Ok(())
}

pub(super) fn ensure_shared(
    repo: &Path,
    directory: &Path,
    branch: &str,
    git: &mut impl FnMut(&Path, &[&str]) -> Result<String>,
) -> Result<()> {
    let dot = directory.join(".git");
    if dot.is_dir() {
        adopt(repo, directory, branch, git)?;
    }
    let common =
        |path: &Path, run: &mut dyn FnMut(&Path, &[&str]) -> Result<String>| -> Result<_> {
            let path = run(
                path,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )?;
            Ok(std::fs::canonicalize(path)?)
        };
    ensure!(
        dot.is_file() && common(directory, git)? == common(repo, git)?,
        "Merger working directory is not attached to the Factory repository"
    );
    Ok(())
}

// One-time migration of the Factory-created legacy clone. Git creates only
// administrative metadata; it never materializes a second tree of files.
fn adopt(
    repo: &Path,
    directory: &Path,
    branch: &str,
    git: &mut impl FnMut(&Path, &[&str]) -> Result<String>,
) -> Result<()> {
    let dot = directory.join(".git");
    let target = directory.to_str().context("Git path encoding")?;
    let canonical = repo.canonicalize()?;
    ensure!(
        branch.starts_with("factory/")
            && !dot.is_symlink()
            && Path::new(&git(directory, &["remote", "get-url", "origin"])?).canonicalize()?
                == canonical
            && git(directory, &["symbolic-ref", "--short", "HEAD"])? == branch,
        "Refusing to replace unrelated Git metadata"
    );
    ensure!(
        git(
            directory,
            &["status", "--porcelain=v1", "--untracked-files=all"]
        )?
        .is_empty()
            && ![
                "MERGE_HEAD",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
                "rebase-merge",
                "rebase-apply",
                "index.lock",
                "worktrees"
            ]
            .iter()
            .any(|name| dot.join(name).exists()),
        "Legacy Factory working directory has unfinished Git work"
    );
    let head = git(directory, &["rev-parse", "HEAD"])?;
    let full = format!("refs/heads/{branch}");
    let refs = git(directory, &["for-each-ref", "--format=%(refname)"])?;
    ensure!(
        refs.lines()
            .all(|r| r == full || r.starts_with("refs/factory/inputs/")),
        "Legacy Factory repository has additional refs; preserve them before migration"
    );
    // Git reads a verbatim Windows path as a remote host.
    let destination = factory_platform::git_path(&canonical)?;
    // Preserve all named objects through a single native, fast-forward-only
    // push. An interrupted migration can repeat it without moving any files.
    let mut args = vec!["push", "--atomic", "--", destination.as_ref(), &full];
    if refs.lines().any(|r| r.starts_with("refs/factory/inputs/")) {
        args.push("refs/factory/inputs/*:refs/factory/inputs/*");
    }
    git(directory, &args)?;
    ensure!(
        git(repo, &["rev-parse", &full])? == head,
        "Factory branch changed during migration"
    );
    configure(repo, git)?;
    let parent = directory.parent().context("Merger parent missing")?;
    let stage = tempfile::Builder::new()
        .prefix(".link-")
        .tempdir_in(parent)?;
    let link = stage.path().join("metadata");
    let path = link.to_str().context("Git path encoding")?;
    git(
        repo,
        &["worktree", "add", "--no-checkout", "--", path, branch],
    )?;
    let legacy = parent.join(format!(
        ".legacy-{}",
        directory
            .file_name()
            .context("Merger path missing")?
            .to_string_lossy()
    ));
    let result = (|| -> Result<()> {
        git(&link, &["read-tree", "HEAD"])?;
        factory_platform::rename_noreplace(&dot, &legacy)?;
        let install = (|| -> Result<()> {
            factory_platform::rename_noreplace(&link.join(".git"), &dot)?;
            git(repo, &["worktree", "repair", "--", target])?;
            ensure!(
                git(directory, &["rev-parse", "HEAD"])? == head
                    && git(
                        directory,
                        &["status", "--porcelain=v1", "--untracked-files=all"]
                    )?
                    .is_empty(),
                "Working directory changed during Git migration"
            );
            factory_platform::sync_dir(directory)?;
            Ok(())
        })();
        if install.is_err() {
            if dot.is_file() {
                factory_platform::rename_noreplace(&dot, &link.join(".git"))?;
            }
            factory_platform::rename_noreplace(&legacy, &dot)?;
        }
        install
    })();
    if result.is_err() {
        if dot.is_dir() {
            let _ = git(repo, &["worktree", "remove", "--force", "--", path]);
        }
        return result;
    }
    std::fs::remove_dir_all(legacy)?;
    Ok(())
}
