//! The runner owns this OpenCode instance. Never start or discover a user service.
use anyhow::{bail, ensure, Context, Result};
use factory_core::{OpenCodeStatus, RequestId};
use factory_opencode::distribution::{self, VERSION};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

async fn probe_version(mut command: tokio::process::Command, deadline: Duration) -> Result<()> {
    command.arg("--version").kill_on_drop(true);
    let reported = tokio::time::timeout(deadline, command.output()).await
        .with_context(|| format!("OpenCode version probe timed out after {} ms", deadline.as_millis()))?
        .context("OpenCode version probe could not execute")?;
    ensure!(
        reported.status.success()
            && std::str::from_utf8(&reported.stdout)?.trim() == format!("opencode v{VERSION}"),
        "Managed OpenCode requires version {VERSION}"
    );
    Ok(())
}

fn check_loopback_port(port: u16) -> Result<()> {
    std::net::TcpListener::bind(("127.0.0.1", port))
        .with_context(|| format!("Factory-OpenCode kann 127.0.0.1:{port} nicht öffnen (Port belegt oder reserviert)"))?;
    Ok(())
}

pub(crate) struct ManagedChild {
    child: Option<tokio::process::Child>,
    #[cfg(target_os = "linux")]
    adopted: Option<(PathBuf, String)>,
    #[cfg(windows)]
    _job: factory_platform::child_job::ChildJob,
}

impl ManagedChild {
    pub fn try_wait(&mut self) -> std::io::Result<Option<String>> {
        if let Some(child) = &mut self.child {
            return child.try_wait().map(|status| status.map(|status| status.to_string()));
        }
        #[cfg(target_os = "linux")]
        if let Some((path, identity)) = &self.adopted {
            match fs::read_to_string(path) {
                Ok(stat) => {
                    let current = process_start_identity(&stat).ok_or_else(||
                        std::io::Error::other("Factory-OpenCode-Prozessidentität ist nicht lesbar"))?;
                    let zombie = stat.rsplit_once(") ").is_some_and(|(_, tail)| tail.starts_with("Z "));
                    return Ok((current != identity || zombie)
                        .then(|| "adopted process ended or identity changed".into()));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound =>
                    return Ok(Some("adopted process ended".into())),
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::other("Factory-OpenCode-Prozessidentität fehlt"))
    }
}

#[cfg(target_os = "linux")]
fn process_start_identity(stat: &str) -> Option<&str> {
    // comm can contain spaces and parentheses. Field 22 is the start time.
    stat.rsplit_once(") ")?.1.split_whitespace().nth(19)
}

#[cfg(target_os = "linux")]
#[test]
fn adopted_process_identity_uses_start_time_not_pid_or_name() {
    let tail = (5..=21).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
    let stat = format!("123 (opencode (worker)) S 1 {tail} 987654 0");
    assert_eq!(process_start_identity(&stat), Some("987654"));
    assert_eq!(process_start_identity("invalid"), None);
    assert_eq!(process_start_identity("123 (opencode) S 1"), None);
}

#[cfg(target_os = "linux")]
#[test]
fn adopted_process_replacement_requires_death_not_an_unreadable_identity() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("stat");
    let tail = (5..=21).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
    let mut child = ManagedChild { child: None, adopted: Some((path.clone(), "987654".into())) };
    fs::write(&path, format!("123 (opencode) S 1 {tail} 987654 0")).unwrap();
    assert!(child.try_wait().unwrap().is_none());
    fs::write(&path, "invalid observation").unwrap();
    assert!(child.try_wait().is_err(), "An inspection failure does not authorize another process");
    fs::write(&path, format!("123 (opencode) Z 1 {tail} 987654 0")).unwrap();
    assert!(child.try_wait().unwrap().is_some(), "An unreaped orphan is no longer alive");
    fs::write(&path, format!("123 (opencode) S 1 {tail} 987655 0")).unwrap();
    assert!(child.try_wait().unwrap().is_some(), "PID reuse proves the original owner has ended");
    fs::remove_file(&path).unwrap();
    assert!(child.try_wait().unwrap().is_some());
}

#[cfg(unix)]
#[tokio::test]
async fn owned_process_exit_is_observed_and_reaped_before_replacement() {
    let child = tokio::process::Command::new("/bin/sh").args(["-c", "exit 17"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .kill_on_drop(true).spawn().unwrap();
    let mut managed = ManagedChild { child: Some(child), #[cfg(target_os = "linux")] adopted: None };
    let status = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(status) = managed.try_wait().unwrap() { break status; }
            tokio::task::yield_now().await;
        }
    }).await.unwrap();
    assert!(status.contains("17"));
    assert_eq!(managed.try_wait().unwrap(), Some(status), "The reaped owner cannot become alive again");
}

#[cfg(target_os = "linux")]
async fn adopt_running(registration: &Path, binary: &Path, server: &Path, port: u16, replace: bool) -> Result<Option<ManagedChild>> {
    if check_loopback_port(port).is_ok() || !registration.is_file() {
        return Ok(None);
    }
    factory_platform::ensure_private(registration)?;
    let descriptor: Value = serde_json::from_slice(&fs::read(registration)?)?;
    ensure!(descriptor["url"] == format!("http://127.0.0.1:{port}"),
        "Gespeicherter OpenCode-Endpunkt passt nicht zum Runner-Port");
    let expected = binary.canonicalize()?;
    let port = port.to_string();
    for entry in fs::read_dir("/proc")?.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<libc::pid_t>() else { continue; };
        if pid <= 0 { continue; }
        let process = entry.path();
        if fs::read_link(process.join("exe")).ok().as_ref() != Some(&expected) { continue; }
        let Ok(cmdline) = fs::read(process.join("cmdline")) else { continue; };
        let args = cmdline.split(|b| *b == 0).filter(|a| !a.is_empty()).collect::<Vec<_>>();
        let expected_arguments = factory_opencode::isolated_runtime::server_arguments(
            server, factory_opencode::isolated_runtime::Scope::Repository, port.parse().expect("validated port"));
        let expected_args = expected_arguments.iter().map(|arg| arg.as_encoded_bytes()).collect::<Vec<_>>();
        let current = args.get(1..) == Some(expected_args.as_slice());
        let legacy_args: [&[u8]; 5] = [b"serve", b"--hostname", b"127.0.0.1", b"--port", port.as_bytes()];
        let legacy = args.get(1..) == Some(legacy_args.as_slice());
        let tail = args.get(args.len().saturating_sub(3)..).unwrap_or_default();
        let previous_isolated = tail.get(1..) == Some([b"repo".as_slice(), port.as_bytes()].as_slice())
            && tail.first().and_then(|path| std::str::from_utf8(path).ok()).is_some_and(|path| {
                let path = Path::new(path);
                path.file_name().is_some_and(|name| name == "server.js")
                    && path.parent().and_then(Path::parent) == registration.parent()
                    && path.parent().and_then(Path::file_name).is_some_and(|name|
                        name.to_string_lossy().starts_with("isolated-server-"))
            });
        if !current && !legacy && !previous_isolated { continue; }
        let stat_path = process.join("stat");
        let stat = fs::read_to_string(&stat_path)?;
        // Only recover orphaned instances; never share another runner's child.
        if stat.rsplit_once(") ").and_then(|(_, s)| s.split_whitespace().nth(1)) != Some("1") {
            continue;
        }
        let identity = process_start_identity(&stat).context("OpenCode-Prozessidentität fehlt")?.to_owned();
        let client = factory_opencode::OpenCodeClient::from_registration(registration)?;
        ensure!(matches!(client.status().await, OpenCodeStatus::Ready { version } if version == VERSION),
            "Zurückgebliebenes Factory-OpenCode antwortet nicht mit der erwarteten Version");
        if !current || replace {
            // Only a verified orphan belonging to this registration is replaced.
            // Never adopt an older process that still discovers ambient config.
            eprintln!("Verwaistes Factory-OpenCode wird mit aktueller Runner-Konfiguration neu gestartet.");
            use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
            // Pin the process before signalling it; never risk a reused PID.
            // SAFETY: pid is positive; pidfd_open takes no pointers.
            let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
            ensure!(fd >= 0, "Verwaistes Factory-OpenCode kann nicht sicher beendet werden: {}",
                std::io::Error::last_os_error());
            // SAFETY: the successful syscall returned an owned descriptor.
            let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
            ensure!(process_start_identity(&fs::read_to_string(&stat_path)?) == Some(identity.as_str()),
                "OpenCode-Prozess wurde während der Prüfung ersetzt");
            // SAFETY: fd pins the verified process; null siginfo means a
            // standard signal without a user-provided siginfo structure.
            ensure!(unsafe { libc::syscall(libc::SYS_pidfd_send_signal,
                fd.as_raw_fd(), libc::SIGTERM, std::ptr::null::<libc::siginfo_t>(), 0) } == 0,
                "Verwaistes Factory-OpenCode konnte nicht beendet werden: {}", std::io::Error::last_os_error());
            tokio::time::timeout(Duration::from_secs(10), async {
                while check_loopback_port(port.parse().expect("validated port")).is_err() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }).await.context("Verwaistes Factory-OpenCode gibt seinen Port nicht frei")?;
            return Ok(None);
        }
        eprintln!("Laufendes Factory-OpenCode auf Port {port} wieder angebunden; Sessions bleiben aktiv.");
        return Ok(Some(ManagedChild { child: None, adopted: Some((stat_path, identity)) }));
    }
    Ok(None)
}

