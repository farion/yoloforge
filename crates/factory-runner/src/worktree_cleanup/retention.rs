use super::*;
use crate::input_files::ROOT;

// A changed LFS asset is safe to retire only if Git can restore its exact
// bytes from the private snapshot index. Never write into the live checkout.
pub(super) fn verify_lfs(
    path: &Path,
    temp: &Path,
    env: &[(&str, &str)],
    files: &[String],
) -> Result<()> {
    let restored = temp.join("restored");
    for file in files {
        let prefix = format!("--prefix={}/", git_path(&restored)?);
        git_env(path, &["checkout-index", &prefix, "--", file], env)?;
        let copy = restored.join(file);
        let hashes = git_bulk(
            path,
            &["hash-object", "--no-filters", "--", file, &git_path(&copy)?],
        )?;
        let mut lines = hashes.lines();
        let original = lines.next().context("Missing original asset hash")?;
        ensure!(
            lines.next() == Some(original) && lines.next().is_none(),
            "Git LFS konnte die Datei nicht bytegleich wiederherstellen: {file}"
        );
        fs::remove_file(copy)?;
    }
    Ok(())
}

// Historical retention folders contain only the ignored portion of mixed
// source trees. Never follow links or touch other files (especially inputs).
pub(crate) fn cleanup_previous_outputs(root: &Path) -> Result<()> {
    if !root.try_exists()? {
        return Ok(());
    }
    let root = root.canonicalize()?;
    let base = root.join(".retained");
    if !base.is_dir() || base.canonicalize()? != base {
        return Ok(());
    }
    for dir in directories(&base)? {
        let Some((owner, suffix)) = dir
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit_once('-'))
        else {
            continue;
        };
        if suffix.len() != 6
            || !suffix.bytes().all(|b| b.is_ascii_alphanumeric())
            || !owner.starts_with('i')
            || !owner[1..].bytes().all(|b| b.is_ascii_hexdigit())
            || owner.len() < 9
            || dir.canonicalize()? != dir
        {
            continue;
        }
        let id = root.join(".ids").join(&owner[1..]);
        let Ok(key) = fs::read_to_string(id) else {
            continue;
        };
        if identity(&format!("factory/{key}")).is_none() {
            continue;
        }
        let sources = dir.join("sources");
        let mut outputs = vec![dir.join(".moebel")];
        if sources.try_exists()? && sources.canonicalize()? == sources {
            for model in directories(&sources)? {
                if model.canonicalize()? == model {
                    outputs.push(model.join("build"));
                }
            }
        }
        if outputs.iter().any(|output| output.is_dir())
            && !directories(&crate::paths::group(&root, ".project-sync"))?
                .into_iter()
                .any(|repo| {
                    repo.join("HEAD").is_file()
                        && repo.canonicalize().is_ok_and(|canonical| canonical == repo)
                        && git(
                            &repo,
                            &["show", &format!("refs/heads/factory/{key}:.gitignore")],
                        )
                        .is_ok_and(|rules| super::asset_outputs(&rules))
                })
        {
            continue;
        }
        for output in outputs {
            if output.is_dir() && output.canonicalize()? == output {
                fs::remove_dir_all(&output)?;
            }
            if let Some(model) = output
                .parent()
                .filter(|parent| parent.starts_with(&sources))
            {
                remove_empty(model)?;
            }
        }
        remove_empty(&sources)?;
        remove_empty(&dir)?;
    }
    Ok(())
}

fn remove_empty(path: &Path) -> Result<()> {
    if path.is_dir() && path.canonicalize()? == path && fs::read_dir(path)?.next().is_none() {
        fs::remove_dir(path)?;
    }
    Ok(())
}

pub(super) fn remove_scratch(path: &Path) -> Result<()> {
    let scratch = super::scratch_path(path)?;
    if scratch.try_exists()? {
        ensure!(
            scratch.canonicalize()? == scratch,
            "Invalid Intent temporary directory"
        );
        fs::remove_dir_all(&scratch).with_context(|| {
            format!(
                "Cannot remove Intent temporary files: {}",
                scratch.display()
            )
        })?;
    }
    Ok(())
}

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
