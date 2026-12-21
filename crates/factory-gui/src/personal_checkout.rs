use anyhow::{ensure, Context, Result};
use factory_core::valid_git_oid;
use factory_protocol::project_sync::TargetPhase;
use std::{fs::File, path::{Path, PathBuf}, process::Command};

pub(crate) fn git(path: &Path, args: &[&str]) -> Result<String> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(k,_)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    let out = command.current_dir(path).env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null"])
        .args(args).output()?;
    ensure!(out.status.success(), "Git-Arbeitskopie konnte nicht geprüft werden: {}",
        String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}

pub(crate) fn checked_copy(path: &str, head: &str) -> Result<PathBuf> {
    ensure!(valid_git_oid(head), "Bestätigter Factory-Commit fehlt");
    let path = Path::new(path);
    ensure!(path.is_absolute(), "Ein absoluter Pfad ist erforderlich");
    let path = path.canonicalize()?;
    ensure!(Path::new(&git(&path, &["rev-parse", "--show-toplevel"])?).canonicalize()? == path,
        "Pfad ist nicht die Wurzel der Arbeitskopie");
    git(&path, &["merge-base", head, "HEAD"]).context("Factory-Stand zuerst in die Arbeitskopie holen")?;
    Ok(path)
}

/// Initialize only an empty directory. Existing files or another repository are
/// never replaced, reset, stashed, cleaned or force-checked-out.
pub(crate) fn prepare(path: &str, branch: &str) -> Result<()> {
    let path=Path::new(path);
    ensure!(path.is_absolute(),"Ein absoluter Pfad ist erforderlich");
    if !path.exists() {std::fs::create_dir_all(path)?;}
    if std::fs::read_dir(path)?.next().is_none() {
        git(path,&["init","-b",branch])?;
    }
    ensure!(Path::new(&git(path,&["rev-parse","--show-toplevel"])?).canonicalize()?==path.canonicalize()?,
        "Pfad ist nicht die Wurzel der Arbeitskopie");
    Ok(())
}

/// Explicit folder import may initialize a populated directory, but never
/// replaces Git metadata, switches branches, or overwrites working files.
pub(crate) fn prepare_import(path: &str, branch: &str) -> Result<()> {
    let root = Path::new(path);
    ensure!(root.is_absolute() && root.is_dir(), "Import requires an existing absolute directory");
    match std::fs::symlink_metadata(root.join(".git")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => { git(root, &["init", "-b", branch])?; }
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    ensure!(Path::new(&git(root, &["rev-parse", "--show-toplevel"])?).canonicalize()? == root.canonicalize()?,
        "Import path must be the repository root");
    Ok(())
}

/// Attach only a new Factory's empty root commit to the imported history.
/// The synthetic merge keeps the exact local tree, index, working files,
/// existing commits, branch name and remotes. Later passes are a no-op.
pub(crate) fn attach_import_base(path: &str, head: &str) -> Result<()> {
    ensure!(valid_git_oid(head), "Invalid Factory commit");
    let root = Path::new(path);
    let branch = update_branch(path)?;
    ensure!(branch.starts_with("refs/heads/"), "Import requires a local branch");
    let old = current(path)?;
    if old.as_deref().is_some_and(|old| git(root, &["merge-base", old, head]).is_ok()) {
        return Ok(());
    }
    ensure!(git(root, &["ls-tree", head])?.is_empty()
        && git(root, &["rev-list", "--parents", "-n", "1", head])?.split_whitespace().count() == 1,
        "Existing Factory content cannot be replaced by a folder import");
    let commit = if let Some(old) = &old {
        let tree = git(root, &["rev-parse", &format!("{old}^{{tree}}")])?;
        git(root, &["-c", "user.name=YoloForge", "-c", "user.email=desktop@yoloforge.invalid",
            "-c", "commit.gpgsign=false", "commit-tree", &tree, "-p", old, "-p", head,
            "-m", "Import local project into Factory"])?
    } else { head.to_owned() };
    git(root, &["update-ref", &branch, &commit, old.as_deref().unwrap_or(&"0".repeat(head.len()))])?;
    Ok(())
}

pub(crate) fn current(path: &str) -> Result<Option<String>> {
    let root=Path::new(path);
    ensure!(Path::new(&git(root,&["rev-parse","--show-toplevel"])?).canonicalize()?==root.canonicalize()?,
        "Pfad ist nicht die Wurzel der Arbeitskopie");
    Ok(git(root,&["rev-parse","--verify","HEAD"]).ok().filter(|oid|valid_git_oid(oid)))
}

pub(crate) struct CheckoutLock(File);

impl Drop for CheckoutLock {
    fn drop(&mut self) {
        // On Unix a concurrent fork can retain this open file description until
        // exec, even with close-on-exec. Release ownership before closing our fd.
        let _ = self.0.unlock();
    }
}

pub(crate) fn lock(path: &str) -> Result<CheckoutLock> {
    try_lock(path)?.context("Eine andere Aktion bearbeitet diese lokale Kopie")
}

/// A held lock is normal while another operation uses this checkout.
pub(crate) fn try_lock(path: &str) -> Result<Option<CheckoutLock>> {
    let root=Path::new(path);
    let raw=git(root,&["rev-parse","--git-path","factory-local-sync.lock"])?;
    let raw=Path::new(&raw);
    let path=if raw.is_absolute() {raw.to_path_buf()} else {root.join(raw)};
    let file=std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(CheckoutLock(file))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error).context("Git-Sperre konnte nicht gesetzt werden"),
    }
}