async fn prepare_loopback_port(port: u16, root: &Path, binary: &Path, server: &Path) -> Result<()> {
    if let Err(error) = check_loopback_port(port) {
        #[cfg(windows)]
        if binary.canonicalize()?.starts_with(root) {
            let port_arg = port.to_string();
            let recovered = tokio::task::block_in_place(|| -> Result<bool> {
                let arguments = factory_opencode::isolated_runtime::server_arguments(
                    server, factory_opencode::isolated_runtime::Scope::Repository, port);
                let arguments = arguments.iter().map(|arg| arg.to_str().context("OpenCode server argument is not UTF-8"))
                    .collect::<Result<Vec<_>>>()?;
                if factory_platform::child_job::stop_orphan(
                    binary, &arguments)? {
                    return Ok(true);
                }
                for entry in fs::read_dir(root)? {
                    let entry = entry?;
                    if !entry.file_type()?.is_dir() || !entry.file_name().to_string_lossy().starts_with("isolated-server-") {
                        continue;
                    }
                    let script = entry.path().join("server.js");
                    if script == server { continue; }
                    let arguments = factory_opencode::isolated_runtime::server_arguments(
                        &script, factory_opencode::isolated_runtime::Scope::Repository, port);
                    let arguments = arguments.iter().map(|arg| arg.to_str().context("OpenCode server argument is not UTF-8"))
                        .collect::<Result<Vec<_>>>()?;
                    if factory_platform::child_job::stop_orphan(binary, &arguments)? {
                        return Ok(true);
                    }
                }
                factory_platform::child_job::stop_orphan(
                    binary, &["serve", "--hostname", "127.0.0.1", "--port", &port_arg])
            })?;
            if recovered {
                eprintln!("Zurückgebliebenes Factory-OpenCode auf 127.0.0.1:{port} beendet; verwalteter Neustart läuft.");
                return check_loopback_port(port);
            }
        }
        #[cfg(not(windows))]
        let _ = (root, binary, server);
        return Err(error);
    }
    Ok(())
}

const CONFIGS: &[&str] = &[
    "opencode.json",
    "opencode.jsonc",
    ".opencode.json",
    ".opencode/opencode.json",
    ".opencode/opencode.jsonc",
];

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    binary: Option<PathBuf>,
    port: u16,
    config: Option<PathBuf>,
    model_key_file: Option<PathBuf>,
    claude_agent_config_dir: Option<PathBuf>,
}

fn read_settings(path: &Path) -> Result<Settings> {
    serde_json::from_slice(&fs::read(path)?).context("Invalid managed OpenCode settings")
}

// Model-catalog refreshes must not apply newly saved consent to an existing process.
fn retain_process_consent(settings: &mut Settings, config: &Path) -> Result<()> {
    let active = parse_jsonc(&fs::read(config)?)?;
    let allowed = active["policies"].as_array().and_then(|rules| rules.iter().rev()
        .find(|rule| rule["action"] == "provider.use" && rule["resource"] == "claude-agent"))
        .is_some_and(|rule| rule["effect"] == "allow");
    settings.claude_agent_config_dir = allowed.then(|| active["providers"]["claude-agent"]["settings"]["configDir"]
        .as_str().map(PathBuf::from)).flatten();
    Ok(())
}

pub(crate) fn registration(journal: &Path, runner: factory_core::RunnerId) -> PathBuf {
    journal
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!("opencode-{runner}"))
        .join("registration.json")
}

fn owned_dir(path: &Path) -> Result<PathBuf> {
    factory_platform::private_dir(path)?;
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_dir(),
        "Factory OpenCode-Verzeichnis muss privat sein: {}",
        path.display()
    );
    Ok(path.canonicalize()?)
}

fn replace_private(path: &Path, bytes: &[u8]) -> Result<()> {
    // tempfile's Windows rename uses the supplied path directly. Canonicalize
    // the existing parent to retain the extended-length prefix even when the
    // destination is new (build-cache keys can push it past MAX_PATH).
    let parent = path.parent().context("Missing directory")?.canonicalize()
        .with_context(|| format!("Cannot resolve private file directory: {}", path.display()))?;
    let destination = parent.join(path.file_name().context("Missing private file name")?);
    let mut file = tempfile::NamedTempFile::new_in(&parent)?;
    factory_platform::private_file(file.path())?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(&destination)
        .with_context(|| format!("Cannot replace private file: {}", destination.display()))?;
    Ok(())
}

/// Retain three bounded previous process tails, not an ever-growing append log.
/// Rotation happens only when actually spawning, never when adopting a live process.
fn startup_log(path: &Path) -> Result<fs::File> {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL: u64 = 256 * 1024;
    let previous = |index| path.with_file_name(format!("opencode-startup.{index}.log"));
    for index in (1..=3).rev() {
        let source = if index == 1 { path.to_owned() } else { previous(index - 1) };
        let mut file = match fs::File::open(&source) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        factory_platform::ensure_private(&source)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))?;
        let mut tail = Vec::new();
        file.take(TAIL).read_to_end(&mut tail)?;
        replace_private(&previous(index), &tail)?;
    }
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("Missing log directory")?)?;
    factory_platform::private_file(file.path())?;
    writeln!(file, "Factory OpenCode event=process_start unix_ms={}",
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis())?;
    Ok(file.persist(path)?)
}

fn server_password(registration: &Path, url: &str) -> Result<String> {
    if exists(registration)? {
        factory_platform::ensure_private(registration)?;
        let value: Value = serde_json::from_slice(&fs::read(registration)?)?;
        if value["url"] == url {
            return value["password"].as_str().filter(|password| !password.is_empty())
                .map(str::to_owned).context("Gespeichertes OpenCode-Passwort fehlt");
        }
    }
    Ok(format!("{}{}", RequestId::new(), RequestId::new()))
}

#[test]
fn successor_retains_credentials_so_parallel_live_observers_can_reconnect() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("registration.json");
    let url = "http://127.0.0.1:4096";
    let password = server_password(&path, url).unwrap();
    replace_private(&path, &serde_json::to_vec(&serde_json::json!({"url":url,"password":password})).unwrap()).unwrap();
    assert_eq!(server_password(&path, url).unwrap(), password);
    assert_ne!(server_password(&path, "http://127.0.0.1:4097").unwrap(), password);
    replace_private(&path, br#"{"url":"http://127.0.0.1:4096","password":""}"#).unwrap();
    assert!(server_password(&path, url).is_err(), "Do not replace an invalid identity silently");
}

#[test]
fn process_logs_retain_three_private_bounded_previous_tails() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("opencode-startup.log");
    for index in 0..5u8 {
        let mut log = startup_log(&path).unwrap();
        log.write_all(&vec![index; 300 * 1024]).unwrap();
    }
    for index in 1..=3u8 {
        let previous = root.path().join(format!("opencode-startup.{index}.log"));
        let bytes = fs::read(&previous).unwrap();
        assert_eq!(bytes.len(), 256 * 1024);
        assert!(bytes.iter().all(|byte| *byte == 4 - index));
        factory_platform::ensure_private(&previous).unwrap();
    }
    assert!(!root.path().join("opencode-startup.4.log").exists());
    factory_platform::ensure_private(&path).unwrap();
}

