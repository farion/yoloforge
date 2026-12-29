#[cfg(unix)]
#[test]
fn login_path_reads_the_shell_path_and_gives_up_on_a_hanging_shell() {
    let dir = tempfile::tempdir().unwrap();
    let shell = |name: &str, body: &str| {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let ok = shell(
        "ok",
        &format!("echo banner; printf '{MARKER}/opt/x:/usr/bin{MARKER}'"),
    );
    assert_eq!(
        login_path(ok.as_os_str(), Duration::from_secs(5)).as_deref(),
        Some("/opt/x:/usr/bin")
    );
    let oversized = shell(
        "oversized",
        &format!("head -c 1100000 /dev/zero; printf '{MARKER}/opt/x{MARKER}'",),
    );
    assert_eq!(
        login_path(oversized.as_os_str(), Duration::from_secs(5)),
        None
    );
    let noisy = shell("noisy", &format!(
        "head -c 200000 /dev/zero; printf '\\377{MARKER}/opt/x{MARKER}'; (while :; do echo noise; sleep 0.02; done) & echo $! > '{0}/job'",
        dir.path().display(),
    ));
    let started = Instant::now();
    assert_eq!(
        login_path(noisy.as_os_str(), Duration::from_secs(5)).as_deref(),
        Some("/opt/x")
    );
    let job = |name: &str| {
        std::fs::read_to_string(dir.path().join(name))
            .unwrap()
            .trim()
            .parse::<i32>()
            .unwrap()
    };
    let gone = |pid| {
        if unsafe { libc::kill(pid, 0) } != 0 {
            return true;
        }
        // Linux container PID 1 may not reap orphaned zombies promptly.
        #[cfg(target_os = "linux")]
        if std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            stat.rsplit_once(") ")
                .is_some_and(|(_, tail)| tail.starts_with('Z'))
        }) {
            return true;
        }
        false
    };
    let assert_stopped = |pid| {
        // Cleanup on assertion failure as well, so regressions cannot leak jobs.
        struct Cleanup(i32);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                unsafe { libc::kill(self.0, libc::SIGKILL) };
            }
        }
        let _cleanup = Cleanup(pid);
        let deadline = Instant::now() + Duration::from_secs(2);
        // Ask only once per pass: Linux may reap a zombie between the two lookups in gone().
        let mut stopped = gone(pid);
        while !stopped && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            stopped = gone(pid);
        }
        assert!(
            stopped,
            "login shell background process {pid} is still running"
        );
    };
    assert_stopped(job("job"));
    let flood = shell(
        "flood",
        &format!("yes & echo $! > '{}/flood-job'; wait", dir.path().display()),
    );
    assert_eq!(login_path(flood.as_os_str(), Duration::from_secs(5)), None);
    assert_stopped(job("flood-job"));
    let hang = shell(
        "hang",
        &format!(
            "sleep 30 & echo $! > '{}/child'; wait",
            dir.path().display()
        ),
    );
    assert_eq!(login_path(hang.as_os_str(), Duration::from_secs(1)), None);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_stopped(job("child"));
}
