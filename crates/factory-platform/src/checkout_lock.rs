//! Recovery of abandoned Git index locks, never based on age alone.
use anyhow::{ensure, Context, Result};
use std::{fs, path::Path, time::{Duration, SystemTime}};

const GRACE: Duration = Duration::from_secs(60);

pub(super) fn recover(root: &Path) -> Result<()> {
    recover_with(root, recover_idle)
}

fn recover_with(root: &Path, idle: impl FnOnce(&Path, &fs::Metadata) -> Result<()>) -> Result<()> {
    let raw = super::checkout::git(root, &["rev-parse", "--git-path", "index.lock"])?;
    let path = root.join(raw);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    ensure!(metadata.is_file(), "Git-Indexsperre ist keine reguläre Datei: {}", path.display());
    ensure!(SystemTime::now().duration_since(metadata.modified()?).unwrap_or_default() >= GRACE,
        "Git-Indexsperre ist noch frisch; automatischer Wiederholungsversuch folgt: {}", path.display());
    idle(&path, &metadata)
}

#[cfg(target_os = "linux")]
fn recover_idle(path: &Path, metadata: &fs::Metadata) -> Result<()> {
    // Git keeps its index lock open while writing. Also check Git processes:
    // commit can close the descriptor before renaming the lock over the index.
    // Inspection failure must never authorize removal.
    inspect_processes(Path::new("/proc"), metadata)
        .context("Git-Indexsperre bleibt erhalten; Prüfung laufender Prozesse fehlgeschlagen")?;
    remove_same_file(path, metadata)
}

#[cfg(not(target_os = "linux"))]
fn recover_idle(path: &Path, _: &fs::Metadata) -> Result<()> {
    anyhow::bail!("Git-Indexsperre verhindert den Sync; laufenden Git-Vorgang abschließen: {}", path.display())
}

#[cfg(target_os = "linux")]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.is_file() && a.dev() == b.dev() && a.ino() == b.ino()
        && a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

