use anyhow::{ensure, Context, Result};
use factory_core::valid_git_oid;
use std::{fs::File, path::{Path, PathBuf}, process::Command};

pub use factory_core::CheckoutPhase as TargetPhase;

pub fn git(path: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&git_bytes(path, args)?).trim_end().to_owned())
}

fn git_output(path: &Path, args: &[&str]) -> Result<std::process::Output> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(k,_)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    Ok(command.current_dir(path).env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null"])
        .args(args).output()?)
}

fn git_bytes(path: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = git_output(path, args)?;
    ensure!(out.status.success(), "Git-Befehl fehlgeschlagen (git {}): {}",
        args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    Ok(out.stdout)
}

/// Exit 1 is a negative ancestry result; all other failures are blockers.
fn is_ancestor(path: &Path, ancestor: &str, head: &str) -> Result<bool> {
    let out = git_output(path, &["merge-base", "--is-ancestor", ancestor, head])?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => anyhow::bail!("Git-Vergleich fehlgeschlagen: {}",
            String::from_utf8_lossy(&out.stderr).trim()),
    }
}

/// Content identity, not merely the porcelain filename list. No index writes,
/// object writes or stat-cache refreshes are needed to observe local edits.
pub fn changes(path: &str) -> Result<Option<u64>> {
    use std::hash::{Hash, Hasher};
    let root = Path::new(path);
    let status = git_bytes(root, &["status", "--porcelain", "-z", "--untracked-files=all"])?;
    if status.is_empty() { return Ok(None); }
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    status.hash(&mut hash);
    git_bytes(root, &["diff", "--cached", "--binary", "--no-ext-diff", "--no-textconv"])?.hash(&mut hash);
    let mut names = match git_bytes(root, &["diff", "--name-only", "-z", "HEAD"]) {
        Ok(names) => names,
        Err(_) => git_bytes(root, &["ls-files", "--cached", "-z"])?,
    };
    names.extend(git_bytes(root, &["diff", "--cached", "--name-only", "-z"])?);
    names.extend(git_bytes(root, &["ls-files", "--others", "--exclude-standard", "-z"])?);
    let mut names = names.split(|b| *b == 0).filter(|name| !name.is_empty()).collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    for name in names {
        name.hash(&mut hash);
        #[cfg(unix)]
        let name = { use std::os::unix::ffi::OsStrExt; std::ffi::OsStr::from_bytes(name) };
        #[cfg(not(unix))]
        let name = std::ffi::OsStr::new(std::str::from_utf8(name)?);
        let file = root.join(name);
        match std::fs::symlink_metadata(&file) {
            Ok(meta) => {
                meta.permissions().readonly().hash(&mut hash);
                #[cfg(unix)]
                { use std::os::unix::fs::PermissionsExt; meta.permissions().mode().hash(&mut hash); }
                if meta.file_type().is_symlink() {
                    std::fs::read_link(&file)?.hash(&mut hash);
                } else if meta.is_file() {
                    use std::io::Read;
                    let mut file = File::open(file)?;
                    let mut buffer = [0; 65536];
                    loop {
                        let count = file.read(&mut buffer)?;
                        if count == 0 { break; }
                        hash.write(&buffer[..count]);
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(Some(hash.finish()))
}

/// Owned by the single checkout worker; all automatic/manual triggers pass
/// through that worker and the cross-process CheckoutLock.
#[derive(Default)]
pub struct QuietPeriod {
    observed: Option<u64>,
    due: Option<std::time::Instant>,
    reported_due_ms: Option<u64>,
}

impl QuietPeriod {
    fn saved_path(path: &str, scope: &str) -> Result<PathBuf> {
        use std::hash::{Hash,Hasher};
        let mut hash=std::collections::hash_map::DefaultHasher::new();
        scope.hash(&mut hash);
        Ok(Path::new(path).join(git(Path::new(path), &["rev-parse","--git-path",
            &format!("factory-sync-quiet-{:x}",hash.finish())])?))
    }

    fn save_identity(path: &Path, fingerprint: u64, due: u64) -> Result<()> {
        use std::io::Write;
        let mut temp=tempfile::NamedTempFile::new_in(path.parent().context("Git directory missing")?)?;
        writeln!(temp,"{fingerprint} {due}")?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    /// Committing our snapshot changes HEAD/index, not the user's contents.
    /// Keep an expired automatic deadline across a crash before upload.
    pub fn committed(&mut self, path: &str, scope: &str, fingerprint: u64) -> Result<()> {
        if let Some(due)=self.reported_due_ms {
            Self::save_identity(&Self::saved_path(path,scope)?,fingerprint,due)?;
            self.observed=Some(fingerprint);
        }
        Ok(())
    }

    /// Persist the content identity and wall-clock deadline, not event counts.
    /// Restarting a worker must not extend an unchanged checkout's quiet period.
    pub fn observe_saved(&mut self, path: &str, scope: &str, fingerprint: Option<u64>,
        now: std::time::Instant, unix_ms: u64) -> Result<()> {
        let file=Self::saved_path(path,scope)?;
        let previous=match std::fs::read_to_string(&file) {
            Ok(text)=>{
                let (identity,due)=text.trim().split_once(' ').context("Gespeicherte Sync-Ruhefrist ist beschädigt")?;
                Some((identity.parse::<u64>()?,due.parse::<u64>()?))
            },
            Err(error) if error.kind()==std::io::ErrorKind::NotFound=>None,
            Err(error)=>return Err(error.into()),
        };
        if let Some(identity) = fingerprint {
            let due = previous.filter(|(old,_)| *old == identity).map(|(_,due)|due)
                .unwrap_or_else(||unix_ms.saturating_add(300_000));
            self.observed = fingerprint;
            self.due = Some(now + std::time::Duration::from_millis(due.saturating_sub(unix_ms)));
            self.reported_due_ms = Some(due);
            if previous != Some((identity,due)) {
                Self::save_identity(&file,identity,due)?;
            }
        } else {
            self.observe(None, now);
            match std::fs::remove_file(file) {
                Ok(()) => {},
                Err(error) if error.kind()==std::io::ErrorKind::NotFound => {},
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
    pub fn observe(&mut self, fingerprint: Option<u64>, now: std::time::Instant) {
        if self.observed != fingerprint {
            self.observed = fingerprint;
            self.due = fingerprint.map(|_| now + std::time::Duration::from_secs(300));
            self.reported_due_ms = None;
        }
    }

    pub fn deadline(&self, now: std::time::Instant, force: bool) -> Option<std::time::Instant> {
        self.due.filter(|due| !force && *due > now)
    }

    pub fn wake_at(&self) -> Option<std::time::Instant> { self.due }

    pub fn deadline_ms(&mut self, now: std::time::Instant, unix_ms: u64, force: bool) -> Option<u64> {
        let due = self.deadline(now, force)?;
        // Keep the published deadline stable. Recomputing wall time on every
        // observation would emit project.sync events for millisecond jitter.
        Some(*self.reported_due_ms.get_or_insert_with(||
            unix_ms.saturating_add(due.duration_since(now).as_millis() as u64)))
    }
}

pub fn checked_copy(path: &str, head: &str) -> Result<PathBuf> {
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
pub fn prepare(path: &str, branch: &str) -> Result<()> {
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
pub fn prepare_import(path: &str, branch: &str) -> Result<()> {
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
pub fn attach_import_base(path: &str, head: &str) -> Result<()> {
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

pub fn current(path: &str) -> Result<Option<String>> {
    let root=Path::new(path);
    ensure!(Path::new(&git(root,&["rev-parse","--show-toplevel"])?).canonicalize()?==root.canonicalize()?,
        "Pfad ist nicht die Wurzel der Arbeitskopie");
    Ok(git(root,&["rev-parse","--verify","HEAD"]).ok().filter(|oid|valid_git_oid(oid)))
}

pub struct CheckoutLock(File);

impl Drop for CheckoutLock {
    fn drop(&mut self) {
        // On Unix a concurrent fork can retain this open file description until
        // exec, even with close-on-exec. Release ownership before closing our fd.
        let _ = self.0.unlock();
    }
}

pub fn lock(path: &str) -> Result<CheckoutLock> {
    try_lock(path)?.context("Eine andere Aktion bearbeitet diese lokale Kopie")
}

/// A held lock is normal while another operation uses this checkout.
pub fn try_lock(path: &str) -> Result<Option<CheckoutLock>> {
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

pub fn local_phase(path: &str, head: &str) -> Result<(Option<String>,TargetPhase,Option<u64>)> {
    let current=current(path)?;
    let fingerprint=changes(path)?;
    let phase=if fingerprint.is_some() {TargetPhase::LocalChanges}
        else if current.as_deref()==Some(head) {TargetPhase::Current}
        else {TargetPhase::Waiting};
    Ok((current,phase,fingerprint))
}

/// Include unpublished commits as well as dirty contents, but not a clean
/// checkout merely waiting to fast-forward to the Factory.
pub fn pending_contents(path: &str, head: &str, scope: &str) -> Result<Option<u64>> {
    use std::hash::{Hash, Hasher};
    let dirty = changes(path)?;
    let current = current(path)?;
    let unpublished = if let Some(oid) = current.as_deref().filter(|oid| *oid != head) {
        !awaiting_integration(path, head, Some(oid), scope)?
            && !is_ancestor(Path::new(path), oid, head)?
    } else { false };
    if dirty.is_none() && !unpublished { return Ok(None); }
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    current.hash(&mut hash);
    dirty.hash(&mut hash);
    Ok(Some(hash.finish()))
}

pub fn contains(path: &str, head: &str) -> bool {
    valid_git_oid(head) && git(Path::new(path),&["cat-file","-t",head]).is_ok_and(|kind|kind=="commit")
}

pub fn import(path: &str, head: &str, bundle: &Path) -> Result<()> {
    ensure!(valid_git_oid(head),"Ungültiger Factory-Stand");
    let root=Path::new(path);
    current(path)?;
    // Canonical Windows paths use \\?\C:\...; Git fetch would interpret the
    // drive colon as a remote separator without Git-compatible path syntax.
    let bundle=super::git_path(bundle)?;
    git(root,&["-c","protocol.file.allow=always","fetch","--no-tags","--",
        bundle.as_ref(),
        &format!("refs/factory/commits/{head}:refs/factory/confirmed")])?;
    Ok(())
}

pub fn apply(path: &str, head: &str, bundle: &Path) -> Result<(Option<String>,TargetPhase)> {
    import(path,head,bundle)?;
    advance(path,head)
}

pub fn advance(path: &str, head: &str) -> Result<(Option<String>,TargetPhase)> {
    advance_checkout(path, head, false)
}

pub fn advance_runner(path: &str, head: &str) -> Result<(Option<String>,TargetPhase)> {
    advance_checkout(path, head, true)
}

fn advance_checkout(path: &str, head: &str, detached: bool) -> Result<(Option<String>,TargetPhase)> {
    ensure!(valid_git_oid(head),"Ungültiger Factory-Stand");
    let root=Path::new(path);
    let old=current(path)?;
    if !git(root,&["status","--porcelain","--untracked-files=normal"])?.is_empty() {
        return Ok((old,TargetPhase::LocalChanges));
    }
    let branch=checkout_reference(path, detached)?;
    if let Some(old)=&old {
        if old==head {return Ok((Some(old.clone()),TargetPhase::Current));}
        if git(root,&["merge-base","--is-ancestor",old,head]).is_err() {
            return Ok((Some(old.clone()),TargetPhase::LocalChanges));
        }
        super::checkout_lock::recover(root).context("Git-Schreibzugriff blockiert (git merge --ff-only)")?;
        git(root,&["merge","--ff-only","--no-edit","--no-overwrite-ignore",head])?;
    } else {
        ensure!(branch.starts_with("refs/heads/"),"Ungültiger lokaler Branch");
        // An unborn repository can still contain ignored files. Do not let an
        // initial checkout overwrite those either.
        if std::fs::read_dir(root)?.any(|entry|entry.map_or(true,|e|e.file_name()!=".git")) {
            return Ok((None,TargetPhase::LocalChanges));
        }
        super::checkout_lock::recover(root).context("Git-Schreibzugriff blockiert (git read-tree -m -u)")?;
        git(root,&["read-tree","-m","-u",head])?;
        git(root,&["update-ref",&branch,head,&"0".repeat(head.len())])?;
    }
    let applied=current(path)?;
    ensure!(applied.as_deref()==Some(head),"Lokaler Stand wurde nicht bestätigt");
    Ok((applied,TargetPhase::Current))
}

fn update_branch(path: &str) -> Result<String> {
    checkout_reference(path, false)
}

fn checkout_reference(path: &str, detached: bool) -> Result<String> {
    let root=Path::new(path);
    // Ongoing Git operations and detached heads are not ours to finish.
    let branch=match git(root,&["symbolic-ref","--quiet","HEAD"]) {
        Ok(branch) => branch,
        Err(_) if detached && current(path)?.is_some() => "HEAD".into(),
        Err(error) => return Err(error).context("Arbeitskopie hat keinen ausgecheckten Branch"),
    };
    for operation in ["MERGE_HEAD","CHERRY_PICK_HEAD","REVERT_HEAD","rebase-merge","rebase-apply"] {
        let marker=git(root,&["rev-parse","--git-path",operation])?;
        let marker=Path::new(&marker);
        ensure!(!if marker.is_absolute() {marker.exists()} else {root.join(marker).exists()},
            "Lokalen Git-Vorgang zuerst abschließen");
    }
    Ok(branch)
}

/// Preserve local edits as a normal commit before Factory-side integration.
pub fn commit_all(path: &str, head: &str) -> Result<String> {
    commit_checkout(path, head, false)
}

pub fn commit_runner(path: &str, head: &str) -> Result<String> {
    commit_checkout(path, head, true)
}

fn commit_checkout(path: &str, head: &str, detached: bool) -> Result<String> {
    let root=checked_copy(path,head)?;
    checkout_reference(path, detached)?;
    if !git(&root,&["status","--porcelain","--untracked-files=normal"])?.is_empty() {
        super::checkout_lock::recover(&root).context("Git-Schreibzugriff blockiert (git add --all -- .)")?;
        git(&root,&["add","--all","--","."])?;
        // Edits can be reverted between observation and staging. Never create
        // an empty commit; edits arriving after staging remain in the worktree.
        if !git(&root, &["diff", "--cached", "--name-only"])?.is_empty() {
            git(&root,&["-c","user.name=YoloForge","-c","user.email=desktop@yoloforge.invalid",
                "commit","-m","Submit local changes to Factory"])?;
        }
    }
    let oid=git(&root,&["rev-parse","HEAD"])?;
    ensure!(valid_git_oid(&oid),"Kein lokaler Commit vorhanden");
    Ok(oid)
}

/// A durable upload receipt, scoped to this Factory project and desktop.
pub fn submitted(path: &str, scope: &str) -> Result<Option<String>> {
    ensure!(scope.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'-' || b==b'/'),"Ungültiger Sync-Scope");
    Ok(git(Path::new(path),&["rev-parse","--verify",&format!("refs/factory/local-submitted/{scope}")]).ok())
}

pub fn acknowledge_submission(path: &str, scope: &str, oid: &str) -> Result<()> {
    submitted(path,scope)?;
    ensure!(valid_git_oid(oid),"Ungültiger lokaler Commit");
    git(Path::new(path),&["update-ref",&format!("refs/factory/local-submitted/{scope}"),oid])?;
    Ok(())
}

/// A clean, uploaded tip has nothing left to transfer until the Factory
/// includes it. A missing Factory head must first be downloaded for this check.
pub fn awaiting_integration(path: &str, head: &str, commit: Option<&str>, scope: &str) -> Result<bool> {
    let Some(commit)=commit.filter(|commit|*commit!=head) else {return Ok(false);};
    Ok(submitted(path,scope)?.as_deref()==Some(commit) && contains(path,head)
        && !is_ancestor(Path::new(path),commit,head)?)
}
pub fn bundle(path: &str, head: &str, oid: &str) -> Result<(tempfile::TempDir, PathBuf)> {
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
    fn index_lock_failure_identifies_the_write_and_preserves_the_lock_and_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        let base = commit(dir.path(),"base");
        std::fs::write(dir.path().join("file"),"local edits").unwrap();
        let lock = dir.path().join(".git/index.lock");
        std::fs::write(&lock,"held by another writer").unwrap();
        let error = format!("{:#}", commit_runner(path,&base).unwrap_err());
        assert!(error.contains("git add --all -- ."),"{error}");
        assert!(error.contains("Git-Indexsperre ist noch frisch"),"{error}");
        assert!(error.contains("index.lock"),"{error}");
        assert_eq!(std::fs::read_to_string(lock).unwrap(),"held by another writer");
        assert_eq!(std::fs::read_to_string(dir.path().join("file")).unwrap(),"local edits");
        assert_eq!(current(path).unwrap().as_deref(),Some(base.as_str()));
    }

    #[test]
    fn missing_git_comparison_is_a_blocker_not_local_changes_or_a_quiet_deadline() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        commit(dir.path(),"base");
        let missing="f".repeat(40);
        let error=pending_contents(path,&missing,"project/runner").unwrap_err().to_string();
        assert!(error.contains("Git-Vergleich fehlgeschlagen"),"{error}");
        assert!(error.contains("Not a valid commit name"),"{error}");
        assert!(changes(path).unwrap().is_none());
    }

    #[test]
    fn restart_preserves_deadline_and_identical_events_do_not_extend_it() {
        use std::time::{Duration,Instant};
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        let now=Instant::now();
        let mut quiet=QuietPeriod::default();
        quiet.observe_saved(path,"project/runner",Some(1),now,1_000).unwrap();
        assert_eq!(quiet.deadline_ms(now,1_000,false),Some(301_000));
        let mut restarted=QuietPeriod::default();
        restarted.observe_saved(path,"project/runner",Some(1),now+Duration::from_secs(200),201_000).unwrap();
        assert_eq!(restarted.deadline_ms(now+Duration::from_secs(200),201_000,false),Some(301_000));
        restarted.observe_saved(path,"project/runner",Some(1),now+Duration::from_secs(301),302_000).unwrap();
        assert!(restarted.deadline(now+Duration::from_secs(301),false).is_none());
        restarted.observe_saved(path,"project/runner",Some(2),now+Duration::from_secs(302),303_000).unwrap();
        assert_eq!(restarted.deadline_ms(now+Duration::from_secs(302),303_000,false),Some(603_000));
        assert!(restarted.deadline(now,true).is_none());
    }

    #[test]
    fn own_commit_does_not_restart_expired_quiet_period_after_crash_before_upload() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        let now=std::time::Instant::now();
        let mut quiet=QuietPeriod::default();
        quiet.observe_saved(path,"project/runner",Some(1),now,1_000).unwrap();
        quiet.committed(path,"project/runner",2).unwrap();
        let mut restarted=QuietPeriod::default();
        restarted.observe_saved(path,"project/runner",Some(2),now,400_000).unwrap();
        assert!(restarted.deadline(now,false).is_none());
    }

    #[test]
    fn detached_runner_spec_and_existing_commits_use_same_pipeline_without_branch_switch() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        let base=commit(dir.path(),"base");
        git(dir.path(),&["checkout","--detach"]).unwrap();
        std::fs::write(dir.path().join("SPEC.md"),"chat specification").unwrap();
        let dirty=pending_contents(path,&base,"p/runner").unwrap().unwrap();
        let oid=commit_runner(path,&base).unwrap();
        assert!(git(dir.path(),&["symbolic-ref","--quiet","HEAD"]).is_err());
        assert_ne!(pending_contents(path,&base,"p/runner").unwrap(),Some(dirty));
        assert!(pending_contents(path,&base,"p/runner").unwrap().is_some(),"clean unpublished commits still wait");
        acknowledge_submission(path,"p/runner",&oid).unwrap();
        assert!(pending_contents(path,&base,"p/runner").unwrap().is_none(),"upload receipt suppresses feedback");
        assert_eq!(std::fs::read_to_string(dir.path().join("SPEC.md")).unwrap(),"chat specification");
        assert_eq!(current(path).unwrap(),Some(oid.clone()));
        assert_eq!(advance_runner(path,&oid).unwrap().1,TargetPhase::Current);
        assert_eq!(git(dir.path(),&["rev-parse","main"]).unwrap(),base,"no chat branch change");
    }

    #[test]
    fn staged_contents_are_observed_even_when_worktree_and_porcelain_are_unchanged() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        std::fs::write(dir.path().join("file"),"base").unwrap();
        commit(dir.path(),"base");
        std::fs::write(dir.path().join("file"),"staged one").unwrap();
        git(dir.path(),&["add","file"]).unwrap();
        std::fs::write(dir.path().join("file"),"working").unwrap();
        let first=changes(path).unwrap();
        let status=git(dir.path(),&["status","--porcelain"]).unwrap();
        std::fs::write(dir.path().join("file"),"staged two").unwrap();
        git(dir.path(),&["add","file"]).unwrap();
        std::fs::write(dir.path().join("file"),"working").unwrap();
        assert_eq!(git(dir.path(),&["status","--porcelain"]).unwrap(),status);
        assert_ne!(changes(path).unwrap(),first);
    }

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
        assert!(awaiting_integration(path,&divergent,Some(&local),scope).unwrap());
        assert!(!awaiting_integration(path,&"f".repeat(40),Some(&local),scope).unwrap(),
            "Missing Factory objects must be downloaded before deciding whether integration finished");
    }

    #[test]
    fn quiet_period_uses_five_minutes_since_last_content_change() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let at = |seconds| now + Duration::from_secs(seconds);
        let mut quiet = QuietPeriod::default();
        quiet.observe(Some(1), now);
        assert_eq!(quiet.deadline(at(299), false), Some(at(300)));
        quiet.observe(Some(1), at(299)); // identical observation is not a write
        assert_eq!(quiet.deadline(at(300), false), None);
        assert_eq!(quiet.wake_at(), Some(at(300)), "an elapsed wakeup must not disappear during reporting");
        quiet.observe(Some(2), at(300)); // same name, different content
        assert_eq!(quiet.deadline(at(599), false), Some(at(600)));
        assert_eq!(quiet.deadline(at(600), false), None);
    }

    #[test]
    fn published_deadline_is_stable_across_observations_and_clock_adjustments() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let mut quiet = QuietPeriod::default();
        quiet.observe(Some(1), now);
        assert_eq!(quiet.deadline_ms(now, 1000, false), Some(301000));
        quiet.observe(Some(1), now + Duration::from_secs(1));
        assert_eq!(quiet.deadline_ms(now + Duration::from_secs(1), 2001, false), Some(301000));
        assert_eq!(quiet.deadline_ms(now + Duration::from_secs(2), 90000, false), Some(301000));
        assert_eq!(quiet.deadline_ms(now, 1000, true), None);
        quiet.observe(None, now);
        assert_eq!(quiet.deadline_ms(now, 1000, false), None);
    }

    #[test]
    fn quiet_period_reverts_cancel_and_manual_trigger_skips_only_current_wait() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let mut quiet = QuietPeriod::default();
        quiet.observe(Some(1), now);
        assert_eq!(quiet.deadline(now, true), None);
        assert!(quiet.deadline(now, false).is_some());
        quiet.observe(None, now);
        assert_eq!(quiet.deadline(now, false), None);
        quiet.observe(Some(2), now + Duration::from_secs(10));
        assert_eq!(quiet.deadline(now, false), Some(now + Duration::from_secs(310)));
    }

    #[test]
    fn observation_detects_same_filename_edits_and_reversions_without_index_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        prepare(path, "main").unwrap();
        std::fs::write(dir.path().join("file"), b"base\0data").unwrap();
        commit(dir.path(), "base");
        assert_eq!(changes(path).unwrap(), None);
        let untracked = if cfg!(windows) { "new-file" } else { "new\nfile" };
        for name in ["file", untracked] {
            std::fs::write(dir.path().join(name), b"edit\0one").unwrap();
            let first = changes(path).unwrap().unwrap();
            let status = git(dir.path(), &["status", "--porcelain", "-z"]).unwrap();
            std::fs::write(dir.path().join(name), b"edit\0two").unwrap();
            assert_eq!(git(dir.path(), &["status", "--porcelain", "-z"]).unwrap(), status);
            assert_ne!(changes(path).unwrap(), Some(first));
        }
        std::fs::remove_file(dir.path().join(untracked)).unwrap();
        std::fs::write(dir.path().join("file"), b"base\0data").unwrap();
        assert_eq!(changes(path).unwrap(), None);
    }

    #[test]
    fn competing_triggers_share_lock_and_cannot_create_duplicate_or_empty_commits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        prepare(path, "main").unwrap();
        std::fs::write(dir.path().join("file"), "base").unwrap();
        let head = commit(dir.path(), "base");
        std::fs::write(dir.path().join("file"), "edit").unwrap();
        let automatic = lock(path).unwrap();
        assert!(try_lock(path).unwrap().is_none(), "manual trigger must wait");
        let oid = commit_all(path, &head).unwrap();
        drop(automatic);
        let _manual = lock(path).unwrap();
        assert_eq!(commit_all(path, &head).unwrap(), oid);
        // A later write stays visible and starts its own quiet period.
        std::fs::write(dir.path().join("file"), "later edit").unwrap();
        assert!(changes(path).unwrap().is_some());
        assert_eq!(current(path).unwrap(), Some(oid));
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
    fn canonical_bundle_import_uses_local_transport_without_changing_checkout() {
        let source=tempfile::tempdir().unwrap();
        git(source.path(),&["init","-b","main"]).unwrap();
        std::fs::write(source.path().join("file"),"Factory content").unwrap();
        let head=commit(source.path(),"Factory initial");
        let bundle=factory_bundle(source.path(),&head,"Factory stand.bundle").canonicalize().unwrap();
        #[cfg(windows)]
        assert!(bundle.to_str().unwrap().starts_with(r"\\?\"));
        let local=tempfile::tempdir().unwrap();
        let path=local.path().to_str().unwrap();
        prepare(path,"main").unwrap();
        std::fs::write(local.path().join("draft"),"local edits").unwrap();

        for _ in 0..2 {
            import(path,&head,&bundle).unwrap();
            assert_eq!(git(local.path(),&["rev-parse","refs/factory/confirmed"]).unwrap(),head);
            assert!(contains(path,&head));
            assert_eq!(current(path).unwrap(),None);
            assert_eq!(std::fs::read_to_string(local.path().join("draft")).unwrap(),"local edits");
            assert!(!local.path().join("file").exists());
            assert!(git(local.path(),&["remote"]).unwrap().is_empty());
        }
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
