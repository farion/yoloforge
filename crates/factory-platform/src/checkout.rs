use anyhow::{ensure, Context, Result};
use factory_core::valid_git_oid;
use std::{
    fs::File,
    path::{Path, PathBuf},
    process::Command,
};

pub use factory_core::CheckoutPhase as TargetPhase;

pub fn git(path: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&git_bytes(path, args)?)
        .trim_end()
        .to_owned())
}

pub(super) fn git_output(path: &Path, args: &[&str]) -> Result<std::process::Output> {
    let mut command = Command::new("git");
    for (key, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(key);
    }
    command
        .current_dir(path)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .args([
            "-c",
            "core.longpaths=true",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args);
    Ok(super::process::output(
        &mut command,
        std::time::Duration::from_secs(120),
    )?)
}

fn git_bytes(path: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = git_output(path, args)?;
    if !out.status.success()
        || super::checkout_recovery::damaged_graph(&String::from_utf8_lossy(&out.stderr))
    {
        let diagnostic = String::from_utf8_lossy(&out.stderr);
        let message = format!(
            "Git-Befehl fehlgeschlagen (git {}): {}",
            args.join(" "),
            diagnostic.trim()
        );
        if super::checkout_recovery::damaged_objects(&diagnostic) {
            return Err(super::checkout_recovery::ObjectFailure(message).into());
        }
        anyhow::bail!("{message}");
    }
    Ok(out.stdout)
}

/// Exit 1 is a negative ancestry result; all other failures are blockers.
fn is_ancestor(path: &Path, ancestor: &str, head: &str) -> Result<bool> {
    let out = git_output(path, &["merge-base", "--is-ancestor", ancestor, head])?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => {
            let diagnostic = String::from_utf8_lossy(&out.stderr);
            let message = format!("Git-Vergleich fehlgeschlagen: {}", diagnostic.trim());
            if super::checkout_recovery::damaged_objects(&diagnostic) {
                return Err(super::checkout_recovery::ObjectFailure(message).into());
            }
            anyhow::bail!("{message}");
        }
    }
}

const EXCLUDE_INPUTS: &str = ":(top,exclude).factory-inputs";

pub fn has_project_changes(root: &Path) -> Result<bool> {
    Ok(!git(
        root,
        &[
            "status",
            "--porcelain",
            "--untracked-files=normal",
            "--",
            ".",
            EXCLUDE_INPUTS,
        ],
    )?
    .is_empty())
}

