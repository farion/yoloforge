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
    let reported = tokio::time::timeout(deadline, command.output())
        .await
        .with_context(|| {
            format!(
                "OpenCode version probe timed out after {} ms",
                deadline.as_millis()
            )
        })?
        .context("OpenCode version probe could not execute")?;
    ensure!(
        reported.status.success()
            && std::str::from_utf8(&reported.stdout)?.trim() == format!("opencode v{VERSION}"),
        "Managed OpenCode requires version {VERSION}"
    );
    Ok(())
}

fn check_loopback_port(port: u16) -> Result<()> {
    std::net::TcpListener::bind(("127.0.0.1", port)).with_context(|| {
        format!("Factory-OpenCode kann 127.0.0.1:{port} nicht öffnen (Port belegt oder reserviert)")
    })?;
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
            return child
                .try_wait()
                .map(|status| status.map(|status| status.to_string()));
        }
        #[cfg(target_os = "linux")]
        if let Some((path, identity)) = &self.adopted {
            match fs::read_to_string(path) {
                Ok(stat) => {
                    let current = process_start_identity(&stat).ok_or_else(|| {
                        std::io::Error::other("Factory-OpenCode-Prozessidentität ist nicht lesbar")
                    })?;
                    let zombie = stat
                        .rsplit_once(") ")
                        .is_some_and(|(_, tail)| tail.starts_with("Z "));
                    return Ok((current != identity || zombie)
                        .then(|| "adopted process ended or identity changed".into()));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(Some("adopted process ended".into()))
                }
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::other(
            "Factory-OpenCode-Prozessidentität fehlt",
        ))
    }
}

#[cfg(target_os = "linux")]
fn process_start_identity(stat: &str) -> Option<&str> {
    // comm can contain spaces and parentheses. Field 22 is the start time.
    stat.rsplit_once(") ")?.1.split_whitespace().nth(19)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/managed_opencode/support/adopted_process_identity_uses_start_time_not_pid_or_name.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/managed_opencode/support/adopted_process_replacement_requires_death_not_an_unreadable_identity.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/managed_opencode/support/owned_process_exit_is_observed_and_reaped_before_replacement.rs"));

#[cfg(target_os = "linux")]
fn stop_adopted(stat_path: &Path, identity: &str) -> Result<()> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let pid = stat_path
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .and_then(|name| name.parse::<libc::pid_t>().ok())
        .filter(|pid| *pid > 0)
        .context("OpenCode-Prozessidentität fehlt")?;
    // Pin the process before rechecking the recorded start time, never signal a reused PID.
    // SAFETY: pid is positive; pidfd_open takes no pointers.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    ensure!(
        fd >= 0,
        "Verwaistes Factory-OpenCode kann nicht sicher beendet werden: {}",
        std::io::Error::last_os_error()
    );
    // SAFETY: the successful syscall returned an owned descriptor.
    let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    ensure!(
        process_start_identity(&fs::read_to_string(stat_path)?) == Some(identity),
        "OpenCode-Prozess wurde während der Prüfung ersetzt"
    );
    // SAFETY: fd pins the verified process; null siginfo means a standard signal.
    ensure!(
        unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                fd.as_raw_fd(),
                libc::SIGTERM,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        } == 0,
        "Verwaistes Factory-OpenCode konnte nicht beendet werden: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}