#[test]
fn private_replacement_supports_long_paths_and_existing_files() {
    let temp = tempfile::tempdir().unwrap();
    let mut directory = temp.path().to_path_buf();
    while directory.as_os_str().len() < 210 {
        directory.push("runner-build-cache-worktrees");
    }
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!("{}.json", "a".repeat(64)));
    replace_private(&path, b"first").unwrap();
    replace_private(&path, b"replacement").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"replacement");
    factory_platform::ensure_private(&path.canonicalize().unwrap()).unwrap();
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub(crate) async fn start(
    settings: &Path,
    registration: &Path,
    factory_url: &str,
    local: bool,
    _replace_existing: bool,
    no_intents: bool,
) -> Result<ManagedChild> {
    let settings = read_settings(settings)?;
    let port = settings.port;
    ensure!(
        port != 0,
        "Verwaltetes OpenCode braucht einen festen Loopback-Port"
    );
    let root = owned_dir(registration.parent().context("Missing runtime directory")?)?;
    let home = owned_dir(&root.join("home"))?;
    let config_dir = owned_dir(&root.join("config"))?;
    let config_home = owned_dir(&config_dir.join("opencode"))?;
    owned_dir(&config_home.join("skills"))?;
    let data = owned_dir(&root.join("data"))?;
    let state = owned_dir(&root.join("state"))?;
    let cache = owned_dir(&root.join("cache"))?;
    let runtime = owned_dir(&root.join("runtime"))?;
    let tmp = owned_dir(&root.join("tmp"))?;
    let base = owned_dir(&root.join("workspace"))?;
    let override_path = std::env::var_os("FACTORY_OPENCODE_BIN").map(PathBuf::from);
    let binary = distribution::binary(&root, settings.binary.as_deref().or(override_path.as_deref())).await?;
    let rtk = factory_opencode::rtk::binary(&root).await?;
    let claude_agent = settings.claude_agent_config_dir.is_some();
    let url = format!("http://127.0.0.1:{port}");
    // Existing SSE observers and session clients belong to this same private
    // endpoint. Rotating its password on every crash strands all of them.
    let password = server_password(registration, &url)?;
    let command = || {
        let mut command = tokio::process::Command::from(factory_platform::background_command(&binary));
        command
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("FACTORY_RTK_BIN", &rtk)
            .env("HOME", &home)
            // Claude Code names its macOS keychain entry after the user.
            .envs(claude_agent.then(|| std::env::var_os("USER")).flatten().map(|user| ("USER", user)))
            .env("XDG_CONFIG_HOME", &config_dir)
            .env("OPENCODE_CONFIG_DIR", &config_home)
            .env("XDG_DATA_HOME", &data)
            .env("XDG_STATE_HOME", &state)
            .env("XDG_CACHE_HOME", &cache)
            .env("XDG_RUNTIME_DIR", &runtime)
            .env("TMPDIR", &tmp)
            .env("TEMP", &tmp)
            .env("TMP", &tmp)
            .env("USERPROFILE", &home)
            .env("APPDATA", &config_dir)
            .env("LOCALAPPDATA", &data)
            // Agent workspaces otherwise accumulate full debug information and
            // incremental state independently for every job.
            .envs(cargo_build_env(std::env::var_os("CARGO_TARGET_DIR")))
            .envs(build_budget_env(|key| std::env::var_os(key)))
            .envs(rustup_env(|key| std::env::var_os(key)))
            .env("OPENCODE_PASSWORD", &password)
            .current_dir(&base)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        for key in ["SystemRoot", "WINDIR", "COMSPEC", "PATHEXT"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
    };
    probe_version(command(), Duration::from_secs(20)).await?;
    let server = factory_opencode::isolated_runtime::prepare(&root, &binary).await?;
    #[cfg(target_os = "linux")]
    if let Some(child) = adopt_running(registration, &binary, &server, port, _replace_existing).await? {
        // Adoption is not a new process start: leave its configuration and integration intact.
        return Ok(child);
    }
    prepare_loopback_port(port, &root, &binary, &server).await?;
    write_config(&settings, &config_home.join("opencode.jsonc"), factory_url, local, &rtk, no_intents).await?;
    #[cfg(target_os = "macos")]
    // A broken link only disables Claude Agent, never the managed OpenCode.
    if let Err(error) = factory_platform::link_login_keychain(&home, claude_agent,
        std::env::var_os("HOME").map(PathBuf::from).as_deref()) {
        eprintln!("Claude Agent: macOS-Schlüsselbund nicht verfügbar: {error:#}");
    }
    let stderr_path = root.join("opencode-startup.log");
    let stderr = startup_log(&stderr_path)?;
    #[cfg(windows)]
    let job = factory_platform::child_job::ChildJob::new()?;
    let mut child = factory_opencode::isolated_runtime::server_command(
        command(), &server, factory_opencode::isolated_runtime::Scope::Repository, port,
    )
        .stdout(Stdio::from(stderr.try_clone()?))
        .stderr(Stdio::from(stderr))
        .spawn()
        .context("Factory-OpenCode konnte nicht gestartet werden")?;
    eprintln!("Factory OpenCode event=process_started pid={:?} port={port} log={}", child.id(), stderr_path.display());
    #[cfg(windows)]
    job.assign(child.id().context("Managed OpenCode exited before job assignment")?, &binary)?;
    let probe = tempfile::NamedTempFile::new_in(&root)?;
    let descriptor = serde_json::to_vec(&serde_json::json!({"url": url, "password": password}))?;
    fs::write(probe.path(), &descriptor)?;
    let client = factory_opencode::OpenCodeClient::from_registration(probe.path())?;
    // Cold starts read the pinned runtime and its modules under the host's IO
    // budget. Keep those limits intact and allow up to two minutes for readiness.
    for _ in 0..600 {
        if let Some(status) = child.try_wait()? {
            bail!("Factory-OpenCode wurde beim Start beendet ({status}, 127.0.0.1:{port}). Diagnose: {}", stderr_path.display());
        }
        if let OpenCodeStatus::Ready { version } = client.status().await {
            ensure!(version == VERSION, "Unerwartete Factory-OpenCode-Version");
            replace_private(registration, &descriptor)?;
            if claude_agent {
                crate::lifecycle::spawn(link_claude_agent(client, base.to_string_lossy().into_owned(), Duration::from_secs(1)));
            }
            return Ok(ManagedChild { child: Some(child), #[cfg(target_os = "linux")] adopted: None, #[cfg(windows)] _job: job });
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    bail!("Factory-OpenCode ist auf 127.0.0.1:{port} nicht erreichbar. Diagnose: {}", stderr_path.display())
}

/// Setting claude_agent_config_dir is the user's consent; this only links OpenCode to the existing
/// Claude Code login (like /connect -> Claude Agent) and never signs in. Each connect adds a global
/// credential, so it connects only while none exists, and a fresh OpenCode answers 404 at first.
async fn link_claude_agent(client: factory_opencode::OpenCodeClient, directory: String, pause: Duration) -> bool {
    let mut last = None;
    for _ in 0..30 {
        // An unreadable integration list must not add another credential.
        let linked = match client.claude_agent_connected(&directory).await {
            Ok(true) => Ok(()),
            Ok(false) => client.connect_claude_agent(&directory).await,
            Err(error) => Err(error),
        };
        match linked {
            Ok(()) => return login_usable(&client, &directory, pause).await,
            Err(error) => last = Some(error),
        }
        tokio::time::sleep(pause).await;
    }
    eprintln!("Claude Agent: OpenCode ließ sich nicht mit der Claude-Code-Anmeldung verknüpfen: {:#}",
        last.unwrap_or_else(|| anyhow::anyhow!("keine Antwort")));
    false
}

/// Without a login OpenCode still stores the reference and marks it `needs_auth` a few seconds
/// later, after checking Claude Code in the background; report OpenCode's own reason then.
async fn login_usable(client: &factory_opencode::OpenCodeClient, directory: &str, pause: Duration) -> bool {
    for _ in 0..30 {
        if let Ok(Some(problem)) = client.claude_agent_login_problem(directory).await {
            eprintln!("Claude Agent: {problem}");
            return false;
        }
        tokio::time::sleep(pause).await;
    }
    true
}

pub(crate) async fn refresh(settings: &Path, registration: &Path, factory_url: &str, local: bool, no_intents: bool) -> Result<()> {
    let mut settings = read_settings(settings)?;
    if settings.model_key_file.is_some() {
        let config = registration
            .parent()
            .context("Missing runtime directory")?
            .join("config/opencode/opencode.jsonc");
        retain_process_consent(&mut settings, &config)?;
        let rtk = factory_opencode::rtk::binary(registration.parent().context("Missing runtime directory")?).await?;
        write_config(&settings, &config, factory_url, local, &rtk, no_intents).await?;
    }
    Ok(())
}

#[test]
fn saved_consent_is_loaded_at_next_start_but_not_by_running_process_refresh() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("managed-opencode.json");
    let config = root.path().join("opencode.jsonc");
    fs::write(&path, r#"{"port":4711}"#).unwrap();
    let first = read_settings(&path).unwrap();
    let mut running = serde_json::json!({});
    configure_claude_agent(&mut running, first.claude_agent_config_dir.as_deref(), true).unwrap();
    fs::write(&config, serde_json::to_vec(&running).unwrap()).unwrap();

    fs::write(&path, serde_json::to_vec(&serde_json::json!({
        "port":4711, "claude_agent_config_dir":root.path()
    })).unwrap()).unwrap();
    let mut refresh = read_settings(&path).unwrap();
    retain_process_consent(&mut refresh, &config).unwrap();
    assert!(refresh.claude_agent_config_dir.is_none());
    assert!(first.claude_agent_config_dir.is_none());
    assert_eq!(fs::read(&config).unwrap(), serde_json::to_vec(&running).unwrap());

    let next = read_settings(&path).unwrap();
    let mut started = serde_json::json!({});
    configure_claude_agent(&mut started, next.claude_agent_config_dir.as_deref(), true).unwrap();
    assert_eq!(started["providers"]["claude-agent"]["settings"]["configDir"], serde_json::json!(root.path()));
    assert!(configure_claude_agent(&mut serde_json::json!({}), next.claude_agent_config_dir.as_deref(), false).is_err());
    fs::write(&config, serde_json::to_vec(&started).unwrap()).unwrap();
    let mut refresh = first;
    retain_process_consent(&mut refresh, &config).unwrap();
    assert_eq!(refresh.claude_agent_config_dir.as_deref(), Some(root.path()));
    configure_claude_agent(&mut started, None, true).unwrap();
    fs::write(&config, serde_json::to_vec(&started).unwrap()).unwrap();
    retain_process_consent(&mut refresh, &config).unwrap();
    assert!(refresh.claude_agent_config_dir.is_none(), "A provider entry alone is not consent");
}

fn configure_claude_agent(config: &mut Value, directory: Option<&Path>, local: bool) -> Result<()> {
    use factory_protocol::models::CLAUDE_AGENT_ACCESS;
    ensure!(directory.is_none_or(|path| local && path.is_absolute()),
        "Claude Agent requires an absolute config directory on a local Runner");
    let config = config.as_object_mut().context("OpenCode config must be an object")?;
    let rules = config.entry("policies").or_insert_with(|| serde_json::json!([]))
        .as_array_mut().context("Runner policies must be an array")?;
    let effect = if directory.is_some() { "allow" } else { "deny" };
    for action in ["provider.use", "integration.connect", "integration.use"] {
        let resource = if action == "integration.use" { "claude-agent#*" } else { CLAUDE_AGENT_ACCESS };
        rules.push(serde_json::json!({"action":action,"resource":resource,"effect":effect}));
    }
    if let Some(directory) = directory {
        config.entry("providers").or_insert_with(|| serde_json::json!({}))
            .as_object_mut().context("Runner providers must be an object")?
            .insert(CLAUDE_AGENT_ACCESS.into(), serde_json::json!({"settings":{"configDir":directory}}));
    }
    Ok(())
}

#[test]
fn claude_agent_is_native_and_requires_local_opt_in() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = serde_json::json!({"policies":[{"action":"provider.use","resource":"*","effect":"deny"}]});
    assert!(configure_claude_agent(&mut config, Some(directory.path()), false).is_err());
    let mut disabled = config.clone();
    configure_claude_agent(&mut disabled, None, false).unwrap();
    assert_eq!(disabled["policies"][1]["effect"], "deny");
    assert!(disabled.get("providers").is_none());
    configure_claude_agent(&mut config, Some(directory.path()), true).unwrap();
    assert_eq!(config["policies"][1]["effect"], "allow");
    assert_eq!(config["providers"]["claude-agent"], serde_json::json!({"settings":{"configDir":directory.path()}}));
}

async fn write_config(settings: &Settings, output: &Path, factory_url: &str, local: bool, rtk: &Path, no_intents: bool) -> Result<()> {
    ensure!(
        settings
            .config
            .as_ref()
            .is_none_or(|path| path.is_absolute()),
        "Runner-Konfiguration muss ein absoluter Pfad sein"
    );
    let raw = settings
        .config
        .as_ref()
        .map(fs::read)
        .transpose()?
        .unwrap_or_else(|| b"{}".to_vec());
    let mut content = parse_jsonc(&raw).context("Ungültige Runner-OpenCode-Konfiguration")?;
    if let Some(key_file) = &settings.model_key_file {
        ensure!(key_file.is_absolute(), "Model key file path must be absolute");
        add_gateway_config(factory_url, key_file, &mut content).await?;
        let key = fs::read_to_string(key_file)?;
        factory_opencode::native_access::configure_client(&mut content,
            output.parent().context("Missing configuration directory")?,
            factory_url,key.trim_end_matches(['\n','\r']))?;
    }
    configure_claude_agent(&mut content, settings.claude_agent_config_dir.as_deref(), local)?;
    let plugin = owned_dir(&output.parent().context("Missing configuration directory")?.join("yoloforge-direct-intents"))?;
    owned_dir(&plugin.join("knowledge-grants"))?;
    owned_dir(&plugin.join("values-grants"))?;
    let script = direct_intent_plugin(no_intents);
    for (name, bytes) in [
        ("package.json", br#"{"name":"yoloforge-direct-intents","type":"module","exports":"./index.js"}"#.as_slice()),
        ("index.js", script.as_bytes()),
        ("project-knowledge.js", factory_opencode::PROJECT_KNOWLEDGE_PLUGIN),
    ] {
        let file = plugin.join(name);
        if !fs::read(&file).is_ok_and(|content| content == bytes) {
            replace_private(&file, bytes)?;
        }
    }
    if content["plugins"].is_null() {
        content["plugins"] = serde_json::json!([]);
    }
    content["plugins"].as_array_mut().context("Managed OpenCode plugins must be an array")?
        .push(serde_json::json!(plugin));
    let cache_plugin = owned_dir(&output.parent().context("Missing configuration directory")?.join("yoloforge-build-cache"))?;
    owned_dir(&cache_plugin.join("worktrees"))?;
    for (name, bytes) in [
        ("package.json", br#"{"name":"yoloforge-build-cache","type":"module","exports":"./index.js"}"#.as_slice()),
        ("index.js", include_bytes!("build_cache.js").as_slice()),
    ] {
        let file = cache_plugin.join(name);
        if !fs::read(&file).is_ok_and(|content| content == bytes) {
            replace_private(&file, bytes)?;
        }
    }
    content["plugins"].as_array_mut().unwrap().push(serde_json::json!(cache_plugin));
    factory_opencode::token_saving::configure(&mut content, output.parent().context("Missing configuration directory")?, Some(rtk))?;
    let content = serde_json::to_vec(&content)?;
    if fs::read(output).is_ok_and(|existing| existing == content) {
        return Ok(());
    }
    replace_private(output, &content)
}

pub(crate) fn register_build_cache(args: &crate::Args, project: factory_core::ProjectId, worktree: &Path) -> Result<()> {
    if args.managed_opencode.is_none() { return Ok(()); }
    let root = args.workspace_root.as_deref().context("Missing runner workspace root")?;
    let cache = owned_dir(&owned_dir(&root.join(".build-cache"))?.join(args.id.to_string()))?;
    let cache = owned_dir(&cache.join(project.to_string()))?;
    let registration = args.opencode_registration.as_deref().context("Missing managed OpenCode registration")?;
    let entries = registration.parent().context("Missing managed runtime directory")?
        .join("config/opencode/yoloforge-build-cache/worktrees");
    let worktree = worktree.canonicalize()?;
    let worktree = crate::workspace::git_path(&worktree)?;
    let key = format!("{:x}", Sha256::digest(worktree.as_bytes()));
    let file = entries.join(format!("{key}.json"));
    let bytes = serde_json::to_vec(&serde_json::json!({"worktree": worktree, "cache": crate::workspace::git_path(&cache)?}))?;
    if fs::read(&file).ok().as_deref() != Some(&bytes) {
        replace_private(&file, &bytes)?;
    }
    Ok(())
}

fn direct_intent_plugin(no_intents: bool) -> String {
    // JSON string literals keep prompt edits from changing the JavaScript code.
    let handoff = serde_json::json!(factory_core::embedded_prompt!("shared/factory-handoff-tool.md"));
    let handoff_action = serde_json::json!(factory_core::FACTORY_HANDOFF_ACTION);
    let direct_system = serde_json::json!(factory_core::embedded_prompt!("shared/direct-system.md"));
    let build_guidance = serde_json::json!(if no_intents {
        factory_core::embedded_prompt!("shared/no-intents-chat.md")
    } else { "" });
    let source = include_str!("direct_intent_tool.js");
    format!("const FACTORY_HANDOFF_DESCRIPTION = {handoff}\nconst FACTORY_HANDOFF_ACTION = {handoff_action}\nconst FACTORY_DIRECT_SYSTEM = {direct_system}\nconst FACTORY_CHAT_BUILD_GUIDANCE = {build_guidance}\n\n{source}")
}

pub(crate) async fn sync_project_knowledge(
    args: &crate::Args, factory: &factory_protocol::client::FactoryClient,
    registration: factory_core::RegistrationId, command: &factory_core::RunnerCommand,
) -> Result<()> {
    let registration_path = args.opencode_registration.as_deref().context("Missing managed OpenCode registration")?;
    let dir = registration_path.parent().context("Missing managed runtime directory")?
        .join("config/opencode/yoloforge-direct-intents/knowledge-grants");
    let file = dir.join(format!("{}.json", command.session_id()));
    let command_id = command.id.to_string();
    let registration_id = registration.to_string();
    let current = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    if current.is_some_and(|v| v["command"] == command_id && v["registration"] == registration_id) {
        return Ok(());
    }
    let grant = match factory.project_knowledge_grant(command.runner_id, registration, command.id).await {
        Ok(grant) => grant,
        // Mixed-version Runner/Factory: an old Factory has no grant endpoint.
        Err(factory_protocol::client::ClientError::Http { status, .. }) if status == reqwest::StatusCode::NOT_FOUND => None,
        Err(error) => return Err(error.into()),
    };
    let value = match grant {
        Some(grant) => {
            ensure!(grant.session_root == command.session_root(), "Factory knowledge grant has the wrong session root");
            serde_json::json!({"command":command_id,"registration":registration_id,"token":grant.token,
                "endpoint":format!("{}/project-knowledge-runtime/{}/{}", factory.base_url(), command.runner_id, command.id)})
        }
        None => serde_json::json!({"command":command_id,"registration":registration_id}),
    };
    replace_private(&file, &serde_json::to_vec(&value)?)
}

pub(crate) async fn sync_values_grant(args: &crate::Args, factory: &factory_protocol::client::FactoryClient,
    registration: factory_core::RegistrationId, command: &factory_core::RunnerCommand) -> Result<()> {
    let path = args.opencode_registration.as_deref().context("Missing managed OpenCode registration")?;
    let dir = path.parent().context("Missing managed runtime directory")?
        .join("config/opencode/yoloforge-direct-intents/values-grants");
    let file = dir.join(format!("{}.json",command.session_id()));
    let command_id = command.id.to_string();
    let registration_id = registration.to_string();
    let current = fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let analysis = command.agent_spec.as_ref().is_some_and(|spec| spec.role == factory_protocol::directs::ROLE);
    if current.as_ref().is_some_and(|v| cached_values_grant_matches(v, &command_id, &registration_id, analysis)) { return Ok(()); }
    let grant = match factory.values_grant(command.runner_id,registration,command.id).await {
        Ok(grant) => grant,
        Err(factory_protocol::client::ClientError::Http { status, .. }) if status == reqwest::StatusCode::NOT_FOUND => None,
        Err(error) => return Err(error.into()),
    };
    let mut value = serde_json::json!({"command":command_id,"registration":registration_id,"analysis":false});
    if let Some(grant) = grant {
        ensure!(grant.session_root == command.session_root(), "Factory values grant has the wrong session root");
        value["token"] = serde_json::json!(grant.token);
        value["publish"] = serde_json::json!(grant.publish);
        value["analysis"] = serde_json::json!(grant.analysis);
        value["endpoint"] = serde_json::json!(format!("{}/values-runtime/{}/{}",factory.base_url(),command.runner_id,command.id));
    }
    replace_private(&file,&serde_json::to_vec(&value)?)
}

fn cached_values_grant_matches(value: &Value, command: &str, registration: &str, analysis: bool) -> bool {
    value["command"] == command && value["registration"] == registration
        && value["analysis"].as_bool() == Some(analysis)
        && (!analysis || value["token"].as_str().is_some_and(|token| !token.is_empty())
            && value["endpoint"].as_str().is_some_and(|endpoint| !endpoint.is_empty()))
}

#[test]
fn cached_chat_grants_refresh_missing_analysis_access() {
    let grant = serde_json::json!({"command":"command","registration":"registration","analysis":false});
    assert!(!cached_values_grant_matches(&grant, "command", "registration", true));
    assert!(cached_values_grant_matches(&grant, "command", "registration", false));
    let mut grant = grant;
    grant["analysis"] = serde_json::json!(true);
    assert!(!cached_values_grant_matches(&grant, "command", "registration", true));
    grant["token"] = serde_json::json!("scoped-token");
    grant["endpoint"] = serde_json::json!("https://factory.example/values-runtime/runner/command");
    assert!(cached_values_grant_matches(&grant, "command", "registration", true));
    assert!(!cached_values_grant_matches(&grant, "command", "other-registration", true));
}

async fn add_gateway_config(factory_url: &str, key_file: &Path, config: &mut Value) -> Result<()> {
    use factory_protocol::models::{ModelAccess, OPENCODE_FREE_ACCESS};
    let url = reqwest::Url::parse(factory_url)?;
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && (url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))),
        "Model gateway requires HTTPS or a local tunnel"
    );
    let metadata = fs::symlink_metadata(key_file)?;
    ensure!(
        metadata.is_file() && metadata.len() <= 130,
        "Model gateway key file must be a private regular file (0600)"
    );
    factory_platform::ensure_private(key_file)?;
    let key = fs::read_to_string(key_file)?;
    let key = key.trim_end_matches(['\n', '\r']);
    ensure!(
        (32..=128).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()),
        "Invalid model gateway key"
    );
    let base = format!("{}/v1/model-gateway", factory_url.trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(15))
        .build()?;
    let accesses: Vec<ModelAccess> = client
        .get(format!("{base}/catalog"))
        .bearer_auth(key)
        .send()
        .await
        .context("Factory-Modellkatalog nicht erreichbar")?
        .error_for_status()
        .context("Factory-Modellzugang nicht verfügbar")?
        .json()
        .await?;
    validate_config(Path::new("Runner-Konfiguration"), config)?;
    let config = config.as_object_mut().expect("validated config");
    let mut rules = config
        .remove("policies")
        .unwrap_or_else(|| Value::Array(vec![]));
    let rules_list = rules
        .as_array_mut()
        .context("Runner policies must be an array")?;
    rules_list.push(serde_json::json!({"action":"provider.use","resource":"*","effect":"deny"}));
    let mut providers = serde_json::Map::new();
    for access in accesses {
        if access.id == OPENCODE_FREE_ACCESS {
            // Free chat is only supported through OpenCode's signed-out native
            // integration. Do not configure a proxy or a credential for it.
            rules_list.extend([
                serde_json::json!({"action":"provider.use","resource":OPENCODE_FREE_ACCESS,"effect":"allow"}),
                serde_json::json!({"action":"integration.connect","resource":OPENCODE_FREE_ACCESS,"effect":"deny"}),
                serde_json::json!({"action":"integration.use","resource":"opencode#*","effect":"deny"}),
            ]);
            continue;
        }
        ensure!(
            access.id.starts_with("factory-")
                && access
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "Invalid Factory provider alias"
        );
        if factory_opencode::native_access::integration(&access.id).is_some() {
            rules_list.push(serde_json::json!({"action":"provider.use","resource":access.id,"effect":"allow"}));
            let provider = factory_opencode::native_access::provider_for_access(&access.id,&access.name,access.models);
            providers.insert(access.id,provider);
            continue;
        }
        let models = access
            .models
            .into_iter()
            .map(|model| {
                let mut config = serde_json::json!({"capabilities":{"tools":true}});
                if let Some(transport) = access.transports.get(&model) {
                    config["package"] = serde_json::json!(transport.runtime_package());
                }
                (model, config)
            })
            .collect::<serde_json::Map<_, _>>();
        let alias = access.id;
        rules_list
            .push(serde_json::json!({"action":"provider.use","resource":alias,"effect":"allow"}));
        let package = factory_protocol::models::KeyModelProvider::from_access_id(&alias)
            .map_or("@opencode/ai/providers/openai-compatible/responses", |p| p.runtime_package());
        let value = serde_json::json!({
            "name": access.name,
            "package":package,
            "settings":{"baseURL":format!("{base}/{alias}"),"apiKey":key},
            "models":models,
        });
        providers.insert(alias, value);
    }
    config.insert("providers".into(), Value::Object(providers));
    config.insert("policies".into(), rules);
    let permissions = config.entry("permissions").or_insert_with(|| serde_json::json!([]));
    if let Some(rules) = permissions.as_array_mut() {
        rules.push(serde_json::json!({"action":"skill","resource":format!("{}*",factory_core::FACTORY_SKILL_PREFIX),"effect":"deny"}));
    }
    Ok(())
}

fn parse_jsonc(source: &[u8]) -> Result<Value> {
    // Mask comments and trailing commas, keeping quoted literals intact.
    let mut bytes = source.to_vec();
    let mut i = 0;
    let mut comma = None;
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1).copied()) {
            (b'"', _) => {
                comma = None;
                i += 1;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'"' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
            }
            (b'/', Some(b'/')) => {
                while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
                    bytes[i] = b' ';
                    i += 1;
                }
            }
            (b'/', Some(b'*')) => {
                let end = source[i + 2..]
                    .windows(2)
                    .position(|w| w == b"*/")
                    .context("Unclosed comment")?
                    + i
                    + 4;
                for b in &mut bytes[i..end] {
                    if !matches!(*b, b'\n' | b'\r') {
                        *b = b' ';
                    }
                }
                i = end;
            }
            (b',', _) => {
                comma = Some(i);
                i += 1;
            }
            (b']' | b'}', _) => {
                if let Some(previous) = comma.take() {
                    bytes[previous] = b' ';
                }
                i += 1;
            }
            (b, _) if b.is_ascii_whitespace() => i += 1,
            _ => {
                comma = None;
                i += 1;
            }
        }
    }
    let value: Value = serde_json::from_slice(&bytes)?;
    ensure!(value.is_object(), "OpenCode config must be an object");
    Ok(value)
}

