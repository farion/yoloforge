//! Finder and Dock start apps with launchd's minimal PATH, so local runners
//! would miss tools such as `claude` in ~/.local/bin or Homebrew.
use std::time::{Duration, Instant};

const MARKER: &str = "__YOLOFORGE_PATH__";

/// Must run before any other thread starts, because it changes the process environment.
#[cfg(target_os = "macos")]
pub(crate) fn adopt() {
    if std::env::var_os("TERM").is_some() {
        return;
    }
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/zsh".into());
    match login_path(&shell, Duration::from_secs(5)) {
        Some(path) => std::env::set_var("PATH", path),
        None => eprintln!("Login-Shell-PATH nicht ermittelt; lokale Runner nutzen den PATH von macOS"),
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn login_path(shell: &std::ffi::OsStr, timeout: Duration) -> Option<String> {
    use std::{io::Read, process::{Command, Stdio}};
    // A file instead of a pipe: startup files may start background jobs that keep a pipe open.
    let file = tempfile::NamedTempFile::new().ok()?;
    let mut command = Command::new(shell);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .args(["-ilc", &format!("printf '{MARKER}%s{MARKER}' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(file.as_file().try_clone().ok()?)
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            #[cfg(unix)]
            unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut output = Vec::new();
    // Own file position and a fixed length, because a background job may still be writing.
    let length = file.as_file().metadata().ok()?.len();
    file.reopen().ok()?.take(length).read_to_end(&mut output).ok()?;
    extract(&String::from_utf8_lossy(&output))
}

fn extract(output: &str) -> Option<String> {
    let (_, rest) = output.split_once(MARKER)?;
    let (path, _) = rest.split_once(MARKER)?;
    (!path.is_empty()).then(|| path.to_owned())
}

#[test]
fn extract_ignores_shell_startup_output() {
    assert_eq!(extract(&format!("motd\n{MARKER}/a:/b{MARKER}\n")).as_deref(), Some("/a:/b"));
    assert_eq!(extract(&format!("{MARKER}{MARKER}")), None);
    assert_eq!(extract("no marker"), None);
}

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
    let ok = shell("ok", &format!("echo banner; printf '{MARKER}/opt/x:/usr/bin{MARKER}'"));
    assert_eq!(login_path(ok.as_os_str(), Duration::from_secs(5)).as_deref(), Some("/opt/x:/usr/bin"));
    let noisy = shell("noisy", &format!(
        "yes & echo $! > '{0}/job'; head -c 200000 /dev/zero; printf '\\377{MARKER}/opt/x{MARKER}'",
        dir.path().display(),
    ));
    let started = Instant::now();
    assert_eq!(login_path(noisy.as_os_str(), Duration::from_secs(5)).as_deref(), Some("/opt/x"));
    let job = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap().trim().parse::<i32>().unwrap();
    unsafe { libc::kill(job("job"), libc::SIGKILL) };
    let hang = shell("hang", &format!("sleep 30 & echo $! > '{}/child'; wait", dir.path().display()));
    assert_eq!(login_path(hang.as_os_str(), Duration::from_secs(1)), None);
    assert!(started.elapsed() < Duration::from_secs(10));
    let gone = || unsafe { libc::kill(job("child"), 0) } != 0;
    while !gone() && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(gone());
}
