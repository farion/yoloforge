//! A local draft is never a reason to stop project sync. Try Git's preserving
//! fast-forward first; if that cannot update the checkout, retain the exact
//! local files and index before replacing the checkout with the shared base.
use crate::workspace::{git, git_env, git_input, git_path};
use anyhow::{ensure, Context, Result};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
struct Backup<'a> {
    branch: &'a str,
    before: &'a str,
    incoming: &'a str,
    /// Missing entries record local deletions. The original index is retained
    /// separately, including conflict stages and staged/unstaged distinctions.
    paths: Vec<PathBuf>,
}

fn copy_entry(source: &Path, target: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        let link = fs::read_link(source)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(link, target)?;
        #[cfg(windows)]
        if source.is_dir() {
            std::os::windows::fs::symlink_dir(link, target)?;
        } else {
            std::os::windows::fs::symlink_file(link, target)?;
        }
    } else if metadata.is_dir() {
        fs::create_dir_all(target)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_entry(&entry.path(), &target.join(entry.file_name()))?;
        }
        fs::set_permissions(target, metadata.permissions())?;
        factory_platform::sync_dir(target)?;
    } else {
        ensure!(
            metadata.is_file(),
            "Lokale Spezialdatei konnte nicht gesichert werden: {}",
            source.display()
        );
        // FlushFileBuffers requires a writable handle on Windows. Flush before
        // restoring permissions so read-only drafts can be backed up as well.
        let mut output = fs::File::create(target)?;
        std::io::copy(&mut fs::File::open(source)?, &mut output)?;
        output.sync_all()?;
        fs::set_permissions(target, metadata.permissions())?;
    }
    Ok(())
}

fn checked_path(raw: &str) -> Result<PathBuf> {
    let path = PathBuf::from(raw);
    ensure!(
        !path.as_os_str().is_empty()
            && path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
        "Ungültiger Git-Pfad für lokale Sicherung"
    );
    Ok(path)
}

fn sync_tree(path: &Path) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_tree(&entry.path())?;
        }
    }
    factory_platform::sync_dir(path)?;
    Ok(())
}

fn same_entry(left: &Path, right: &Path) -> Result<bool> {
    let a = fs::symlink_metadata(left);
    let b = fs::symlink_metadata(right);
    match (a, b) {
        (Err(a), Err(b))
            if a.kind() == std::io::ErrorKind::NotFound
                && b.kind() == std::io::ErrorKind::NotFound =>
        {
            Ok(true)
        }
        (Ok(a), Ok(b)) if a.file_type() == b.file_type() && a.permissions() == b.permissions() => {
            if a.file_type().is_symlink() {
                Ok(fs::read_link(left)? == fs::read_link(right)?)
            } else if a.is_dir() {
                let names = |path| -> Result<BTreeSet<_>> {
                    Ok(fs::read_dir(path)?
                        .map(|e| e.map(|e| e.file_name()))
                        .collect::<std::io::Result<_>>()?)
                };
                let entries = names(left)?;
                if entries != names(right)? {
                    return Ok(false);
                }
                for name in entries {
                    if !same_entry(&left.join(&name), &right.join(&name))? {
                        return Ok(false);
                    }
                }
                Ok(true)
            } else {
                use std::io::Read;
                let mut a = fs::File::open(left)?;
                let mut b = fs::File::open(right)?;
                let (mut aa, mut bb) = ([0; 65536], [0; 65536]);
                loop {
                    let n = a.read(&mut aa)?;
                    b.read_exact(&mut bb[..n])?;
                    if aa[..n] != bb[..n] {
                        return Ok(false);
                    }
                    if n == 0 {
                        return Ok(b.read(&mut bb[..1])? == 0);
                    }
                }
            }
        }
        _ => Ok(false),
    }
}