#[cfg(target_os = "linux")]
fn remove_same_file(path: &Path, original: &fs::Metadata) -> Result<()> {
    use std::{os::{fd::AsRawFd, unix::fs::OpenOptionsExt}, io};
    let file = fs::OpenOptions::new().read(true).write(true)
        .custom_flags(libc::O_NOFOLLOW).open(path)?;
    ensure!(same_file(&file.metadata()?, original), "Git-Indexsperre wurde während der Prüfung ersetzt");
    // A kernel write lease excludes *all* open descriptors, including other
    // users and embedded Git libraries that process-name inspection cannot see.
    // Disable lease-break signals: this very short lease is released below.
    // If the filesystem cannot provide this guarantee, preserve the lock.
    let fd = file.as_raw_fd();
    ensure!(unsafe { libc::fcntl(fd, libc::F_SETOWN, 0) } != -1,
        "Git-Indexsperre kann nicht sicher geprüft werden: {}", io::Error::last_os_error());
    ensure!(unsafe { libc::fcntl(fd, libc::F_SETLEASE, libc::F_WRLCK) } != -1,
        "Git-Indexsperre ist noch geöffnet oder das Dateisystem unterstützt keine sichere Freigabe: {}",
        io::Error::last_os_error());
    struct Lease(fs::File);
    impl Drop for Lease {
        fn drop(&mut self) {
            unsafe { libc::fcntl(self.0.as_raw_fd(), libc::F_SETLEASE, libc::F_UNLCK); }
        }
    }
    let _lease = Lease(file);
    let current = fs::symlink_metadata(path)?;
    ensure!(same_file(&current, original), "Git-Indexsperre wurde während der Prüfung verändert; Wiederholung folgt");
    fs::remove_file(path)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn inspect_processes(proc: &Path, lock: &fs::Metadata) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    for process in fs::read_dir(proc)? {
        let process = process?;
        if !process.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) { continue; }
        let directory = process.path();
        let inspect = || -> Result<()> {
            let name = fs::read_to_string(directory.join("comm"))?;
            let name = name.trim();
            ensure!(name != "git" && !name.starts_with("git-"),
                "Git-Prozess {} läuft noch; automatische Wiederholung folgt", process.file_name().to_string_lossy());
            // Other users cannot normally inspect this account's private index.
            // Their Git processes are still checked above, including root.
            if process.metadata()?.uid() != lock.uid() { return Ok(()); }
            for fd in fs::read_dir(directory.join("fd"))? {
                let fd = fd?;
                match fs::metadata(fd.path()) {
                    Ok(open) => ensure!(open.dev() != lock.dev() || open.ino() != lock.ino(),
                        "Ein laufender Prozess verwendet die Git-Indexsperre; automatische Wiederholung folgt"),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
                    Err(error) => return Err(error.into()),
                }
            }
            Ok(())
        };
        if let Err(error) = inspect() {
            // Processes may disappear during inspection, but permission errors
            // and live processes with missing inspection data are not safe.
            if !directory.try_exists()? { continue; }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn process(proc: &Path, name: &str) -> std::path::PathBuf {
        let path = proc.join("123");
        fs::create_dir_all(path.join("fd")).unwrap();
        fs::write(path.join("comm"), name).unwrap();
        path
    }

    #[test]
    fn recovery_requires_no_git_process_and_no_open_lock_descriptor() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("index.lock");
        fs::write(&lock, "interrupted index write").unwrap();
        let metadata = fs::metadata(&lock).unwrap();
        let proc = dir.path().join("proc");
        let pid = process(&proc, "git\n");
        assert!(inspect_processes(&proc, &metadata).is_err());
        fs::write(pid.join("comm"), "editor\n").unwrap();
        std::os::unix::fs::symlink(&lock, pid.join("fd/4")).unwrap();
        assert!(inspect_processes(&proc, &metadata).is_err());
        fs::remove_file(pid.join("fd/4")).unwrap();
        inspect_processes(&proc, &metadata).unwrap();
        remove_same_file(&lock, &metadata).unwrap();
        assert!(!lock.exists());
    }

    #[test]
    fn incomplete_inspection_or_replaced_lock_never_authorizes_removal() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("index.lock");
        fs::write(&lock, "old").unwrap();
        let metadata = fs::metadata(&lock).unwrap();
        let proc = dir.path().join("proc");
        let pid = process(&proc, "editor\n");
        fs::remove_dir(pid.join("fd")).unwrap();
        assert!(inspect_processes(&proc, &metadata).is_err());
        let replacement = dir.path().join("replacement");
        fs::write(&replacement, "new owner").unwrap();
        fs::rename(replacement, &lock).unwrap();
        assert!(remove_same_file(&lock, &metadata).is_err());
        assert_eq!(fs::read_to_string(lock).unwrap(), "new owner");
    }

    #[test]
    fn kernel_check_preserves_open_locks_even_without_a_git_process() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("index.lock");
        fs::write(&lock, "embedded Git writer").unwrap();
        let metadata = fs::metadata(&lock).unwrap();
        let open = fs::File::open(&lock).unwrap();
        assert!(remove_same_file(&lock, &metadata).is_err());
        assert!(lock.exists());
        drop(open);
        remove_same_file(&lock, &metadata).unwrap();
    }

    #[test]
    fn fresh_lock_is_preserved_without_blocking_read_only_observation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        crate::checkout::prepare(path, "main").unwrap();
        let lock = dir.path().join(".git/index.lock");
        fs::write(&lock, "fresh").unwrap();
        assert!(recover(dir.path()).unwrap_err().to_string().contains("noch frisch"));
        assert_eq!(fs::read_to_string(&lock).unwrap(), "fresh");
        assert!(crate::checkout::try_lock(path).unwrap().is_some());
        assert!(crate::checkout::changes(path).unwrap().is_none());
    }

    #[test]
    fn abandoned_lock_recovery_preserves_index_and_working_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        crate::checkout::prepare(path, "main").unwrap();
        fs::write(dir.path().join("file"), "staged contents").unwrap();
        crate::checkout::git(dir.path(), &["add", "file"]).unwrap();
        fs::write(dir.path().join("file"), "later working contents").unwrap();
        let index = fs::read(dir.path().join(".git/index")).unwrap();
        let lock = dir.path().join(".git/index.lock");
        fs::write(&lock, "interrupted Git write").unwrap();
        fs::File::options().write(true).open(&lock).unwrap().set_times(
            fs::FileTimes::new().set_modified(SystemTime::now() - GRACE * 2)).unwrap();
        let proc = dir.path().join("proc");
        process(&proc, "editor\n");
        recover_with(dir.path(), |path, metadata| {
            inspect_processes(&proc, metadata)?;
            remove_same_file(path, metadata)
        }).unwrap();
        assert!(!lock.exists());
        assert_eq!(fs::read(dir.path().join(".git/index")).unwrap(), index);
        assert_eq!(fs::read_to_string(dir.path().join("file")).unwrap(), "later working contents");
        // The original failure is gone: staging works again without a reset.
        crate::checkout::git(dir.path(), &["add", "file"]).unwrap();
    }
}