fn model_field(key: &str) -> bool {
    matches!(
        key,
        "model"
            | "provider"
            | "providers"
            | "small_model"
            | "enabled_providers"
            | "disabled_providers"
    )
}

fn policy_field(key: &str, value: &Value) -> bool {
    key == "policies"
        && value.as_array().is_some_and(|rules| {
            rules.iter().any(|rule| {
                rule.get("action")
                    .and_then(Value::as_str)
                    .is_none_or(|action| {
                        action == "*"
                            || action.contains('{')
                            || action.starts_with("provider.")
                            || action.starts_with("model.")
                    })
            })
        })
}

pub(crate) fn validate_config(path: &Path, value: &Value) -> Result<()> {
    for (key, value) in value
        .as_object()
        .context("OpenCode config must be an object")?
    {
        ensure!(
            !key.contains('{'),
            "{}: keine Variablen in OpenCode-Feldnamen erlaubt",
            path.display()
        );
        ensure!(
            !(model_field(key) || policy_field(key, value)),
            "{}: {key} muss in der Factory konfiguriert werden",
            path.display()
        );
        ensure!(
            !matches!(key.as_str(), "plugin" | "plugins"),
            "{}: Repo-Plugins benötigen eine Factory-Freigabe",
            path.display()
        );
        if matches!(key.as_str(), "agent" | "agents" | "command" | "commands") {
            for (name, fields) in value.as_object().into_iter().flatten() {
                for field in fields.as_object().into_iter().flat_map(|f| f.keys()) {
                    ensure!(
                        !model_field(field) && !field.contains('{'),
                        "{}: {key}.{name}.{field} muss in der Factory konfiguriert werden",
                        path.display()
                    );
                }
            }
        }
    }
    Ok(())
}