#[cfg(target_os = "linux")]
impl Drop for ManagedChild {
    fn drop(&mut self) {
        // Adopted servers have no Child handle with kill_on_drop.
        if let Some((path, identity)) = &self.adopted {
            if let Err(error) = stop_adopted(path, identity) {
                if path.exists() {
                    eprintln!("Factory-OpenCode: {error:#}");
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
async fn adopt_running(
    registration: &Path,
    binary: &Path,
    server: &Path,
    port: u16,
    replace: bool,
) -> Result<Option<ManagedChild>> {
    if check_loopback_port(port).is_ok() || !registration.is_file() {
        return Ok(None);
    }
    factory_platform::ensure_private(registration)?;
    let descriptor: Value = serde_json::from_slice(&fs::read(registration)?)?;
    ensure!(
        descriptor["url"] == format!("http://127.0.0.1:{port}"),
        "Gespeicherter OpenCode-Endpunkt passt nicht zum Runner-Port"
    );
    let expected = binary.canonicalize()?;
    let port = port.to_string();
    for entry in fs::read_dir("/proc")?.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<libc::pid_t>() else {
            continue;
        };
        if pid <= 0 {
            continue;
        }
        let process = entry.path();
        if fs::read_link(process.join("exe")).ok().as_ref() != Some(&expected) {
            continue;
        }
        let Ok(cmdline) = fs::read(process.join("cmdline")) else {
            continue;
        };
        let args = cmdline
            .split(|b| *b == 0)
            .filter(|a| !a.is_empty())
            .collect::<Vec<_>>();
        let expected_arguments = factory_opencode::isolated_runtime::server_arguments(
            server,
            factory_opencode::isolated_runtime::Scope::Repository,
            port.parse().expect("validated port"),
        );
        let expected_args = expected_arguments
            .iter()
            .map(|arg| arg.as_encoded_bytes())
            .collect::<Vec<_>>();
        let current = args.get(1..) == Some(expected_args.as_slice());
        let legacy_args: [&[u8]; 5] = [
            b"serve",
            b"--hostname",
            b"127.0.0.1",
            b"--port",
            port.as_bytes(),
        ];
        let legacy = args.get(1..) == Some(legacy_args.as_slice());
        let tail = args.get(args.len().saturating_sub(3)..).unwrap_or_default();
        let previous_isolated = tail.get(1..)
            == Some([b"repo".as_slice(), port.as_bytes()].as_slice())
            && tail
                .first()
                .and_then(|path| std::str::from_utf8(path).ok())
                .is_some_and(|path| {
                    let path = Path::new(path);
                    path.file_name().is_some_and(|name| name == "server.js")
                        && path.parent().and_then(Path::parent) == registration.parent()
                        && path.parent().and_then(Path::file_name).is_some_and(|name| {
                            name.to_string_lossy().starts_with("isolated-server-")
                        })
                });
        if !current && !legacy && !previous_isolated {
            continue;
        }
        let stat_path = process.join("stat");
        let stat = fs::read_to_string(&stat_path)?;
        // Only recover orphaned instances; never share another runner's child.
        if stat
            .rsplit_once(") ")
            .and_then(|(_, s)| s.split_whitespace().nth(1))
            != Some("1")
        {
            continue;
        }
        let identity = process_start_identity(&stat)
            .context("OpenCode-Prozessidentität fehlt")?
            .to_owned();
        let client = factory_opencode::OpenCodeClient::from_registration(registration)?;
        ensure!(
            matches!(client.status().await, OpenCodeStatus::Ready { version } if version == VERSION),
            "Zurückgebliebenes Factory-OpenCode antwortet nicht mit der erwarteten Version"
        );
        if !current || replace {
            // Only a verified orphan belonging to this registration is replaced.
            // Never adopt an older process that still discovers ambient config.
            eprintln!("Verwaistes Factory-OpenCode wird mit aktueller Runner-Konfiguration neu gestartet.");
            stop_adopted(&stat_path, &identity)?;
            tokio::time::timeout(Duration::from_secs(10), async {
                while check_loopback_port(port.parse().expect("validated port")).is_err() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .context("Verwaistes Factory-OpenCode gibt seinen Port nicht frei")?;
            return Ok(None);
        }
        eprintln!(
            "Laufendes Factory-OpenCode auf Port {port} wieder angebunden; Sessions bleiben aktiv."
        );
        return Ok(Some(ManagedChild {
            child: None,
            adopted: Some((stat_path, identity)),
        }));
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
                    server,
                    factory_opencode::isolated_runtime::Scope::Repository,
                    port,
                );
                let arguments = arguments
                    .iter()
                    .map(|arg| {
                        arg.to_str()
                            .context("OpenCode server argument is not UTF-8")
                    })
                    .collect::<Result<Vec<_>>>()?;
                if factory_platform::child_job::stop_orphan(binary, &arguments)? {
                    return Ok(true);
                }
                for entry in fs::read_dir(root)? {
                    let entry = entry?;
                    if !entry.file_type()?.is_dir()
                        || !entry
                            .file_name()
                            .to_string_lossy()
                            .starts_with("isolated-server-")
                    {
                        continue;
                    }
                    let script = entry.path().join("server.js");
                    if script == server {
                        continue;
                    }
                    let arguments = factory_opencode::isolated_runtime::server_arguments(
                        &script,
                        factory_opencode::isolated_runtime::Scope::Repository,
                        port,
                    );
                    let arguments = arguments
                        .iter()
                        .map(|arg| {
                            arg.to_str()
                                .context("OpenCode server argument is not UTF-8")
                        })
                        .collect::<Result<Vec<_>>>()?;
                    if factory_platform::child_job::stop_orphan(binary, &arguments)? {
                        return Ok(true);
                    }
                }
                factory_platform::child_job::stop_orphan(
                    binary,
                    &["serve", "--hostname", "127.0.0.1", "--port", &port_arg],
                )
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
    let allowed = active["policies"]
        .as_array()
        .and_then(|rules| {
            rules
                .iter()
                .rev()
                .find(|rule| rule["action"] == "provider.use" && rule["resource"] == "claude-agent")
        })
        .is_some_and(|rule| rule["effect"] == "allow");
    settings.claude_agent_config_dir = allowed
        .then(|| {
            active["providers"]["claude-agent"]["settings"]["configDir"]
                .as_str()
                .map(PathBuf::from)
        })
        .flatten();
    Ok(())
}

#[cfg(any(not(windows), test))]
pub(crate) fn default_workspace(journal: &Path, runner: factory_core::RunnerId) -> Result<PathBuf> {
    let parent = journal.parent().unwrap_or_else(|| Path::new("."));
    let legacy = parent.join(format!("workspaces-{runner}"));
    // Keep absolute paths of existing checkouts and Git worktrees stable.
    if legacy.try_exists()? {
        return Ok(legacy);
    }
    let id = runner.to_string();
    Ok(if parent.file_name() == Some(std::ffi::OsStr::new(&id)) {
        parent.join("w")
    } else {
        parent.join(format!("w-{id}"))
    })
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

pub(crate) fn replace_private(path: &Path, bytes: &[u8]) -> Result<()> {
    // tempfile's Windows rename uses the supplied path directly. Canonicalize
    // the existing parent to retain the extended-length prefix even when the
    // destination is new (build-cache keys can push it past MAX_PATH).
    let parent = path
        .parent()
        .context("Missing directory")?
        .canonicalize()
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
        let source = if index == 1 {
            path.to_owned()
        } else {
            previous(index - 1)
        };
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
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing log directory")?)?;
    factory_platform::private_file(file.path())?;
    writeln!(
        file,
        "Factory OpenCode event=process_start unix_ms={}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis()
    )?;
    Ok(file.persist(path)?)
}

fn server_password(registration: &Path, url: &str) -> Result<String> {
    if exists(registration)? {
        factory_platform::ensure_private(registration)?;
        let value: Value = serde_json::from_slice(&fs::read(registration)?)?;
        if value["url"] == url {
            return value["password"]
                .as_str()
                .filter(|password| !password.is_empty())
                .map(str::to_owned)
                .context("Gespeichertes OpenCode-Passwort fehlt");
        }
    }
    Ok(format!("{}{}", RequestId::new(), RequestId::new()))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/managed_opencode/support/successor_retains_credentials_so_parallel_live_observers_can_reconnect.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/managed_opencode/support/process_logs_retain_three_private_bounded_previous_tails.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/managed_opencode/support/private_replacement_supports_long_paths_and_existing_files.rs"));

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
    #[cfg(windows)]
    let [home, config_dir, data, tmp] = [
        workspace_policy::profile_path(&home)?,
        workspace_policy::profile_path(&config_dir)?,
        workspace_policy::profile_path(&data)?,
        workspace_policy::profile_path(&tmp)?,
    ];
    let override_path = std::env::var_os("FACTORY_OPENCODE_BIN").map(PathBuf::from);
    let binary = distribution::binary(
        &root,
        settings.binary.as_deref().or(override_path.as_deref()),
    )
    .await?;
    let rtk = factory_opencode::rtk::binary(&root).await?;
    let claude_agent = settings.claude_agent_config_dir.is_some();
    let url = format!("http://127.0.0.1:{port}");
    // Existing SSE observers and session clients belong to this same private
    // endpoint. Rotating its password on every crash strands all of them.
    let password = server_password(registration, &url)?;
    let command = || {
        let mut command =
            tokio::process::Command::from(factory_platform::background_command(&binary));
        command
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("FACTORY_RTK_BIN", &rtk)
            .env("HOME", &home)
            // Claude Code names its macOS keychain entry after the user.
            .envs(
                claude_agent
                    .then(|| std::env::var_os("USER"))
                    .flatten()
                    .map(|user| ("USER", user)),
            )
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
            .envs(crate::build_cache::compiler_environment(&cache))
            .envs(build_budget_env(|key| std::env::var_os(key)))
            .envs(workspace_policy::toolchain_env(|key| std::env::var_os(key)))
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
    if let Some(child) =
        adopt_running(registration, &binary, &server, port, _replace_existing).await?
    {
        // Adoption is not a new process start: leave its configuration and integration intact.
        return Ok(child);
    }
    prepare_loopback_port(port, &root, &binary, &server).await?;
    write_config(
        &settings,
        &config_home.join("opencode.jsonc"),
        factory_url,
        local,
        &rtk,
        no_intents,
    )
    .await?;
    #[cfg(target_os = "macos")]
    // A broken link only disables Claude Agent, never the managed OpenCode.
    if let Err(error) = factory_platform::link_login_keychain(
        &home,
        claude_agent,
        std::env::var_os("HOME").map(PathBuf::from).as_deref(),
    ) {
        eprintln!("Claude Agent: macOS-Schlüsselbund nicht verfügbar: {error:#}");
    }
    let stderr_path = root.join("opencode-startup.log");
    let stderr = startup_log(&stderr_path)?;
    #[cfg(windows)]
    let job = factory_platform::child_job::ChildJob::new()?;
    let mut child = factory_opencode::isolated_runtime::server_command(
        command(),
        &server,
        factory_opencode::isolated_runtime::Scope::Repository,
        port,
    )
    .stdout(Stdio::from(stderr.try_clone()?))
    .stderr(Stdio::from(stderr))
    .spawn()
    .context("Factory-OpenCode konnte nicht gestartet werden")?;
    eprintln!(
        "Factory OpenCode event=process_started pid={:?} port={port} log={}",
        child.id(),
        stderr_path.display()
    );
    #[cfg(windows)]
    job.assign(
        child
            .id()
            .context("Managed OpenCode exited before job assignment")?,
        &binary,
    )?;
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
            #[cfg(windows)]
            while let Err(error) = crate::path_migration::References::sessions(&root, &client).await
            {
                ensure!(
                    child.try_wait()?.is_none(),
                    "OpenCode stopped during session migration"
                );
                eprintln!("OpenCode-Sessionpfade: {error:#}; erneuter Versuch in 5 Sekunden");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            replace_private(registration, &descriptor)?;
            if claude_agent {
                crate::lifecycle::spawn(link_claude_agent(
                    client,
                    base.to_string_lossy().into_owned(),
                    Duration::from_secs(1),
                ));
            }
            return Ok(ManagedChild {
                child: Some(child),
                #[cfg(target_os = "linux")]
                adopted: None,
                #[cfg(windows)]
                _job: job,
            });
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    bail!(
        "Factory-OpenCode ist auf 127.0.0.1:{port} nicht erreichbar. Diagnose: {}",
        stderr_path.display()
    )
}

/// Setting claude_agent_config_dir is the user's consent; this only links OpenCode to the existing
/// Claude Code login (like /connect -> Claude Agent) and never signs in. Each connect adds a global
/// credential, so it connects only while none exists, and a fresh OpenCode answers 404 at first.
async fn link_claude_agent(
    client: factory_opencode::OpenCodeClient,
    directory: String,
    pause: Duration,
) -> bool {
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
    eprintln!(
        "Claude Agent: OpenCode ließ sich nicht mit der Claude-Code-Anmeldung verknüpfen: {:#}",
        last.unwrap_or_else(|| anyhow::anyhow!("keine Antwort"))
    );
    false
}

/// Without a login OpenCode still stores the reference and marks it `needs_auth` a few seconds
/// later, after checking Claude Code in the background; report OpenCode's own reason then.
async fn login_usable(
    client: &factory_opencode::OpenCodeClient,
    directory: &str,
    pause: Duration,
) -> bool {
    for _ in 0..30 {
        if let Ok(Some(problem)) = client.claude_agent_login_problem(directory).await {
            eprintln!("Claude Agent: {problem}");
            return false;
        }
        tokio::time::sleep(pause).await;
    }
    true
}

pub(crate) async fn refresh(
    settings: &Path,
    registration: &Path,
    factory_url: &str,
    local: bool,
    no_intents: bool,
) -> Result<()> {
    let mut settings = read_settings(settings)?;
    if settings.model_key_file.is_some() {
        let config = registration
            .parent()
            .context("Missing runtime directory")?
            .join("config/opencode/opencode.jsonc");
        retain_process_consent(&mut settings, &config)?;
        let rtk = factory_opencode::rtk::binary(
            registration.parent().context("Missing runtime directory")?,
        )
        .await?;
        write_config(&settings, &config, factory_url, local, &rtk, no_intents).await?;
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/managed_opencode/support/saved_consent_is_loaded_at_next_start_but_not_by_running_process_refresh.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/managed_opencode/support/claude_agent_is_native_and_requires_local_opt_in.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/managed_opencode/support/cached_chat_grants_refresh_missing_analysis_access.rs"
));

const CARGO_BUILD_ENV: [(&str, &str); 4] = [
    ("CARGO_PROFILE_DEV_DEBUG", "0"),
    ("CARGO_PROFILE_DEV_INCREMENTAL", "false"),
    ("CARGO_PROFILE_TEST_DEBUG", "0"),
    ("CARGO_PROFILE_TEST_INCREMENTAL", "false"),
];

#[cfg(test)]
#[path = "../tests/unit/managed_opencode/tests.rs"]
mod tests;

#[path = "managed_opencode/configuration.rs"]
mod configuration;
#[path = "managed_opencode/workspace_policy.rs"]
mod workspace_policy;
#[cfg(test)]
use configuration::cached_values_grant_matches;
#[cfg(test)]
use configuration::configure_claude_agent;
pub(crate) use configuration::sync_project_knowledge;
pub(crate) use configuration::sync_values_grant;
use configuration::write_config;
pub(crate) use configuration::{build_cache_root, register_build_cache};
use workspace_policy::build_budget_env;
use workspace_policy::cargo_build_env;
use workspace_policy::parse_jsonc;
use workspace_policy::rustup_env;
#[cfg(windows)]
pub(crate) use workspace_policy::scan_jsonc;
pub(crate) use workspace_policy::validate_config;
pub(crate) use workspace_policy::validate_workspace;
pub(crate) use workspace_policy::validate_workspace_with_profile;