pub(crate) fn local_phase(path: &str, head: &str) -> Result<(Option<String>,TargetPhase)> {
    let current=current(path)?;
    let dirty=!git(Path::new(path),&["status","--porcelain","--untracked-files=normal"])?.is_empty();
    let phase=if dirty {TargetPhase::LocalChanges}
        else if current.as_deref()==Some(head) {TargetPhase::Current}
        else {TargetPhase::Waiting};
    Ok((current,phase))
}

pub(crate) fn contains(path: &str, head: &str) -> bool {
    valid_git_oid(head) && git(Path::new(path),&["cat-file","-t",head]).is_ok_and(|kind|kind=="commit")
}

pub(crate) fn import(path: &str, head: &str, bundle: &Path) -> Result<()> {
    ensure!(valid_git_oid(head),"Ungültiger Factory-Stand");
    let root=Path::new(path);
    current(path)?;
    git(root,&["-c","protocol.file.allow=always","fetch","--no-tags","--",
        bundle.to_str().context("Ungültiger Bundle-Pfad")?,
        &format!("refs/factory/commits/{head}:refs/factory/confirmed")])?;
    Ok(())
}

pub(crate) fn apply(path: &str, head: &str, bundle: &Path) -> Result<(Option<String>,TargetPhase)> {
    import(path,head,bundle)?;
    advance(path,head)
}

pub(crate) fn advance(path: &str, head: &str) -> Result<(Option<String>,TargetPhase)> {
    ensure!(valid_git_oid(head),"Ungültiger Factory-Stand");
    let root=Path::new(path);
    let old=current(path)?;
    if !git(root,&["status","--porcelain","--untracked-files=normal"])?.is_empty() {
        return Ok((old,TargetPhase::LocalChanges));
    }
    let branch=update_branch(path)?;
    if let Some(old)=&old {
        if old==head {return Ok((Some(old.clone()),TargetPhase::Current));}
        if git(root,&["merge-base","--is-ancestor",old,head]).is_err() {
            return Ok((Some(old.clone()),TargetPhase::LocalChanges));
        }
        git(root,&["merge","--ff-only","--no-edit","--no-overwrite-ignore",head])?;
    } else {
        ensure!(branch.starts_with("refs/heads/"),"Ungültiger lokaler Branch");
        // An unborn repository can still contain ignored files. Do not let an
        // initial checkout overwrite those either.
        if std::fs::read_dir(root)?.any(|entry|entry.map_or(true,|e|e.file_name()!=".git")) {
            return Ok((None,TargetPhase::LocalChanges));
        }
        git(root,&["read-tree","-m","-u",head])?;
        git(root,&["update-ref",&branch,head,&"0".repeat(head.len())])?;
    }
    let applied=current(path)?;
    ensure!(applied.as_deref()==Some(head),"Lokaler Stand wurde nicht bestätigt");
    Ok((applied,TargetPhase::Current))
}