fn validate_markdown(path: &Path) -> Result<()> {
    let source = fs::read_to_string(path)?;
    let mut lines = source.trim_start_matches('\u{feff}').lines();
    if !lines.next().is_some_and(|line| line.trim() == "---") {
        return Ok(());
    }
    let mut frontmatter = String::new();
    for line in lines {
        if matches!(line.trim(), "---" | "...") {
            let fields: serde_yaml::Mapping = if frontmatter.trim().is_empty() {
                serde_yaml::Mapping::new()
            } else {
                serde_yaml::from_str(&frontmatter)
                    .with_context(|| format!("{}: ungültige OpenCode-Metadaten", path.display()))?
            };
            ensure!(
                !fields.keys().any(|key| key
                    .as_str()
                    .is_none_or(|key| key == "<<" || model_field(key))),
                "{}: Modellvorgaben oder YAML-Vererbung sind nicht erlaubt",
                path.display()
            );
            return Ok(());
        }
        frontmatter.push_str(line);
        frontmatter.push('\n');
    }
    bail!("{}: OpenCode-Metadaten nicht abgeschlossen", path.display())
}

fn scan_markdown(dir: &Path, depth: usize) -> Result<()> {
    ensure!(
        depth <= 16,
        "{}: OpenCode-Konfiguration zu tief verschachtelt",
        dir.display()
    );
    if !exists(dir)? {
        return Ok(());
    }
    ensure!(
        !fs::symlink_metadata(dir)?.file_type().is_symlink(),
        "{}: Symlink nicht erlaubt",
        dir.display()
    );
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        ensure!(
            !kind.is_symlink(),
            "{}: Symlink nicht erlaubt",
            path.display()
        );
        if kind.is_dir() {
            scan_markdown(&path, depth + 1)?;
        } else if path.extension().is_some_and(|ext| ext == "md") {
            ensure!(kind.is_file(), "{}: keine reguläre Datei", path.display());
            validate_markdown(&path)?;
        }
    }
    Ok(())
}

