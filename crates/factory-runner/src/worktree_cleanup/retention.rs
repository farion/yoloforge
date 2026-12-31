use super::*;
use crate::input_files::ROOT;

// Keep private data outside both the checkout and Git. A fresh destination
// per pass prevents retries from overwriting earlier moves.
fn private_dir(path: &Path) -> Result<tempfile::TempDir> {
    let parent = path.parent().context("Missing Intent workspace parent")?;
    let base = parent.join(".retained");
    fs::create_dir_all(&base)?;
    ensure!(
        base.canonicalize()? == base,
        "Invalid retention directory: {}",
        base.display()
    );
    let prefix = format!(
        "{}-",
        path.file_name().unwrap_or_default().to_string_lossy()
    );
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.prefix(&prefix).tempdir_in(base)?)
}

fn destination(path: &Path) -> Result<PathBuf> {
    Ok(private_dir(path)?.keep())
}

fn move_private(path: &Path, dest: &Path, relative: &Path) -> Result<()> {
    ensure!(
        relative
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
            && !relative.as_os_str().is_empty(),
        "Invalid private file path"
    );
    let source = path.join(relative);
    let parent = source.parent().context("Missing private file parent")?;
    ensure!(
        parent.canonicalize()? == parent,
        "Private file parent replaced: {}",
        parent.display()
    );
    let target = dest.join(relative);
    let target_parent = target.parent().context("Missing retention parent")?;
    fs::create_dir_all(target_parent)?;
    ensure!(
        target_parent.canonicalize()? == target_parent
            && fs::symlink_metadata(&target)
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
        "Invalid retention target: {}",
        target.display()
    );
    fs::rename(&source, &target)
        .with_context(|| format!("{} nach {} verschieben", source.display(), target.display()))
}

fn ignored_files(path: &Path) -> Result<String> {
    git_bulk(
        path,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "-z",
        ],
    )
}

pub(super) fn ignored(path: &Path) -> Result<()> {
    // Keep entire ignored trees together (including database sidecars).
    // Git may report both a directory and its children, or a mixed tree.
    let entries = ignored_directories(path)?;
    if entries.is_empty() {
        return Ok(());
    }
    let dest = destination(path)?;
    for raw in entries
        .split_terminator('\0')
        .filter(|raw| raw.ends_with('/'))
    {
        let relative = Path::new(raw.trim_end_matches('/'));
        let source = path.join(relative);
        if !source.is_dir() || !exclusively_ignored(path, raw)? {
            continue;
        }
        move_private(path, &dest, relative)?;
    }
    // Only individual files and the ignored parts of mixed trees remain.
    let files = ignored_files(path)?;
    if files.is_empty() {
        return Ok(());
    }
    for name in files.split_terminator('\0') {
        move_private(path, &dest, Path::new(name))?;
    }
    Ok(())
}

pub(super) fn verify(path: &Path) -> Result<()> {
    ensure!(
        ignored_files(path)?.is_empty(),
        "Neue ignorierte Dateien während der Intent-Bereinigung: {}",
        path.display()
    );
    if path.join(ROOT).try_exists()? {
        ensure!(
            git(
                path,
                &[
                    "status",
                    "--porcelain",
                    "-z",
                    "--untracked-files=all",
                    "--",
                    ROOT
                ]
            )?
            .is_empty(),
            "Neue Anhänge während der Intent-Bereinigung: {}",
            path.display()
        );
    }
    Ok(())
}

pub(super) fn inputs(path: &Path, tracked: bool) -> Result<()> {
    if !tracked && crate::input_files::cleanup_terminal_workspace(path).is_ok() {
        return Ok(());
    }
    if tracked {
        let changed = git(
            path,
            &[
                "status",
                "--porcelain",
                "-z",
                "--ignored",
                "--untracked-files=all",
                "--",
                ROOT,
            ],
        )?;
        if changed.is_empty() {
            return Ok(());
        }
        // The index can contain a third version, distinct from HEAD and disk.
        let staged = git(
            path,
            &[
                "diff",
                "--cached",
                "--name-only",
                "--no-renames",
                "--diff-filter=ACMT",
                "-z",
                "HEAD",
                "--",
                ROOT,
            ],
        )?;
        if !staged.is_empty() {
            let dir = private_dir(path)?;
            let tree = git(path, &["write-tree"])?;
            let target = dir.path().with_file_name(format!(
                "{}-index-{tree}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            let prefix = format!("--prefix={}/index/", git_path(dir.path())?);
            crate::workspace::git_input(
                path,
                &["checkout-index", "-z", "--stdin", &prefix],
                staged.as_bytes(),
            )?;
            if target.try_exists()? {
                ensure!(
                    target.canonicalize()? == target,
                    "Invalid retained index path"
                );
                git_bulk(
                    path,
                    &[
                        "diff",
                        "--no-index",
                        "--quiet",
                        "--",
                        &git_path(&target)?,
                        &git_path(dir.path())?,
                    ],
                )?;
            } else {
                fs::rename(dir.path(), &target)?;
            }
        }
    }
    match fs::symlink_metadata(path.join(ROOT)) {
        Ok(_) => move_private(path, &destination(path)?, Path::new(ROOT)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn without_inputs(path: &Path, root: &Path, tree: &str) -> Result<String> {
    let directory = tempfile::tempdir_in(root)?;
    let index = directory.path().join("index");
    let index = git_path(&index)?;
    let env = [("GIT_INDEX_FILE", index.as_ref())];
    git_env(path, &["read-tree", tree], &env)?;
    git_env(
        path,
        &[
            "rm",
            "--cached",
            "-r",
            "--force",
            "--ignore-unmatch",
            "--",
            ROOT,
        ],
        &env,
    )?;
    git_env(path, &["write-tree"], &env)
}