fn update_branch(path: &str) -> Result<String> {
    let root=Path::new(path);
    // Ongoing Git operations and detached heads are not ours to finish.
    let branch=git(root,&["symbolic-ref","--quiet","HEAD"])
        .context("Arbeitskopie hat keinen ausgecheckten Branch")?;
    for operation in ["MERGE_HEAD","CHERRY_PICK_HEAD","REVERT_HEAD","rebase-merge","rebase-apply"] {
        let marker=git(root,&["rev-parse","--git-path",operation])?;
        let marker=Path::new(&marker);
        ensure!(!if marker.is_absolute() {marker.exists()} else {root.join(marker).exists()},
            "Lokalen Git-Vorgang zuerst abschließen");
    }
    Ok(branch)
}

/// Preserve local edits as a normal commit before Factory-side integration.
pub(crate) fn commit_all(path: &str, head: &str) -> Result<String> {
    let root=checked_copy(path,head)?;
    update_branch(path)?;
    if !git(&root,&["status","--porcelain","--untracked-files=normal"])?.is_empty() {
        git(&root,&["add","--all","--","."])?;
        git(&root,&["-c","user.name=YoloForge","-c","user.email=desktop@yoloforge.invalid",
            "commit","-m","Submit local changes to Factory"])?;
    }
    let oid=git(&root,&["rev-parse","HEAD"])?;
    ensure!(valid_git_oid(&oid),"Kein lokaler Commit vorhanden");
    Ok(oid)
}

/// A durable upload receipt, scoped to this Factory project and desktop.
pub(crate) fn submitted(path: &str, scope: &str) -> Result<Option<String>> {
    ensure!(scope.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'-' || b==b'/'),"Ungültiger Sync-Scope");
    Ok(git(Path::new(path),&["rev-parse","--verify",&format!("refs/factory/local-submitted/{scope}")]).ok())
}

pub(crate) fn acknowledge_submission(path: &str, scope: &str, oid: &str) -> Result<()> {
    submitted(path,scope)?;
    ensure!(valid_git_oid(oid),"Ungültiger lokaler Commit");
    git(Path::new(path),&["update-ref",&format!("refs/factory/local-submitted/{scope}"),oid])?;
    Ok(())
}