/// Content identity, not merely the porcelain filename list. No index writes,
/// object writes or stat-cache refreshes are needed to observe local edits.
pub fn changes(path: &str) -> Result<Option<u64>> {
    use std::hash::{Hash, Hasher};
    let root = Path::new(path);
    let status = git_bytes(
        root,
        &[
            "status",
            "--porcelain",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
            EXCLUDE_INPUTS,
        ],
    )?;
    if status.is_empty() {
        return Ok(None);
    }
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    status.hash(&mut hash);
    git_bytes(
        root,
        &[
            "diff",
            "--cached",
            "--binary",
            "--no-ext-diff",
            "--no-textconv",
            "--",
            ".",
            EXCLUDE_INPUTS,
        ],
    )?
    .hash(&mut hash);
    // Porcelain -z already contains every changed/untracked filename, including
    // non-UTF8 paths. Rename/copy entries have a second, source-path field.
    let mut fields = status.split(|b| *b == 0).filter(|field| !field.is_empty());
    let mut names = Vec::new();
    while let Some(field) = fields.next() {
        ensure!(field.len() >= 4, "Invalid Git porcelain entry");
        names.push(&field[3..]);
        if field[..2].iter().any(|code| matches!(code, b'R' | b'C')) {
            names.push(fields.next().context("Git rename source missing")?);
        }
    }
    names.sort_unstable();
    names.dedup();
    for name in names {
        name.hash(&mut hash);
        #[cfg(unix)]
        let name = {
            use std::os::unix::ffi::OsStrExt;
            std::ffi::OsStr::from_bytes(name)
        };
        #[cfg(not(unix))]
        let name = std::ffi::OsStr::new(std::str::from_utf8(name)?);
        let file = root.join(name);
        match std::fs::symlink_metadata(&file) {
            Ok(meta) => {
                meta.permissions().readonly().hash(&mut hash);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    meta.permissions().mode().hash(&mut hash);
                }
                if meta.file_type().is_symlink() {
                    std::fs::read_link(&file)?.hash(&mut hash);
                } else if meta.is_file() {
                    use std::io::Read;
                    let mut file = File::open(file)?;
                    let mut buffer = [0; 65536];
                    loop {
                        let count = file.read(&mut buffer)?;
                        if count == 0 {
                            break;
                        }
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
    /// Keep a manual request in the existing Git quiet-period record until
    /// submission succeeds. Zero is an expired deadline across process restarts.
    pub fn request_now(path: &str, scope: &str) -> Result<()> {
        Self::save_identity(&Self::saved_path(path, scope)?, 0, 0)
    }

    pub fn finish_request(&mut self, path: &str, scope: &str) -> Result<()> {
        if self.reported_due_ms == Some(0) {
            self.observe_saved(path, scope, None, std::time::Instant::now(), 0)?;
        }
        Ok(())
    }
    fn saved_path(path: &str, scope: &str) -> Result<PathBuf> {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        scope.hash(&mut hash);
        Ok(Path::new(path).join(git(
            Path::new(path),
            &[
                "rev-parse",
                "--git-path",
                &format!("factory-sync-quiet-{:x}", hash.finish()),
            ],
        )?))
    }

    fn save_identity(path: &Path, fingerprint: u64, due: u64) -> Result<()> {
        use std::io::Write;
        let mut temp =
            tempfile::NamedTempFile::new_in(path.parent().context("Git directory missing")?)?;
        writeln!(temp, "{fingerprint} {due}")?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    /// Committing our snapshot changes HEAD/index, not the user's contents.
    /// Keep an expired automatic deadline across a crash before upload.
    pub fn committed(&mut self, path: &str, scope: &str, fingerprint: u64) -> Result<()> {
        if let Some(due) = self.reported_due_ms {
            Self::save_identity(&Self::saved_path(path, scope)?, fingerprint, due)?;
            self.observed = Some(fingerprint);
        }
        Ok(())
    }

    /// Persist the content identity and wall-clock deadline, not event counts.
    /// Restarting a worker must not extend an unchanged checkout's quiet period.
    pub fn observe_saved(
        &mut self,
        path: &str,
        scope: &str,
        fingerprint: Option<u64>,
        now: std::time::Instant,
        unix_ms: u64,
    ) -> Result<()> {
        let file = Self::saved_path(path, scope)?;
        let previous = match std::fs::read_to_string(&file) {
            Ok(text) => {
                let (identity, due) = text
                    .trim()
                    .split_once(' ')
                    .context("Gespeicherte Sync-Ruhefrist ist beschädigt")?;
                Some((identity.parse::<u64>()?, due.parse::<u64>()?))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if let Some(identity) = fingerprint {
            let due = previous
                .filter(|(old, due)| *old == identity || *due == 0)
                .map(|(_, due)| due)
                .unwrap_or_else(|| unix_ms.saturating_add(300_000));
            self.observed = fingerprint;
            self.due = Some(now + std::time::Duration::from_millis(due.saturating_sub(unix_ms)));
            self.reported_due_ms = Some(due);
            if previous != Some((identity, due)) {
                Self::save_identity(&file, identity, due)?;
            }
        } else {
            self.observe(None, now);
            match std::fs::remove_file(file) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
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

    pub fn wake_at(&self) -> Option<std::time::Instant> {
        self.due
    }

    pub fn deadline_ms(
        &mut self,
        now: std::time::Instant,
        unix_ms: u64,
        force: bool,
    ) -> Option<u64> {
        let due = self.deadline(now, force)?;
        // Keep the published deadline stable. Recomputing wall time on every
        // observation would emit project.sync events for millisecond jitter.
        Some(*self.reported_due_ms.get_or_insert_with(|| {
            unix_ms.saturating_add(due.duration_since(now).as_millis() as u64)
        }))
    }
}

pub fn checked_copy(path: &str, head: &str) -> Result<PathBuf> {
    ensure!(valid_git_oid(head), "Bestätigter Factory-Commit fehlt");
    let path = Path::new(path);
    ensure!(path.is_absolute(), "Ein absoluter Pfad ist erforderlich");
    let path = path.canonicalize()?;
    ensure!(
        Path::new(&git(&path, &["rev-parse", "--show-toplevel"])?).canonicalize()? == path,
        "Pfad ist nicht die Wurzel der Arbeitskopie"
    );
    git(&path, &["merge-base", head, "HEAD"])
        .context("Factory-Stand zuerst in die Arbeitskopie holen")?;
    Ok(path)
}

/// Initialize only an empty directory. Existing files or another repository are
/// never replaced, reset, stashed, cleaned or force-checked-out.
pub fn prepare(path: &str, branch: &str) -> Result<()> {
    let path = Path::new(path);
    ensure!(path.is_absolute(), "Ein absoluter Pfad ist erforderlich");
    if !path.exists() {
        std::fs::create_dir_all(path)?;
    }
    if std::fs::read_dir(path)?.next().is_none() {
        git(path, &["init", "-b", branch])?;
    }
    ensure!(
        Path::new(&git(path, &["rev-parse", "--show-toplevel"])?).canonicalize()?
            == path.canonicalize()?,
        "Pfad ist nicht die Wurzel der Arbeitskopie"
    );
    Ok(())
}

/// Explicit folder import may initialize a populated directory, but never
/// replaces Git metadata, switches branches, or overwrites working files.
pub fn prepare_import(path: &str, branch: &str) -> Result<()> {
    let root = Path::new(path);
    ensure!(
        root.is_absolute() && root.is_dir(),
        "Import requires an existing absolute directory"
    );
    match std::fs::symlink_metadata(root.join(".git")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            git(root, &["init", "-b", branch])?;
        }
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    ensure!(
        Path::new(&git(root, &["rev-parse", "--show-toplevel"])?).canonicalize()?
            == root.canonicalize()?,
        "Import path must be the repository root"
    );
    Ok(())
}

/// Attach only a new Factory's empty root commit to the imported history.
/// The synthetic merge keeps the exact local tree, index, working files,
/// existing commits, branch name and remotes. Later passes are a no-op.
pub fn attach_import_base(path: &str, head: &str) -> Result<()> {
    ensure!(valid_git_oid(head), "Invalid Factory commit");
    let root = Path::new(path);
    let branch = update_branch(path)?;
    ensure!(
        branch.starts_with("refs/heads/"),
        "Import requires a local branch"
    );
    let old = current(path)?;
    if old
        .as_deref()
        .is_some_and(|old| git(root, &["merge-base", old, head]).is_ok())
    {
        return Ok(());
    }
    ensure!(
        git(root, &["ls-tree", head])?.is_empty()
            && git(root, &["rev-list", "--parents", "-n", "1", head])?
                .split_whitespace()
                .count()
                == 1,
        "Existing Factory content cannot be replaced by a folder import"
    );
    let commit = if let Some(old) = &old {
        let tree = git(root, &["rev-parse", &format!("{old}^{{tree}}")])?;
        git(
            root,
            &[
                "-c",
                "user.name=YoloForge",
                "-c",
                "user.email=desktop@yoloforge.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit-tree",
                &tree,
                "-p",
                old,
                "-p",
                head,
                "-m",
                "Import local project into Factory",
            ],
        )?
    } else {
        head.to_owned()
    };
    git(
        root,
        &[
            "update-ref",
            &branch,
            &commit,
            old.as_deref().unwrap_or(&"0".repeat(head.len())),
        ],
    )?;
    Ok(())
}

pub fn current(path: &str) -> Result<Option<String>> {
    let root = Path::new(path);
    ensure!(
        Path::new(&git(root, &["rev-parse", "--show-toplevel"])?).canonicalize()?
            == root.canonicalize()?,
        "Pfad ist nicht die Wurzel der Arbeitskopie"
    );
    Ok(git(root, &["rev-parse", "--verify", "HEAD"])
        .ok()
        .filter(|oid| valid_git_oid(oid)))
}

pub struct CheckoutLock {
    file: File,
    path: PathBuf,
}

impl CheckoutLock {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for CheckoutLock {
    fn drop(&mut self) {
        // On Unix a concurrent fork can retain this open file description until
        // exec, even with close-on-exec. Release ownership before closing our fd.
        let _ = self.file.unlock();
    }
}

pub fn lock(path: &str) -> Result<CheckoutLock> {
    try_lock(path)?.context("Eine andere Aktion bearbeitet diese lokale Kopie")
}

/// A held lock is normal while another operation uses this checkout.
pub fn try_lock(path: &str) -> Result<Option<CheckoutLock>> {
    let root = Path::new(path);
    let raw = git(
        root,
        &["rev-parse", "--git-path", "factory-local-sync.lock"],
    )?;
    let raw = Path::new(&raw);
    let path = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(CheckoutLock {
            file,
            path: root.to_path_buf(),
        })),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => {
            Err(error).context("Git-Sperre konnte nicht gesetzt werden")
        }
    }
}

pub fn local_phase(path: &str, head: &str) -> Result<(Option<String>, TargetPhase, Option<u64>)> {
    let current = current(path)?;
    let fingerprint = changes(path)?;
    let phase = if fingerprint.is_some() {
        TargetPhase::LocalChanges
    } else if current.as_deref() == Some(head) {
        TargetPhase::Current
    } else {
        TargetPhase::Waiting
    };
    Ok((current, phase, fingerprint))
}

/// Include unpublished commits as well as dirty contents, but not a clean
/// checkout merely waiting to fast-forward to the Factory.
pub fn pending_contents(path: &str, head: &str, scope: &str) -> Result<Option<u64>> {
    Ok(observe_contents(path, head, scope)?.pending)
}

pub struct Contents {
    pub current: Option<String>,
    pub dirty: bool,
    pub pending: Option<u64>,
}

/// One content observation per decision; callers must reobserve after writes,
/// not rehash the same checkout for adjacent branches of the same decision.
pub fn observe_contents(path: &str, head: &str, scope: &str) -> Result<Contents> {
    use std::hash::{Hash, Hasher};
    let dirty = changes(path)?;
    let current = current(path)?;
    let unpublished = if let Some(oid) = current.as_deref().filter(|oid| *oid != head) {
        !awaiting_integration(path, head, Some(oid), scope)?
            && !is_ancestor(Path::new(path), oid, head)?
    } else {
        false
    };
    if dirty.is_none() && !unpublished {
        return Ok(Contents {
            current,
            dirty: false,
            pending: None,
        });
    }
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    // The automatic submission deadline follows local edits only. Moving
    // the base to another approved Factory head is not a new local edit.
    current.as_deref().filter(|_| unpublished).hash(&mut hash);
    dirty.hash(&mut hash);
    Ok(Contents {
        current,
        dirty: dirty.is_some(),
        pending: Some(hash.finish()),
    })
}

pub fn contains(path: &str, head: &str) -> bool {
    valid_git_oid(head)
        && git(Path::new(path), &["cat-file", "-t", head]).is_ok_and(|kind| kind == "commit")
}

pub fn import(path: &str, head: &str, repository: &Path) -> Result<()> {
    ensure!(valid_git_oid(head), "Ungültiger Factory-Stand");
    let root = Path::new(path);
    current(path)?;
    // Canonical Windows paths use \\?\C:\...; Git fetch would interpret the
    // drive colon as a remote separator without Git-compatible path syntax.
    let repository = super::git_path(repository)?;
    git(
        root,
        &[
            "-c",
            "protocol.file.allow=always",
            "fetch",
            "--no-tags",
            "--no-write-fetch-head",
            "--",
            repository.as_ref(),
            &format!("refs/factory/commits/{head}:refs/factory/confirmed"),
        ],
    )?;
    Ok(())
}

pub fn apply(path: &str, head: &str, repository: &Path) -> Result<(Option<String>, TargetPhase)> {
    import(path, head, repository)?;
    advance(path, head)
}

pub fn advance(path: &str, head: &str) -> Result<(Option<String>, TargetPhase)> {
    advance_checkout(path, head, false)
}

pub fn advance_runner(path: &str, head: &str) -> Result<(Option<String>, TargetPhase)> {
    advance_checkout(path, head, true)
}

/// Let Git's two-tree checkout keep unrelated index/worktree changes and
/// reject overlaps. Never stash or stage files belonging to another writer.
pub fn advance_during_edits(path: &str, head: &str, detached: bool) -> Result<bool> {
    ensure!(valid_git_oid(head), "Ungültiger Factory-Stand");
    let root = Path::new(path);
    let Some(old) = current(path)? else {
        return Ok(false);
    };
    if old == head || !is_ancestor(root, &old, head)? {
        return Ok(false);
    }
    // Even --dry-run takes the index lock. Use the same safe recovery as merge.
    super::checkout_lock::recover(root)
        .context("Git-Schreibzugriff blockiert (git read-tree --dry-run)")?;
    // Let Git's own two-tree checkout check the index, untracked files and
    // worktree. Overlap leaves the existing submission deadline in charge.
    let check = git_output(root, &["read-tree", "--dry-run", "-m", "-u", "HEAD", head])?;
    if !check.status.success() {
        let detail = String::from_utf8_lossy(&check.stderr);
        if detail.contains("not uptodate")
            || detail.contains("would be overwritten")
            || detail.contains("would be removed")
            || detail.contains("would be lost")
        {
            return Ok(false);
        }
        anyhow::bail!("Git read-tree --dry-run: {}", detail.trim());
    }
    fast_forward(path, head, detached)
}

pub fn fast_forward(path: &str, head: &str, detached: bool) -> Result<bool> {
    ensure!(valid_git_oid(head), "Ungültiger Factory-Stand");
    let root = Path::new(path);
    let Some(old) = current(path)? else {
        return Ok(false);
    };
    if old == head || !is_ancestor(root, &old, head)? {
        return Ok(false);
    }
    checkout_reference(path, detached)?;
    super::checkout_lock::recover(root)
        .context("Git-Schreibzugriff blockiert (git merge --ff-only)")?;
    git(
        root,
        &[
            "merge",
            "--ff-only",
            "--no-autostash",
            "--no-edit",
            "--no-overwrite-ignore",
            head,
        ],
    )?;
    ensure!(
        current(path)?.as_deref() == Some(head),
        "Lokaler Stand wurde nicht bestätigt"
    );
    Ok(true)
}

fn advance_checkout(
    path: &str,
    head: &str,
    detached: bool,
) -> Result<(Option<String>, TargetPhase)> {
    ensure!(valid_git_oid(head), "Ungültiger Factory-Stand");
    let root = Path::new(path);
    let old = current(path)?;
    if has_project_changes(root)? {
        return Ok((old, TargetPhase::LocalChanges));
    }
    let branch = checkout_reference(path, detached)?;
    if let Some(old) = &old {
        if old == head {
            return Ok((Some(old.clone()), TargetPhase::Current));
        }
        if !fast_forward(path, head, detached)? {
            return Ok((Some(old.clone()), TargetPhase::LocalChanges));
        }
    } else {
        ensure!(
            branch.starts_with("refs/heads/"),
            "Ungültiger lokaler Branch"
        );
        // An unborn repository can still contain ignored files. Do not let an
        // initial checkout overwrite those either.
        if std::fs::read_dir(root)?.any(|entry| entry.map_or(true, |e| e.file_name() != ".git")) {
            return Ok((None, TargetPhase::LocalChanges));
        }
        super::checkout_lock::recover(root)
            .context("Git-Schreibzugriff blockiert (git read-tree -m -u)")?;
        git(root, &["read-tree", "-m", "-u", head])?;
        git(
            root,
            &["update-ref", &branch, head, &"0".repeat(head.len())],
        )?;
    }
    let applied = current(path)?;
    ensure!(
        applied.as_deref() == Some(head),
        "Lokaler Stand wurde nicht bestätigt"
    );
    Ok((applied, TargetPhase::Current))
}

fn update_branch(path: &str) -> Result<String> {
    checkout_reference(path, false)
}

fn checkout_reference(path: &str, detached: bool) -> Result<String> {
    let root = Path::new(path);
    // Ongoing Git operations and detached heads are not ours to finish.
    let branch = match git(root, &["symbolic-ref", "--quiet", "HEAD"]) {
        Ok(branch) => branch,
        Err(_) if detached && current(path)?.is_some() => "HEAD".into(),
        Err(error) => return Err(error).context("Arbeitskopie hat keinen ausgecheckten Branch"),
    };
    for operation in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
    ] {
        let marker = git(root, &["rev-parse", "--git-path", operation])?;
        let marker = Path::new(&marker);
        ensure!(
            !if marker.is_absolute() {
                marker.exists()
            } else {
                root.join(marker).exists()
            },
            "Lokalen Git-Vorgang zuerst abschließen"
        );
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
    let root = checked_copy(path, head)?;
    checkout_reference(path, detached)?;
    if has_project_changes(&root)? {
        super::checkout_lock::recover(&root)
            .context("Git-Schreibzugriff blockiert (git add --all -- .)")?;
        git(&root, &["add", "--all", "--", ".", EXCLUDE_INPUTS])?;
        // Edits can be reverted between observation and staging. Never create
        // an empty commit; edits arriving after staging remain in the worktree.
        if !git(
            &root,
            &["diff", "--cached", "--name-only", "--", ".", EXCLUDE_INPUTS],
        )?
        .is_empty()
        {
            let mut args = vec![
                "-c",
                "user.name=YoloForge",
                "-c",
                "user.email=desktop@yoloforge.invalid",
                "commit",
                "-m",
                "Submit local changes to Factory",
            ];
            if !git(
                &root,
                &["diff", "--cached", "--name-only", "--", ".factory-inputs"],
            )?
            .is_empty()
            {
                args.extend(["--only", "--", ".", EXCLUDE_INPUTS]);
            }
            git(&root, &args)?;
        }
    }
    let oid = git(&root, &["rev-parse", "HEAD"])?;
    ensure!(valid_git_oid(&oid), "Kein lokaler Commit vorhanden");
    Ok(oid)
}

/// A durable upload receipt, scoped to this Factory project and desktop.
pub fn submitted(path: &str, scope: &str) -> Result<Option<String>> {
    ensure!(
        scope
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'/'),
        "Ungültiger Sync-Scope"
    );
    Ok(git(
        Path::new(path),
        &[
            "rev-parse",
            "--verify",
            &format!("refs/factory/local-submitted/{scope}"),
        ],
    )
    .ok())
}

pub fn acknowledge_submission(path: &str, scope: &str, oid: &str) -> Result<()> {
    submitted(path, scope)?;
    ensure!(valid_git_oid(oid), "Ungültiger lokaler Commit");
    git(
        Path::new(path),
        &[
            "update-ref",
            &format!("refs/factory/local-submitted/{scope}"),
            oid,
        ],
    )?;
    Ok(())
}

/// A clean, uploaded tip has nothing left to transfer until the Factory
/// includes it. A missing Factory head must first be downloaded for this check.
pub fn awaiting_integration(
    path: &str,
    head: &str,
    commit: Option<&str>,
    scope: &str,
) -> Result<bool> {
    let Some(commit) = commit.filter(|commit| *commit != head) else {
        return Ok(false);
    };
    Ok(submitted(path, scope)?.as_deref() == Some(commit)
        && contains(path, head)
        && !is_ancestor(Path::new(path), commit, head)?)
}

#[cfg(test)]
#[path = "../tests/unit/checkout/tests.rs"]
mod tests;
