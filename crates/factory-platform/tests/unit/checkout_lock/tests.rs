use super::*;

/// File leases observe the entire process file table, not a test thread.
/// Concurrent Command::spawn can copy even CLOEXEC descriptors into a child
/// until exec completes. Run the existing libtest case in its own process,
/// so unrelated tests cannot retain its probe/lease descriptors. The outer
/// suite remains parallel; all safety assertions run unchanged in the child.
fn in_own_process(name: &str) -> bool {
    const CHILD: &str = "YOLOFORGE_INDEX_LEASE_TEST";
    if std::env::var(CHILD).as_deref() == Ok(name) {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("checkout_lock::tests::{name}"),
            "--nocapture",
        ])
        .env(CHILD, name)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed; 0 failed;"),
        "Isolated lease fixture {name} failed: {}\n{stdout}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

fn process(proc: &Path, name: &str) -> std::path::PathBuf {
    let path = proc.join("123");
    fs::create_dir_all(path.join("fd")).unwrap();
    fs::write(path.join("comm"), name).unwrap();
    fs::write(
        path.join("status"),
        "Name:\tprocess\nState:\tS (sleeping)\n",
    )
    .unwrap();
    path
}

#[test]
fn recovery_requires_no_git_process_and_no_open_lock_descriptor() {
    if !in_own_process("recovery_requires_no_git_process_and_no_open_lock_descriptor") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("index.lock");
    fs::write(&lock, "interrupted index write").unwrap();
    let metadata = fs::metadata(&lock).unwrap();
    let proc = dir.path().join("proc");
    let pid = process(&proc, "git\n");
    assert!(inspect_processes(&proc).is_err());
    fs::write(pid.join("comm"), "editor\n").unwrap();
    let open = fs::File::open(&lock).unwrap();
    inspect_processes(&proc).unwrap();
    assert!(remove_same_file(&lock, &metadata).is_err());
    assert!(lock.exists());
    drop(open);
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
    fs::remove_file(pid.join("comm")).unwrap();
    assert!(inspect_processes(&proc).is_err());
    let replacement = dir.path().join("replacement");
    fs::write(&replacement, "new owner").unwrap();
    fs::rename(replacement, &lock).unwrap();
    assert!(remove_same_file(&lock, &metadata).is_err());
    assert_eq!(fs::read_to_string(lock).unwrap(), "new owner");
}