/// A clean, uploaded tip ahead of the Factory has nothing left to transfer.
/// A newer/divergent Factory head still needs normal checkout reconciliation.
pub(crate) fn awaiting_integration(path: &str, head: &str, commit: Option<&str>, scope: &str) -> Result<bool> {
    let Some(commit)=commit.filter(|commit|*commit!=head) else {return Ok(false);};
    Ok(submitted(path,scope)?.as_deref()==Some(commit)
        && git(Path::new(path),&["merge-base","--is-ancestor",head,commit]).is_ok())
}
pub(crate) fn bundle(path: &str, head: &str, oid: &str) -> Result<(tempfile::TempDir, PathBuf)> {
    ensure!(valid_git_oid(oid), "Ungültiger Commit");
    let source = checked_copy(path, head)?;
    ensure!(git(&source, &["cat-file", "-t", oid])? == "commit", "Ungültiger Commit");
    let temp = tempfile::tempdir()?;
    let format = if oid.len() == 64 { "--object-format=sha256" } else { "--object-format=sha1" };
    git(temp.path(), &["init", "--bare", format])?;
    let reference = "refs/factory/submission";
    // canonicalize() yields a verbatim \\?\C:\... path on Windows. Passing
    // that as a Git remote makes its drive colon look like SSH syntax.
    let remote=url::Url::from_directory_path(&source)
        .map_err(|_|anyhow::anyhow!("Ungültiger Git-Pfad"))?;
    git(temp.path(), &["-c", "protocol.file.allow=always", "fetch", "--no-tags", "--", remote.as_str(),
        &format!("{oid}:{reference}")])?;
    let output = temp.path().join("submission.bundle");
    let filename = output.to_str().context("Ungültiger Bundle-Pfad")?;
    let args = ["bundle", "create", filename, reference];
    if oid != head && git(temp.path(), &["merge-base", "--is-ancestor", head, oid]).is_ok() {
        let exclude = format!("^{head}");
        git(temp.path(), &[&args[..], &[&exclude]].concat())?;
    } else { git(temp.path(), &args)?; }
    Ok((temp, output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploaded_tip_waits_without_transfer_but_new_factory_heads_still_reconcile() {
        let directory=tempfile::tempdir().unwrap();
        let root=directory.path();
        let path=root.to_str().unwrap();
        prepare(path,"main").unwrap();
        let base=commit(root,"Factory");
        let local=commit(root,"Local");
        let scope="project/desktop";
        assert!(!awaiting_integration(path,&base,Some(&local),scope).unwrap());
        acknowledge_submission(path,scope,&local).unwrap();
        assert!(awaiting_integration(path,&base,Some(&local),scope).unwrap());
        assert!(!awaiting_integration(path,&base,Some(&local),"another/desktop").unwrap());
        assert!(!awaiting_integration(path,&local,Some(&local),scope).unwrap());
        assert!(!awaiting_integration(path,&base,None,scope).unwrap());
        let newer=commit(root,"New Factory");
        assert!(!awaiting_integration(path,&newer,Some(&local),scope).unwrap());
        git(root,&["checkout","-b","other",&base]).unwrap();
        let divergent=commit(root,"Divergent Factory");
        assert!(!awaiting_integration(path,&divergent,Some(&local),scope).unwrap());
    }

    fn commit(path: &Path, message: &str) -> String {
        git(path,&["add","--all"]).unwrap();
        git(path,&["-c","user.name=Test","-c","user.email=test@example.invalid","commit","--allow-empty","-m",message]).unwrap();
        git(path,&["rev-parse","HEAD"]).unwrap()
    }

    fn factory_bundle(path: &Path, oid: &str, name: &str) -> PathBuf {
        let reference=format!("refs/factory/commits/{oid}");
        git(path,&["update-ref",&reference,oid]).unwrap();
        let bundle=path.join(".git").join(name);
        git(path,&["bundle","create",bundle.to_str().unwrap(),&reference]).unwrap();
        bundle
    }

    #[test]
    fn folder_import_preserves_files_history_remotes_and_ignored_content() {
        for existing_git in [false, true] {
            let source = tempfile::tempdir().unwrap();
            git(source.path(), &["init", "-b", "main"]).unwrap();
            let head = commit(source.path(), "Factory initial");
            let bundle = factory_bundle(source.path(), &head, "initial.bundle");
            let local = tempfile::tempdir().unwrap();
            let path = local.path().to_str().unwrap();
            std::fs::write(local.path().join(".gitignore"), "private\n").unwrap();
            std::fs::write(local.path().join("private"), "ignored secret").unwrap();
            std::fs::write(local.path().join("file"), "original").unwrap();
            let original = if existing_git {
                git(local.path(), &["init", "-b", "existing-branch"]).unwrap();
                git(local.path(), &["remote", "add", "origin", "https://example.invalid/repo.git"]).unwrap();
                Some(commit(local.path(), "Existing history"))
            } else { None };
            std::fs::write(local.path().join("file"), "local edits").unwrap();
            prepare_import(path, "main").unwrap();
            let _lock = lock(path).unwrap();
            import(path, &head, &bundle).unwrap();
            attach_import_base(path, &head).unwrap();
            assert_eq!(std::fs::read_to_string(local.path().join("file")).unwrap(), "local edits");
            let oid = commit_all(path, &head).unwrap();
            assert_eq!(git(local.path(), &["show", &format!("{oid}:file")]).unwrap(), "local edits");
            assert!(git(local.path(), &["ls-files", "private"]).unwrap().is_empty());
            assert_eq!(std::fs::read_to_string(local.path().join("private")).unwrap(), "ignored secret");
            git(local.path(), &["merge-base", "--is-ancestor", &head, &oid]).unwrap();
            if let Some(original) = original {
                git(local.path(), &["merge-base", "--is-ancestor", &original, &oid]).unwrap();
                assert_eq!(git(local.path(), &["branch", "--show-current"]).unwrap(), "existing-branch");
                assert_eq!(git(local.path(), &["remote", "get-url", "origin"]).unwrap(), "https://example.invalid/repo.git");
            }
            attach_import_base(path, &head).unwrap();
            assert_eq!(current(path).unwrap(), Some(oid.clone()), "Retries must not create another import commit");
            let (_dir, upload) = super::bundle(path, &head, &oid).unwrap();
            git(source.path(), &["bundle", "verify", upload.to_str().unwrap()]).unwrap();
        }
    }

    #[test]
    fn folder_import_refuses_to_attach_a_nonempty_factory_without_changing_local_files() {
        let source = tempfile::tempdir().unwrap();
        git(source.path(), &["init", "-b", "main"]).unwrap();
        std::fs::write(source.path().join("factory"), "content").unwrap();
        let head = commit(source.path(), "Not empty");
        let bundle = factory_bundle(source.path(), &head, "initial.bundle");
        let local = tempfile::tempdir().unwrap();
        let path = local.path().to_str().unwrap();
        std::fs::write(local.path().join("local"), "keep").unwrap();
        prepare_import(path, "main").unwrap();
        import(path, &head, &bundle).unwrap();
        assert!(attach_import_base(path, &head).is_err());
        assert_eq!(current(path).unwrap(), None);
        assert_eq!(std::fs::read_to_string(local.path().join("local")).unwrap(), "keep");
        assert!(!local.path().join("factory").exists());
    }

    #[test]
    fn local_sync_initializes_empty_checkout_and_fast_forwards_without_commits() {
        let source=tempfile::tempdir().unwrap();
        git(source.path(),&["init","-b","main"]).unwrap();
        std::fs::write(source.path().join("file"),"base").unwrap();
        let base=commit(source.path(),"base");
        let bundle=factory_bundle(source.path(),&base,"base.bundle");
        let target=tempfile::tempdir().unwrap();
        let path=target.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        assert_eq!(apply(path,&base,&bundle).unwrap(),(Some(base.clone()),TargetPhase::Current));
        assert_eq!(std::fs::read_to_string(target.path().join("file")).unwrap(),"base");
        std::fs::write(source.path().join("file"),"new").unwrap();
        let next=commit(source.path(),"next");
        let bundle=factory_bundle(source.path(),&next,"next.bundle");
        assert_eq!(apply(path,&next,&bundle).unwrap(),(Some(next.clone()),TargetPhase::Current));
        assert_eq!(current(path).unwrap(),Some(next));
        assert_eq!(git(target.path(),&["rev-list","--count","HEAD"]).unwrap(),"2");
    }

    #[test]
    fn automatic_sync_preserves_dirty_files_index_and_unsubmitted_commits() {
        let source=tempfile::tempdir().unwrap();
        git(source.path(),&["init","-b","main"]).unwrap();
        std::fs::write(source.path().join("file"),"base").unwrap();
        let base=commit(source.path(),"base");
        let target=tempfile::tempdir().unwrap();
        let path=target.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        apply(path,&base,&factory_bundle(source.path(),&base,"base.bundle")).unwrap();
        std::fs::write(source.path().join("file"),"Factory").unwrap();
        let next=commit(source.path(),"Factory");
        let bundle=factory_bundle(source.path(),&next,"next.bundle");
        std::fs::write(target.path().join("file"),"local staged").unwrap();
        git(target.path(),&["add","file"]).unwrap();
        std::fs::write(target.path().join("draft"),"local untracked").unwrap();
        let index=git(target.path(),&["write-tree"]).unwrap();
        assert_eq!(apply(path,&next,&bundle).unwrap(),(Some(base.clone()),TargetPhase::LocalChanges));
        assert_eq!(git(target.path(),&["write-tree"]).unwrap(),index);
        assert_eq!(std::fs::read_to_string(target.path().join("file")).unwrap(),"local staged");
        assert_eq!(std::fs::read_to_string(target.path().join("draft")).unwrap(),"local untracked");
        let local=commit(target.path(),"own work");
        assert_eq!(apply(path,&next,&bundle).unwrap(),(Some(local.clone()),TargetPhase::LocalChanges));
        assert_eq!(current(path).unwrap(),Some(local.clone()));
        assert!(contains(path,&next),"Read-only object fetch remains available on dirty/diverged copies");
        assert_eq!(commit_all(path,&next).unwrap(),local,"Submitting divergence does not require a manual pull");
    }

    #[test]
    fn explicit_submit_commits_complete_working_state_but_not_ignored_files() {
        let dir=tempfile::tempdir().unwrap();let path=dir.path();let root=path.to_str().unwrap();
        git(path,&["init","-b","main"]).unwrap();
        std::fs::write(path.join("deleted"),"old").unwrap();
        std::fs::write(path.join(".gitignore"),"secret\n").unwrap();
        let base=commit(path,"base");
        std::fs::remove_file(path.join("deleted")).unwrap();
        std::fs::write(path.join("new"),"new work").unwrap();
        std::fs::write(path.join("secret"),"never submit").unwrap();
        let oid=commit_all(root,&base).unwrap();
        assert_ne!(oid,base);
        assert!(git(path,&["cat-file","-e",&format!("{oid}:new")]).is_ok());
        assert!(git(path,&["cat-file","-e",&format!("{oid}:deleted")]).is_err());
        assert!(git(path,&["cat-file","-e",&format!("{oid}:secret")]).is_err());
        assert_eq!(std::fs::read_to_string(path.join("secret")).unwrap(),"never submit");
        assert_eq!(commit_all(root,&base).unwrap(),oid,"Retries do not manufacture another commit");
    }

    #[test]
    fn setup_and_lock_never_replace_existing_content_or_concurrent_work() {
        let dir=tempfile::tempdir().unwrap();let path=dir.path().to_str().unwrap();
        std::fs::write(dir.path().join("keep"),"existing content").unwrap();
        assert!(prepare(path,"main").is_err());
        assert_eq!(std::fs::read_to_string(dir.path().join("keep")).unwrap(),"existing content");
        assert!(!dir.path().join(".git").exists());
        let empty=tempfile::tempdir().unwrap();let path=empty.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        let first=lock(path).unwrap();
        assert!(lock(path).is_err());
        drop(first);
        lock(path).expect("The checkout lock must be available after dropping its owner");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn dropping_checkout_lock_releases_it_with_a_duplicated_descriptor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        prepare(path, "main").unwrap();
        let guard = lock(path).unwrap();
        // dup and fork both retain the same open file description. Hold a
        // duplicate to reproduce the interval between a concurrent fork and exec.
        let inherited = guard.0.try_clone().unwrap();
        assert!(lock(path).is_err(), "A live owner must exclude another checkout operation");
        drop(guard);
        let next = lock(path).expect("A stale inherited descriptor must not extend ownership");
        drop(inherited);
        assert!(lock(path).is_err(), "Closing the inherited descriptor must not unlock the new owner");
        drop(next);
    }

    #[test]
    fn empty_factory_tree_is_a_valid_initial_checkout() {
        let source=tempfile::tempdir().unwrap();
        git(source.path(),&["init","-b","main"]).unwrap();
        let base=commit(source.path(),"empty base");
        let target=tempfile::tempdir().unwrap();let path=target.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        assert_eq!(apply(path,&base,&factory_bundle(source.path(),&base,"empty.bundle")).unwrap(),
            (Some(base),TargetPhase::Current));
    }

    #[test]
    fn incoming_tracked_file_never_overwrites_an_ignored_local_file() {
        let source=tempfile::tempdir().unwrap();
        git(source.path(),&["init","-b","main"]).unwrap();
        std::fs::write(source.path().join(".gitignore"),"secret\n").unwrap();
        let base=commit(source.path(),"base");
        let target=tempfile::tempdir().unwrap();let path=target.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        apply(path,&base,&factory_bundle(source.path(),&base,"base.bundle")).unwrap();
        std::fs::write(target.path().join("secret"),"local secret").unwrap();
        std::fs::remove_file(source.path().join(".gitignore")).unwrap();
        std::fs::write(source.path().join("secret"),"Factory content").unwrap();
        let next=commit(source.path(),"incoming file");
        assert!(apply(path,&next,&factory_bundle(source.path(),&next,"next.bundle")).is_err());
        assert_eq!(current(path).unwrap(),Some(base));
        assert_eq!(std::fs::read_to_string(target.path().join("secret")).unwrap(),"local secret");
    }

    #[test]
    fn bundle_contains_exact_selected_commit_without_touching_branch_or_draft() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let root = path.to_str().unwrap();
        git(path, &["init", "-b", "main"]).unwrap();
        let commit = |msg| git(path, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "--allow-empty", "-m", msg]).unwrap();
        commit("base");
        let base = git(path, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(local_phase(root,&base).unwrap().1,TargetPhase::Current);
        commit("selected");
        let selected = git(path, &["rev-parse", "HEAD"]).unwrap();
        commit("later");
        let later = git(path, &["rev-parse", "HEAD"]).unwrap();
        std::fs::write(path.join("draft"), b"not committed").unwrap();
        assert_eq!(current(root).unwrap(),Some(later.clone()));
        assert_eq!(local_phase(root,&base).unwrap().1,TargetPhase::LocalChanges);
        let (_bundle_dir, bundle) = bundle(root, &base, &selected).unwrap();
        assert_eq!(git(path, &["bundle", "list-heads", bundle.to_str().unwrap()]).unwrap(), format!("{selected} refs/factory/submission"));
        assert_eq!(git(path, &["rev-parse", "refs/heads/main"]).unwrap(), later);
        assert_eq!(std::fs::read(path.join("draft")).unwrap(), b"not committed");
    }
}
