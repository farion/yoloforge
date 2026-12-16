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
    let mut child = Command::new(shell)
        .args(["-ilc", &format!("printf '{MARKER}%s{MARKER}' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut output = String::new();
    child.stdout.take()?.read_to_string(&mut output).ok()?;
    extract(&output)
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
    let hang = shell("hang", "sleep 30");
    let started = Instant::now();
    assert_eq!(login_path(hang.as_os_str(), Duration::from_millis(200)), None);
    assert!(started.elapsed() < Duration::from_secs(5));
}