pub(crate) fn validate_workspace(workspace: &Path) -> Result<()> {
    validate_workspace_with_profile(workspace, false)
}

pub(crate) fn validate_workspace_with_profile(workspace: &Path, managed_integrations: bool) -> Result<()> {
    let workspace = workspace.canonicalize()?;
    let oc = workspace.join(".opencode");
    if exists(&oc)? {
        ensure!(
            fs::symlink_metadata(&oc)?.is_dir(),
            ".opencode: muss ein reguläres Verzeichnis sein"
        );
    }
    for name in ["plugin", "plugins"] {
        ensure!(
            !exists(&oc.join(name))?,
            ".opencode/{name}: Repo-Plugins benötigen eine Factory-Freigabe"
        );
    }
    for relative in CONFIGS {
        let path = workspace.join(relative);
        if exists(&path)? {
            let metadata = fs::symlink_metadata(&path)?;
            ensure!(
                metadata.is_file() && metadata.len() <= 1024 * 1024,
                "{relative}: ungültige Konfigurationsdatei"
            );
            let value = parse_jsonc(&fs::read(&path)?)
                .with_context(|| format!("{relative}: ungültige OpenCode-Konfiguration"))?;
            validate_config(Path::new(relative), &value)?;
            ensure!(
                !managed_integrations || (value.get("skills").is_none() && value.get("mcp").is_none()),
                "{relative}: externe Skill-Quellen und Repo-MCPs sind mit verwalteten Integrationen nicht erlaubt"
            );
        }
    }
    for name in ["agent", "agents", "command", "commands"] {
        scan_markdown(&oc.join(name), 0)?;
    }
    Ok(())
}

const CARGO_BUILD_ENV: [(&str, &str); 4] = [
    ("CARGO_PROFILE_DEV_DEBUG", "0"),
    ("CARGO_PROFILE_DEV_INCREMENTAL", "false"),
    ("CARGO_PROFILE_TEST_DEBUG", "0"),
    ("CARGO_PROFILE_TEST_INCREMENTAL", "false"),
];

fn build_budget_env(mut get: impl FnMut(&str) -> Option<std::ffi::OsString>)
    -> Vec<(std::ffi::OsString,std::ffi::OsString)> {
    // env_clear deliberately isolates native OpenCode. Explicit operator build
    // budgets must nevertheless reach its shell children, not disappear here.
    // Never inherit the whole runner environment (Factory credentials, etc.).
    ["CARGO_BUILD_JOBS","GRADLE_OPTS"].into_iter()
        .filter_map(|key|get(key).map(|value|(key.into(),value))).collect()
}

fn rustup_env(mut get: impl FnMut(&str) -> Option<std::ffi::OsString>)
    -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    // PATH still points at the runner's rustup proxies. Resolve their toolchain
    // home before replacing HOME/USERPROFILE with OpenCode's private home.
    // Cargo's home stays private: it can contain registry credentials.
    let home = get("RUSTUP_HOME").filter(|value| !value.is_empty()).or_else(|| {
        get(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .filter(|value| !value.is_empty())
            .map(|home| PathBuf::from(home).join(".rustup").into_os_string())
    });
    let mut env = Vec::new();
    if let Some(home) = home {
        env.push(("RUSTUP_HOME".into(), home));
    }
    if let Some(toolchain) = get("RUSTUP_TOOLCHAIN").filter(|value| !value.is_empty()) {
        env.push(("RUSTUP_TOOLCHAIN".into(), toolchain));
    }
    env
}