fn backup_paths(path: &Path, before: &str, incoming: &str) -> Result<Vec<PathBuf>> {
    let mut paths = BTreeSet::new();
    // Both comparisons matter: a staged change can cancel an unstaged change
    // in the HEAD diff, while the two layers still need preserving.
    for args in [
        vec!["diff", "--no-renames", "--name-only", "-z", before, "--"],
        vec!["diff", "--no-renames", "--name-only", "-z", "--"],
        vec![
            "diff",
            "--cached",
            "--no-renames",
            "--name-only",
            "-z",
            "--",
        ],
    ] {
        for raw in git(path, &args)?.split_terminator('\0') {
            paths.insert(checked_path(raw)?);
        }
    }
    // A forced checkout can remove obstructing untracked *and ignored* paths.
    // Save those too, but do not copy unrelated build trees or node_modules.
    let changed = git(
        path,
        &[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            before,
            incoming,
            "--",
        ],
    )?;
    for raw in changed.split_terminator('\0') {
        let incoming_path = checked_path(raw)?;
        let spec = format!(":(literal){raw}");
        for raw in git(
            path,
            &["ls-files", "--others", "--directory", "-z", "--", &spec],
        )?
        .split_terminator('\0')
        {
            paths.insert(checked_path(raw.trim_end_matches('/'))?);
        }
        // An untracked file/symlink can obstruct an incoming directory.
        for ancestor in incoming_path
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            if fs::symlink_metadata(path.join(ancestor)).is_ok_and(|m| !m.is_dir()) {
                paths.insert(ancestor.to_owned());
            }
        }
    }
    // If a directory is already backed up, its descendants need not be copied
    // a second time (and may no longer be reachable through a local symlink).
    let mut normalized = BTreeSet::new();
    for relative in paths {
        let obstruction = relative
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
            .filter(|p| fs::symlink_metadata(path.join(p)).is_ok_and(|m| !m.is_dir()))
            .last()
            .map(Path::to_owned);
        normalized.insert(obstruction.unwrap_or(relative));
    }
    let mut selected: Vec<PathBuf> = Vec::new();
    for path in normalized {
        if !selected.iter().any(|parent| path.starts_with(parent)) {
            selected.push(path);
        }
    }
    Ok(selected)
}

pub(crate) fn update(path: &Path, branch: &str, before: &str, incoming: &str) -> Result<PathBuf> {
    update_inner(path, branch, before, incoming, |_| Ok(()))
        .context("Automatischer Checkout-Abgleich fehlgeschlagen. Speicherplatz, Schreibrechte und laufende Git-Operationen prüfen; der Abgleich wird automatisch wiederholt")
}