#[test]
fn kernel_check_preserves_open_locks_even_without_a_git_process() {
    if !in_own_process("kernel_check_preserves_open_locks_even_without_a_git_process") {
        return;
    }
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
fn kernel_check_preserves_a_cloexec_descriptor_inherited_before_exec() {
    if !in_own_process("kernel_check_preserves_a_cloexec_descriptor_inherited_before_exec") {
        return;
    }
    use std::{
        io,
        os::{fd::AsRawFd, unix::net::UnixStream},
    };

    // The socket closes on every parent exit path, releasing the child
    // without a sleep, scheduling assumption, or leaked process on panic.
    struct Child {
        pid: libc::pid_t,
        release: Option<UnixStream>,
    }
    impl Child {
        fn join(&mut self) -> io::Result<()> {
            self.release.take();
            if self.pid == 0 {
                return Ok(());
            }
            let mut status = 0;
            loop {
                if unsafe { libc::waitpid(self.pid, &mut status, 0) } == self.pid {
                    break;
                }
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
            self.pid = 0;
            if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0 {
                Ok(())
            } else {
                Err(io::Error::other(format!(
                    "Inherited-descriptor child failed: {status}"
                )))
            }
        }
    }
    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.join();
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("index.lock");
    fs::write(&lock, "inherited, not abandoned").unwrap();
    let metadata = fs::metadata(&lock).unwrap();
    let open = fs::File::open(&lock).unwrap();
    assert_ne!(
        unsafe { libc::fcntl(open.as_raw_fd(), libc::F_GETFD) } & libc::FD_CLOEXEC,
        0
    );
    let (release, child) = UnixStream::pair().unwrap();
    let release_fd = release.as_raw_fd();
    let child_fd = child.as_raw_fd();
    // SAFETY: the child performs only async-signal-safe libc calls between
    // fork and _exit. In particular it never allocates or runs destructors.
    let pid = unsafe { libc::fork() };
    assert!(pid >= 0, "fork: {}", io::Error::last_os_error());
    if pid == 0 {
        unsafe {
            libc::close(release_fd);
            let mut byte = 0u8;
            let result = libc::read(child_fd, (&mut byte as *mut u8).cast(), 1);
            libc::_exit(if result >= 0 { 0 } else { 1 });
        }
    }
    let mut process = Child {
        pid,
        release: Some(release),
    };
    drop(child);
    drop(open);
    // The parent's descriptor is closed, but fork has already copied it.
    // CLOEXEC does not close it until the child's successful exec or exit.
    let error = remove_same_file(&lock, &metadata).unwrap_err();
    assert!(error.to_string().contains("noch geöffnet"), "{error:#}");
    assert_eq!(
        fs::read_to_string(&lock).unwrap(),
        "inherited, not abandoned"
    );
    process.join().unwrap();
    remove_same_file(&lock, &metadata).unwrap();
    assert!(!lock.exists());
}

#[test]
fn inaccessible_process_descriptors_do_not_block_kernel_guarded_recovery() {
    if !in_own_process("inaccessible_process_descriptors_do_not_block_kernel_guarded_recovery") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("index.lock");
    fs::write(&lock, "abandoned index write").unwrap();
    let metadata = fs::metadata(&lock).unwrap();
    let proc = dir.path().join("proc");
    let pid = process(&proc, "sandboxed-service\n");
    // Model a procfs policy that denies descriptor enumeration. The kernel
    // lease, not access to another process's descriptors, decides safety.
    fs::remove_dir(pid.join("fd")).unwrap();
    fs::write(pid.join("fd"), "not enumerable").unwrap();
    inspect_processes(&proc).unwrap();
    let open = fs::File::open(&lock).unwrap();
    assert!(remove_same_file(&lock, &metadata).is_err());
    assert!(lock.exists());
    drop(open);
    remove_same_file(&lock, &metadata).unwrap();
    assert!(!lock.exists());
}

#[test]
fn zombie_git_processes_do_not_reserve_an_index_after_exit() {
    if !in_own_process("zombie_git_processes_do_not_reserve_an_index_after_exit") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("index.lock");
    fs::write(&lock, "abandoned index write").unwrap();
    let metadata = fs::metadata(&lock).unwrap();
    let proc = dir.path().join("proc");
    let pid = process(&proc, "git\n");
    for state in ["R (running)", "S (sleeping)", "T (stopped)"] {
        fs::write(pid.join("status"), format!("State:\t{state}\n")).unwrap();
        assert!(inspect_processes(&proc).is_err());
        assert!(lock.exists());
    }
    fs::write(pid.join("status"), "State:\tZ (zombie)\n").unwrap();
    inspect_processes(&proc).unwrap();
    remove_same_file(&lock, &metadata).unwrap();
    assert!(!lock.exists());
    fs::write(pid.join("status"), "Name:\tgit\n").unwrap();
    assert!(inspect_processes(&proc).is_err());
}

#[test]
fn fresh_lock_is_preserved_without_blocking_read_only_observation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    crate::checkout::prepare(path, "main").unwrap();
    let lock = dir.path().join(".git/index.lock");
    fs::write(&lock, "fresh").unwrap();
    assert!(recover(dir.path())
        .unwrap_err()
        .to_string()
        .contains("noch frisch"));
    assert_eq!(fs::read_to_string(&lock).unwrap(), "fresh");
    assert!(crate::checkout::try_lock(path).unwrap().is_some());
    assert!(crate::checkout::changes(path).unwrap().is_none());
}

#[test]
fn abandoned_lock_recovery_preserves_index_and_working_contents() {
    if !in_own_process("abandoned_lock_recovery_preserves_index_and_working_contents") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_str().unwrap();
    crate::checkout::prepare(path, "main").unwrap();
    fs::write(dir.path().join("file"), "staged contents").unwrap();
    crate::checkout::git(dir.path(), &["add", "file"]).unwrap();
    fs::write(dir.path().join("file"), "later working contents").unwrap();
    let index = fs::read(dir.path().join(".git/index")).unwrap();
    let lock = dir.path().join(".git/index.lock");
    fs::write(&lock, "interrupted Git write").unwrap();
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(SystemTime::now() - GRACE * 2))
        .unwrap();
    let proc = dir.path().join("proc");
    process(&proc, "editor\n");
    recover_with(dir.path(), |path, metadata| {
        inspect_processes(&proc)?;
        remove_same_file(path, metadata)
    })
    .unwrap();
    assert!(!lock.exists());
    assert_eq!(fs::read(dir.path().join(".git/index")).unwrap(), index);
    assert_eq!(
        fs::read_to_string(dir.path().join("file")).unwrap(),
        "later working contents"
    );
    // The original failure is gone: staging works again without a reset.
    crate::checkout::git(dir.path(), &["add", "file"]).unwrap();
}