fn cargo_build_env(target: Option<std::ffi::OsString>) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut env: Vec<_> = CARGO_BUILD_ENV
        .iter()
        .map(|(key, value)| ((*key).into(), (*value).into()))
        .collect();
    if let Some(target) = target {
        env.push(("CARGO_TARGET_DIR".into(), target));
    }
    env
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[tokio::test]
    async fn version_probe_is_bounded_and_preserves_the_pinned_version_contract() {
        fn shell(script: &str) -> tokio::process::Command {
            let mut command = tokio::process::Command::from(factory_platform::background_command("sh"));
            command.args(["-c", script]);
            command
        }
        let started = std::time::Instant::now();
        let error = super::probe_version(shell("exec sleep 60"), std::time::Duration::from_millis(20))
            .await.unwrap_err();
        assert!(error.to_string().contains("OpenCode version probe timed out after 20 ms"));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        super::probe_version(
            shell(&format!("printf 'opencode v{}\\n'", super::VERSION)),
            std::time::Duration::from_secs(2),
        ).await.unwrap();
        for script in ["printf 'opencode v0.0.0\\n'", "exit 2"] {
            let error = super::probe_version(shell(script), std::time::Duration::from_secs(2))
                .await.unwrap_err();
            assert!(error.to_string().contains("Managed OpenCode requires version"));
        }
    }
    #[test]
    fn occupied_opencode_port_reports_the_address() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let error = super::check_loopback_port(port).unwrap_err().to_string();
        assert!(error.contains(&format!("127.0.0.1:{port}")), "{error}");
    }

    use super::*;
    #[tokio::test]
    async fn claude_agent_link_connects_once_and_reports_a_missing_login() {
        use axum::{http::StatusCode, routing::{get, post}, Json, Router};
        use std::sync::{atomic::{AtomicUsize, Ordering}, Arc};
        // (already connected, connection status, connect answer) -> (linked, connect calls)
        let cases = [
            (false, None, StatusCode::NO_CONTENT, true, 1),
            (true, None, StatusCode::NO_CONTENT, true, 0),
            (false, Some("needs_auth"), StatusCode::NO_CONTENT, false, 1),
            // The first of 30 rounds only sees the 404.
            (false, None, StatusCode::INTERNAL_SERVER_ERROR, false, 29),
        ];
        for (already, status, answer, linked, calls) in cases {
            let lists = Arc::new(AtomicUsize::new(0));
            let connects = Arc::new(AtomicUsize::new(0));
            let (l, c, c2) = (lists.clone(), connects.clone(), connects.clone());
            let app = Router::new()
                .route("/api/integration", get(move || async move {
                    // A fresh OpenCode answers 404 until the integration has loaded.
                    if l.fetch_add(1, Ordering::SeqCst) == 0 { return Err(StatusCode::NOT_FOUND); }
                    let connection = match status {
                        Some(status) => serde_json::json!({"id":"c","status":{"status":status,"message":"Claude Code is not logged in."}}),
                        None => serde_json::json!({"id":"c"}),
                    };
                    let connected = already || (answer.is_success() && c2.load(Ordering::SeqCst) > 0);
                    let connections = if connected { serde_json::json!([connection]) } else { serde_json::json!([]) };
                    Ok(Json(serde_json::json!({"data":[{"id":"claude-agent","connections":connections}]})))
                }))
                .route("/api/integration/claude-agent/connect/external", post(move || async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    answer
                }));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let registration = tempfile::NamedTempFile::new().unwrap();
            fs::write(registration.path(), serde_json::json!({"url": url, "password": "p"}).to_string()).unwrap();
            let client = factory_opencode::OpenCodeClient::from_registration(registration.path()).unwrap();
            assert_eq!(link_claude_agent(client, "/work".into(), Duration::from_millis(1)).await, linked);
            assert_eq!(connects.load(Ordering::SeqCst), calls, "already={already} status={status:?} answer={answer}");
        }
    }

    #[test]
    fn rustup_uses_runner_toolchains_without_changing_the_private_home() {
        let parent_home = PathBuf::from("runner home");
        let inherited = rustup_env(|key| match key {
            "HOME" | "USERPROFILE" => Some(parent_home.clone().into_os_string()),
            "RUSTUP_HOME" | "RUSTUP_TOOLCHAIN" => None,
            _ => panic!("Unexpected ambient environment lookup: {key}"),
        });
        let mut command = std::process::Command::new("unused");
        command.env_clear().env("HOME", "private home").env("USERPROFILE", "private home")
            .envs(inherited);
        let env: std::collections::BTreeMap<_, _> = command.get_envs()
            .map(|(key, value)| (key.to_os_string(), value.unwrap().to_os_string())).collect();
        assert_eq!(env[std::ffi::OsStr::new("RUSTUP_HOME")], parent_home.join(".rustup").into_os_string());
        assert_eq!(env[std::ffi::OsStr::new("HOME")], "private home");
        assert_eq!(env[std::ffi::OsStr::new("USERPROFILE")], "private home");
        assert_eq!(env.len(), 3, "Do not forward Cargo credentials or other runner settings");
    }

    #[test]
    fn rustup_preserves_explicit_operator_configuration_and_handles_missing_homes() {
        let env = rustup_env(|key| match key {
            "RUSTUP_HOME" => Some("custom toolchains".into()),
            "RUSTUP_TOOLCHAIN" => Some("1.98.0".into()),
            _ => panic!("Explicit RUSTUP_HOME must not consult the user's home: {key}"),
        });
        assert_eq!(env, vec![
            ("RUSTUP_HOME".into(), "custom toolchains".into()),
            ("RUSTUP_TOOLCHAIN".into(), "1.98.0".into()),
        ]);
        assert!(rustup_env(|_| None).is_empty());
        assert!(rustup_env(|_| Some("".into())).is_empty());
    }

    #[test]
    fn operator_build_budgets_reach_native_tools_without_credentials() {
        let env=build_budget_env(|key|Some(match key {
            "CARGO_BUILD_JOBS"=>"1",
            "GRADLE_OPTS"=>"-Dorg.gradle.jvmargs=-Xmx512m -Dorg.gradle.workers.max=1",
            _=>panic!("Unexpected ambient environment lookup: {key}"),
        }.into()));
        assert_eq!(env,vec![
            ("CARGO_BUILD_JOBS".into(),"1".into()),
            ("GRADLE_OPTS".into(),"-Dorg.gradle.jvmargs=-Xmx512m -Dorg.gradle.workers.max=1".into()),
        ]);
        assert!(build_budget_env(|_|None).is_empty());
    }

    #[test]
    fn runner_builds_disable_debug_symbols_and_incremental_state() {
        let mut command = std::process::Command::new("unused");
        command.env_clear().envs(cargo_build_env(None));
        let env: std::collections::BTreeMap<_, _> = command
            .get_envs()
            .map(|(key, value)| (key.to_str().unwrap(), value.unwrap().to_str().unwrap()))
            .collect();
        for profile in ["DEV", "TEST"] {
            assert_eq!(env[format!("CARGO_PROFILE_{profile}_DEBUG").as_str()], "0");
            assert_eq!(
                env[format!("CARGO_PROFILE_{profile}_INCREMENTAL").as_str()],
                "false"
            );
        }
        assert!(!env.contains_key("CARGO_TARGET_DIR"));
    }

    #[test]
    fn runner_forwards_the_shared_cargo_target_without_other_ambient_settings() {
        let target = std::ffi::OsString::from("/shared/build files");
        let env = cargo_build_env(Some(target.clone()));
        assert_eq!(env.len(), 5);
        assert_eq!(env.last().unwrap(), &("CARGO_TARGET_DIR".into(), target));
    }

    #[test]
    fn repo_options_are_preserved_but_model_sources_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("opencode.jsonc");
        fs::write(
            &file,
            r#"{"instructions":["https://example.test/foo"], /* keep */ "share": "disabled",}"#,
        )
        .unwrap();
        validate_workspace(dir.path()).unwrap();
        for (json, diagnostic) in [
            (r#"{"providers":{}}"#, "opencode.jsonc: providers"),
            (
                r#"{"agents":{"build":{"model":"openai/test"}}}"#,
                "opencode.jsonc: agents.build.model",
            ),
            (
                r#"{"commands":{"review":{"\u006dodel":"openai/test"}}}"#,
                "opencode.jsonc: commands.review.model",
            ),
            (r#"{"plugins":["unsafe"]}"#, "opencode.jsonc: Repo-Plugins"),
        ] {
            fs::write(&file, json).unwrap();
            assert!(validate_workspace(dir.path())
                .unwrap_err()
                .to_string()
                .starts_with(diagnostic));
        }
        fs::remove_file(file).unwrap();
        fs::create_dir_all(dir.path().join(".opencode/agents")).unwrap();
        let agent = dir.path().join(".opencode/agents/reviewer.md");
        fs::write(
            &agent,
            "---\n{\"model\": \"openai/test\"}\n---\nReview only.\n",
        )
        .unwrap();
        assert!(validate_workspace(dir.path())
            .unwrap_err()
            .to_string()
            .contains("reviewer.md: Modell"));
    }

    #[test]
    fn configured_repo_skill_profiles_reject_extra_sources_but_legacy_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("opencode.jsonc");
        for json in [
            r#"{"skills":["https://example.test/skills"]}"#,
            r#"{"mcp":{"servers":{"local":{"type":"local","command":["ignored"]}}}}"#,
        ] {
            fs::write(&file, json).unwrap();
            validate_workspace(dir.path()).unwrap();
            assert!(validate_workspace_with_profile(dir.path(), true)
                .unwrap_err().to_string().contains("externe Skill-Quellen"));
        }
    }

    #[test]
    fn personal_configuration_outside_the_repo_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join(".opencode");
        fs::create_dir_all(install.join("bin")).unwrap();
        fs::create_dir_all(install.join("node_modules")).unwrap();
        fs::write(install.join("package.json"), r#"{"dependencies":{"opencode-ai":"latest"}}"#).unwrap();
        fs::write(install.join("package-lock.json"), "{}").unwrap();
        fs::write(install.join(".gitignore"), "*").unwrap();
        let workspace = dir.path().join("factory/runtime/workspace");
        fs::create_dir_all(&workspace).unwrap();
        validate_workspace(&workspace).unwrap();
        assert_eq!(fs::read_to_string(install.join("package-lock.json")).unwrap(), "{}");
        for name in ["agents", "commands", "skills", "plugins", "plugin", "unknown"] {
            let external = install.join(name);
            fs::create_dir(&external).unwrap();
            validate_workspace(&workspace).unwrap();
            fs::remove_dir(external).unwrap();
        }
        for name in ["opencode.json", "opencode.jsonc"] {
            let external = install.join(name);
            fs::write(&external, "{}").unwrap();
            validate_workspace(&workspace).unwrap();
            fs::remove_file(external).unwrap();
        }
    }

    #[test]
    fn ignores_ancestor_configuration_but_rejects_repo_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("repo");
        fs::create_dir(&workspace).unwrap();
        let foreign = dir.path().join("opencode.json");
        fs::write(&foreign, "{}").unwrap();
        validate_workspace(&workspace).unwrap();
        fs::remove_file(&foreign).unwrap();
        crate::test_symlink_file(&foreign, workspace.join(".opencode")).unwrap();
        assert!(validate_workspace(&workspace).is_err());
    }

    #[tokio::test]
    #[ignore = "requires an explicit OpenCode 2.4.1 binary, not the user's running service"]
    async fn private_runtime_fetches_the_factory_catalog_and_uses_separate_state() {
        let binary = std::env::var("FACTORY_TEST_OPENCODE")
            .expect("Pass the absolute OpenCode 2.4.1 binary");
        let root = tempfile::tempdir().unwrap();
        let settings = root.path().join("settings.json");
        let registration = root.path().join("runtime/registration.json");
        let factory = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let factory_url = format!("http://{}", factory.local_addr().unwrap());
        let key = "runner-only-model-key-for-isolated-test";
        let key_file = root.path().join("model.key");
        replace_private(&key_file, key.as_bytes()).unwrap();
        use factory_protocol::models::KeyModelProvider;
        let providers = KeyModelProvider::ALL.map(|p| (p, p.new_access_id()));
        let mut catalog = vec![serde_json::json!({"id":"factory-test","name":"Factory Test","models":["sample"]})];
        catalog.push(serde_json::json!({"id":factory_protocol::models::OPENCODE_FREE_ACCESS,
            "name":"OpenCode Free","models":["big-pickle"]}));
        catalog.extend(providers.iter().map(|(provider, id)| {
            serde_json::json!({"id":id,"name":provider.label(),"models":["sample"]})
        }));
        let copilot = format!("{}{}", factory_protocol::models::COPILOT_ACCESS_PREFIX, factory_core::RequestId::new());
        catalog.push(serde_json::json!({"id":copilot,"name":"GitHub Copilot",
            "models":["sample-chat","sample-responses","sample-messages"],
            "transports":{"sample-chat":"chat","sample-responses":"responses","sample-messages":"messages"}}));
        let route = axum::Router::new().route("/v1/model-gateway/catalog", axum::routing::get(
            move |headers: axum::http::HeaderMap| {
                let catalog = catalog.clone();
                async move {
                    assert_eq!(headers["authorization"], format!("Bearer {key}"));
                    axum::Json(catalog)
                }
            }));
        let mock = tokio::spawn(async move {
            axum::serve(factory, route).await.unwrap();
        });
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        drop(socket);
        fs::write(
            &settings,
            serde_json::to_vec(&serde_json::json!({
                "binary":binary,"port":port,"model_key_file":key_file
            }))
            .unwrap(),
        )
        .unwrap();
        let mut child = start(&settings, &registration, &factory_url, true, false, false).await.unwrap();
        let descriptor: Value = serde_json::from_slice(&fs::read(&registration).unwrap()).unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        for resource in ["config", "credential"] {
            let result: Value = client
                .get(format!("http://127.0.0.1:{port}/api/{resource}"))
                .basic_auth("opencode", descriptor["password"].as_str())
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            if resource == "config" {
                let entries = result.as_array().unwrap();
                assert!(entries.iter().any(|entry| {
                    let info = &entry["info"];
                    info["providers"]["opencode"].is_null()
                        && info["policies"].as_array().is_some_and(|rules| {
                            rules.contains(&serde_json::json!({"action":"provider.use","resource":"opencode","effect":"allow"}))
                                && rules.contains(&serde_json::json!({"action":"integration.use","resource":"opencode#*","effect":"deny"}))
                        })
                }));
                assert!(result
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(
                        |entry| entry["info"]["providers"]["factory-test"]["models"]["sample"]
                            .is_object()
                    ));
                for (provider, id) in &providers {
                    assert!(entries.iter().any(|entry| {
                        let access = &entry["info"]["providers"][id];
                        access["package"] == provider.runtime_package()
                            && access["models"]["sample"]["capabilities"]["tools"] == true
                    }), "{provider:?} missing from runner config");
                }
                for (model, transport) in [
                    ("sample-chat", factory_protocol::models::ModelTransport::Chat),
                    ("sample-responses", factory_protocol::models::ModelTransport::Responses),
                    ("sample-messages", factory_protocol::models::ModelTransport::Messages),
                ] {
                    assert!(entries.iter().any(|entry| {
                        entry["info"]["providers"][&copilot]["models"][model]["package"] == transport.runtime_package()
                    }));
                }
            } else {
                assert_eq!(result["data"], serde_json::json!([]));
            }
        }
        // Exercise the real 204 session.update contract without a model call,
        // using only this test's private runtime and disposable session.
        let native = factory_opencode::OpenCodeClient::from_registration(&registration).unwrap();
        let legacy = factory_opencode::session_permissions(false, Some(&[]), &[], &[], true).unwrap();
        let session = "ses_factory_permissions_probe";
        native.create_session(session, root.path().to_str().unwrap(), &factory_core::CommandId::new().to_string(),
            "factory-test", "sample", Some(legacy.clone()), false).await.unwrap();
        let mut handoff = legacy;
        handoff.as_array_mut().unwrap().push(serde_json::json!({
            "action":factory_core::FACTORY_HANDOFF_ACTION, "resource":"*", "effect":"ask",
        }));
        for expected in [handoff.clone(), handoff, factory_opencode::discussion_permissions()] {
            native.set_session_permissions(session, &expected).await.unwrap();
            let observed = native.session(session).await.unwrap().unwrap();
            assert_eq!(observed["permissions"], expected);
        }
        native.delete_session(session).await.unwrap();
        child.child.as_mut().unwrap().kill().await.unwrap();
        mock.abort();
    }
}