fn update_inner(
    path: &Path,
    branch: &str,
    before: &str,
    incoming: &str,
    before_update: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    crate::publication::safe_checkout_filters(path)?;
    let reference = format!("refs/heads/{branch}");
    let verify =
        || -> Result<()> {
            ensure!(git(path, &["symbolic-ref", "HEAD"])? == reference
            && git(path, &["rev-parse", "HEAD"])? == before,
            "Projektbranch wurde während des Abgleichs geändert; automatische Wiederholung folgt");
            Ok(())
        };
    verify()?;
    let git_dir = PathBuf::from(git(path, &["rev-parse", "--absolute-git-dir"])?);
    let private = git_dir.join("yoloforge");
    factory_platform::private_dir(&private)?;
    let root = private.join("sync-backups");
    factory_platform::private_dir(&root)?;
    let directory = tempfile::Builder::new()
        .prefix("draft-")
        .tempdir_in(&root)?;
    let backup = directory.path();
    let files = backup.join("files");
    fs::create_dir(&files)?;
    let paths = backup_paths(path, before, incoming)?;
    for relative in &paths {
        let source = path.join(relative);
        match fs::symlink_metadata(&source) {
            Ok(_) => {
                let target = files.join(relative);
                fs::create_dir_all(target.parent().context("Sicherungspfad fehlt")?)?;
                copy_entry(&source, &target)?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    // Preserve the actual index, not just a tree: this also handles an ongoing
    // local merge with unmerged entries, which `git stash` refuses to save.
    let index = git_dir.join("index");
    if index.exists() {
        copy_entry(&index, &backup.join("index"))?;
    }
    let state = backup.join("git-state");
    fs::create_dir(&state)?;
    for name in [
        "MERGE_HEAD",
        "MERGE_MSG",
        "MERGE_MODE",
        "AUTO_MERGE",
        "ORIG_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "REBASE_HEAD",
        "rebase-merge",
        "rebase-apply",
        "sequencer",
    ] {
        let source = git_dir.join(name);
        if fs::symlink_metadata(&source).is_ok() {
            copy_entry(&source, &state.join(name))?;
        }
    }
    let common = PathBuf::from(git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?);
    for entry in fs::read_dir(&common)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with("sharedindex.")
        {
            copy_entry(&entry.path(), &backup.join(entry.file_name()))?;
        }
    }
    let manifest = backup.join("backup.json");
    let manifest_file = fs::File::create(&manifest)?;
    serde_json::to_writer_pretty(
        &manifest_file,
        &Backup {
            branch,
            before,
            incoming,
            paths: paths.clone(),
        },
    )?;
    manifest_file.sync_all()?;
    sync_tree(backup)?;
    // Pin the original commit too, so garbage collection cannot invalidate the
    // saved index's base. No shared stash stack or user branch is repurposed.
    let name = backup
        .file_name()
        .context("Sicherungsname fehlt")?
        .to_str()
        .context("Ungültiger Sicherungsname")?;
    // Index-only blobs are otherwise not reachable from a commit and can be
    // pruned by GC. Keep every stage, including unresolved merge stages.
    let preview = backup.join("preview-index");
    if index.exists() {
        fs::copy(&index, &preview)?;
    }
    let preview_path = git_path(&preview)?;
    let tree = match git_env(
        path,
        &["write-tree"],
        &[("GIT_INDEX_FILE", preview_path.as_ref())],
    ) {
        Ok(tree) => tree,
        Err(_) => {
            let mut objects = BTreeSet::new();
            // Only changed paths need additional pins: all other objects are
            // reachable through `before`. Do not enumerate a large full index
            // through the bounded diagnostic-output helper.
            for raw in git(
                path,
                &[
                    "diff",
                    "--cached",
                    "--no-renames",
                    "--name-only",
                    "-z",
                    before,
                    "--",
                ],
            )?
            .split_terminator('\0')
            {
                for entry in git(
                    path,
                    &[
                        "--literal-pathspecs",
                        "ls-files",
                        "--stage",
                        "-z",
                        "--",
                        raw,
                    ],
                )?
                .split_terminator('\0')
                {
                    let fields: Vec<_> = entry
                        .split_once('\t')
                        .context("Ungültiger Git-Indexeintrag")?
                        .0
                        .split(' ')
                        .collect();
                    if fields[0] != "160000" {
                        objects.insert(fields[1].to_owned());
                    }
                }
            }
            let entries: String = objects
                .iter()
                .map(|oid| format!("100644 blob {oid}\t{oid}\n"))
                .collect();
            git_input(path, &["mktree"], entries.as_bytes())?
        }
    };
    let saved = git_env(
        path,
        &[
            "commit-tree",
            &tree,
            "-p",
            before,
            "-m",
            "Factory: local sync draft backup",
        ],
        &[
            ("GIT_AUTHOR_NAME", "YoloForge"),
            ("GIT_AUTHOR_EMAIL", "factory@yoloforge.invalid"),
            ("GIT_COMMITTER_NAME", "YoloForge"),
            ("GIT_COMMITTER_EMAIL", "factory@yoloforge.invalid"),
        ],
    )?;
    git(
        path,
        &[
            "update-ref",
            &format!("refs/yoloforge/sync-backups/{name}"),
            &saved,
        ],
    )?;
    let backup = directory.keep();
    factory_platform::sync_dir(&root)?;
    before_update(&backup)?;
    verify()?;
    ensure!(
        backup_paths(path, before, incoming)? == paths
            && same_entry(&index, &backup.join("index"))?,
        "Lokale Arbeit wurde während der Sicherung geändert; automatische Wiederholung folgt"
    );
    for relative in paths {
        ensure!(
            same_entry(&path.join(&relative), &backup.join("files").join(&relative))?,
            "Lokale Datei wurde während der Sicherung geändert; automatische Wiederholung folgt"
        );
    }
    // This is intentionally a forced *local checkout* update, only after the
    // recoverable backup has been persisted. Local edits are not publications
    // and must neither enter shared main nor prevent its synchronization.
    git(
        path,
        &["-c", "submodule.recurse=false", "reset", "--hard", incoming],
    )
    .with_context(|| {
        format!(
            "Projektabgleich fehlgeschlagen; lokale Arbeit ist unter {} gesichert",
            backup.display()
        )
    })?;
    eprintln!(
        "Projektstand synchronisiert; überlappende lokale Arbeit gesichert: {}",
        backup.display()
    );
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_copy_flushes_files_and_preserves_readonly_permissions() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        let target = tmp.path().join("backup");
        fs::create_dir(&source).unwrap();
        let file = source.join("draft");
        fs::write(&file, "private draft\n").unwrap();
        let original = fs::metadata(&file).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&file, readonly).unwrap();
        let result = copy_entry(&source, &target);
        // Restore permissions even on failure so Windows can clean up fixtures.
        fs::set_permissions(&file, original.clone()).unwrap();
        result.unwrap();
        let copied = target.join("draft");
        let permissions = fs::metadata(&copied).unwrap().permissions();
        fs::set_permissions(&copied, original).unwrap();
        assert!(permissions.readonly());
        assert_eq!(fs::read_to_string(&copied).unwrap(), "private draft\n");
    }

    #[test]
    fn interrupted_backup_and_concurrent_edits_keep_the_draft_and_retry_safely() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path();
        git(path, &["init", "-b", "main"]).unwrap();
        git(
            path,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--allow-empty",
                "-m",
                "base",
            ],
        )
        .unwrap();
        let before = git(path, &["rev-parse", "HEAD"]).unwrap();
        fs::write(path.join("file"), "incoming\n").unwrap();
        git(path, &["add", "file"]).unwrap();
        git(
            path,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-m",
                "incoming",
            ],
        )
        .unwrap();
        let incoming = git(path, &["rev-parse", "HEAD"]).unwrap();
        git(path, &["reset", "--hard", &before]).unwrap();
        fs::write(path.join("file"), "private\n").unwrap();
        let mut saved = PathBuf::new();
        let interrupted = update_inner(path, "main", &before, &incoming, |backup| {
            saved = backup.to_owned();
            anyhow::bail!("simulate termination after durable backup")
        });
        assert!(
            interrupted
                .as_ref()
                .unwrap_err()
                .to_string()
                .contains("simulate termination"),
            "{interrupted:?}"
        );
        assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), before);
        assert_eq!(fs::read_to_string(path.join("file")).unwrap(), "private\n");
        assert_eq!(
            fs::read_to_string(saved.join("files/file")).unwrap(),
            "private\n"
        );
        let raced = update_inner(path, "main", &before, &incoming, |_| {
            fs::write(path.join("file"), "newer private edit\n")?;
            Ok(())
        });
        assert!(raced.is_err());
        assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), before);
        assert_eq!(
            fs::read_to_string(path.join("file")).unwrap(),
            "newer private edit\n"
        );
        let saved = update(path, "main", &before, &incoming).unwrap();
        assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), incoming);
        assert_eq!(fs::read_to_string(path.join("file")).unwrap(), "incoming\n");
        assert_eq!(
            fs::read_to_string(saved.join("files/file")).unwrap(),
            "newer private edit\n"
        );
    }
}
