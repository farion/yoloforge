//! Durable, owner-verified desktop runner processes. Closing the GUI never stops them.
use anyhow::{bail, ensure, Context, Result};
use factory_core::*;
use factory_protocol::{client::{ClientError, FactoryClient}, *};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalRunner {
    pub id: RunnerId,
    pub server: String,
    pub name: String,
    #[serde(default)]
    pub removing: bool,
    #[serde(default)]
    pub removed: bool,
    /// Explicit restart intent survives a GUI crash without changing identity.
    #[serde(default)]
    pub restarting: Option<RequestId>,
    device: Option<DeviceId>,
    /// Older local-Factory installations used this journal and token.
    #[serde(default)]
    legacy: bool,
    #[serde(default)]
    builtin: bool,
}

impl LocalRunner {
    pub fn visible(&self, server: &str) -> bool {
        self.server == server && !self.removed
    }
    pub(crate) fn root(&self) -> Result<PathBuf> {
        Ok(if self.legacy {
            crate::persistence::data_dir()?.join("local")
        } else {
            crate::persistence::data_dir()?
                .join("runners")
                .join(self.id.to_string())
        })
    }
}

pub enum Action {
    Add,
    Restore,
    Remove(RunnerId),
    RemoveRemote(RunnerId),
    Restart { id: RunnerId },
    GrantClaude { id: RunnerId, login: PathBuf },
}
pub struct Report {
    pub runners: Option<Vec<LocalRunner>>,
    pub outcome: Outcome,
}

pub enum Outcome {
    Finished(Option<String>),
    ClaudeConsentSaved(String),
    Waiting(String),
    RetryRestore { server: String },
    Failed { diagnostic: String, message: Option<String> },
}

#[derive(Debug)]
struct ConfirmationPending(String);

impl std::fmt::Display for ConfirmationPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfirmationPending {}

#[derive(Debug)]
struct CatalogBusy;

impl std::fmt::Display for CatalogBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::tr!("Lokale Runner werden bereits von einer anderen GUI verwaltet"))
    }
}

impl std::error::Error for CatalogBusy {}

#[derive(Debug)]
struct RestoreDeferred;

impl std::fmt::Display for RestoreDeferred {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Local runner restore will retry after the Factory becomes available")
    }
}

impl std::error::Error for RestoreDeferred {}

pub(crate) fn builtin_start_error(error: anyhow::Error) -> Option<String> {
    // The catalog will be reconciled after connecting to the healthy local Factory.
    (!error.is::<ConfirmationPending>() && !error.is::<CatalogBusy>() && !factory_temporarily_unavailable(&error))
        .then(|| format!("{error:#}"))
}

fn config_dir() -> Result<PathBuf> {
    let dirs = directories::ProjectDirs::from("de", "yoloforge", "YoloForge")
        .context(crate::tr!("Kein Benutzerverzeichnis verfügbar"))?;
    let dir = dirs.config_dir().to_path_buf();
    private_dir(&dir)?;
    Ok(dir)
}
fn private_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    factory_platform::repair_private_dir(path)
}
fn read_catalog(dir: &Path) -> Result<Vec<LocalRunner>> {
    match fs::read(dir.join("local-runners.json")) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}
pub fn load() -> Result<Vec<LocalRunner>> {
    read_catalog(&config_dir()?)
}

fn atomic_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let dir = path.parent().context(crate::tr!("Verzeichnis fehlt"))?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    factory_platform::sync_dir(dir)?;
    Ok(())
}
fn claude_agent_consent(settings: &Path, login: &Path) -> Result<serde_json::Value> {
    ensure!(login.is_absolute(), crate::tr!("Der Ordner der Claude-Code-Anmeldung muss absolut sein."));
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(settings)?)?;
    value.as_object_mut().context(crate::tr!("Die Runner-Einstellungen sind ungültig."))?
        .insert("claude_agent_config_dir".into(), serde_json::to_value(login)?);
    Ok(value)
}

fn save_claude_consent(root: &Path, login: &Path) -> Result<()> {
    let settings = root.join("managed-opencode.json");
    atomic_json(&settings, &claude_agent_consent(&settings, login)?)
}

// Compare the saved opt-in with the running process configuration, not with
// catalog availability: a missing Claude login must not cause restart loops.
fn claude_restart_pending(root: &Path, id: RunnerId, running: bool) -> Result<bool> {
    // A stopped process loads saved consent on startup. Its old configuration
    // must not interrupt running sessions merely to apply provider configuration.
    if !running { return Ok(false); }
    let settings = root.join("managed-opencode.json");
    if !settings.is_file() { return Ok(false); }
    let settings: serde_json::Value = serde_json::from_slice(&fs::read(settings)?)?;
    let Some(login) = settings["claude_agent_config_dir"].as_str() else { return Ok(false); };
    let config = root.join(format!("opencode-{id}/config/opencode/opencode.jsonc"));
    if !config.is_file() { return Ok(false); } // First startup already loads consent.
    let active: serde_json::Value = serde_json::from_slice(&fs::read(config)?)?;
    let allowed = active["policies"].as_array().and_then(|rules| rules.iter().rev()
        .find(|rule| rule["action"] == "provider.use" && rule["resource"] == "claude-agent"))
        .is_some_and(|rule| rule["effect"] == "allow");
    Ok(!allowed || active["providers"]["claude-agent"]["settings"]["configDir"] != login)
}

#[test]
fn claude_agent_consent_keeps_the_runner_settings() {
    let root = tempfile::tempdir().unwrap();
    let settings = root.path().join("managed-opencode.json");
    fs::write(&settings, r#"{"port":4711,"model_key_file":"/k"}"#).unwrap();
    let login = root.path().join(".claude");
    // A held journal represents ongoing Runner work. Consent must not touch it.
    let journal = fs::File::create(root.path().join("runner.lock")).unwrap();
    journal.lock().unwrap();
    save_claude_consent(root.path(), &login).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(value, serde_json::json!({"port":4711,"model_key_file":"/k","claude_agent_config_dir":login}));
    assert!(claude_agent_consent(&settings, Path::new("relative")).is_err());
    fs::write(&settings, "[]").unwrap();
    assert!(claude_agent_consent(&settings, &login).is_err());
}

#[test]
fn claude_consent_restarts_only_until_process_configuration_matches() {
    let root = tempfile::tempdir().unwrap();
    let id = RunnerId::new();
    assert!(!claude_restart_pending(root.path(), id, true).unwrap());
    let settings = root.path().join("managed-opencode.json");
    atomic_json(&settings, &serde_json::json!({"port":4711})).unwrap();
    assert!(!claude_restart_pending(root.path(), id, true).unwrap());
    let login = root.path().join(".claude");
    save_claude_consent(root.path(), &login).unwrap();
    assert!(!claude_restart_pending(root.path(), id, true).unwrap(), "first start loads consent");
    let config = root.path().join(format!("opencode-{id}/config/opencode/opencode.jsonc"));
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    atomic_json(&config, &serde_json::json!({})).unwrap();
    assert!(claude_restart_pending(root.path(), id, true).unwrap(), "old saved consent is discovered");
    assert!(!claude_restart_pending(root.path(), id, false).unwrap(), "a stopped runner loads consent on startup");
    let mut active = serde_json::json!({
        "providers":{"claude-agent":{"settings":{"configDir":login}}},
        "policies":[{"action":"provider.use","resource":"claude-agent","effect":"allow"}]
    });
    atomic_json(&config, &active).unwrap();
    assert!(!claude_restart_pending(root.path(), id, true).unwrap(), "no catalog/login-dependent restart loop");
    active["policies"].as_array_mut().unwrap().push(serde_json::json!({
        "action":"provider.use","resource":"claude-agent","effect":"deny"
    }));
    atomic_json(&config, &active).unwrap();
    assert!(claude_restart_pending(root.path(), id, true).unwrap(), "effective policy is the last one");
    fs::write(&config, "invalid config").unwrap();
    assert!(claude_restart_pending(root.path(), id, true).is_err());
    assert!(!claude_restart_pending(root.path(), id, false).unwrap(), "stale configuration cannot block startup");
}

fn lock(dir: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(dir.join("local-runners.lock"))?;
    match file.try_lock() {
        Ok(()) => {},
        Err(fs::TryLockError::WouldBlock) => return Err(CatalogBusy.into()),
        Err(fs::TryLockError::Error(error)) => return Err(error.into()),
    }
    Ok(file)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Process {
    pid: u32,
    boot: String,
    started: String,
    executable: PathBuf,
}
#[cfg(target_os = "linux")]
fn process(pid: u32) -> Result<Process> {
    let root = PathBuf::from(format!("/proc/{pid}"));
    let stat = fs::read_to_string(root.join("stat"))?;
    Ok(Process {
        pid,
        boot: fs::read_to_string("/proc/sys/kernel/random/boot_id")?,
        started: start_ticks(&stat)?.into(),
        executable: {
            let path = fs::read_link(root.join("exe"))?;
            // A replaced on-disk binary does not change ownership of a surviving child.
            path.to_str()
                .and_then(|s| s.strip_suffix(" (deleted)"))
                .map(PathBuf::from)
                .unwrap_or(path)
        },
    })
}
#[cfg(target_os = "linux")]
fn start_ticks(stat: &str) -> Result<&str> {
    // comm may contain spaces and parentheses. Field 22 is starttime.
    stat.rsplit_once(") ")
        .and_then(|(_, fields)| fields.split_whitespace().nth(19))
        .context(crate::tr!("Prozessidentität ist unvollständig"))
}
#[cfg(any(target_os = "linux", test))]
fn arguments_match(arguments: &[String], runner: &LocalRunner, journal: &Path) -> bool {
    [
        ("--server", runner.server.clone()),
        ("--id", runner.id.to_string()),
        ("--journal", journal.display().to_string()),
    ]
    .iter()
    .all(|(key, value)| {
        arguments
            .windows(2)
            .any(|pair| pair[0] == *key && pair[1] == *value)
    })
}
#[cfg(target_os = "linux")]
fn owns_process(identity: &Process, runner: &LocalRunner, journal: &Path) -> bool {
    if process(identity.pid).ok().as_ref() != Some(identity) {
        return false;
    }
    let Ok(bytes) = fs::read(format!("/proc/{}/cmdline", identity.pid)) else {
        return false;
    };
    let args: Vec<_> = bytes
        .split(|b| *b == 0)
        .filter(|b| !b.is_empty())
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .collect();
    arguments_match(&args, runner, journal)
}
fn runner_executable() -> Result<PathBuf> {
    let path = crate::persistence::companion_binary("factory-runner")?;
    ensure!(
        path.is_file(),
        crate::tr!("factory-runner fehlt neben der GUI")
    );
    Ok(fs::canonicalize(path)?)
}
fn find_process(runner: &LocalRunner, root: &Path) -> Result<Option<Process>> {
    if let Some(endpoint) = control_endpoint(runner, root)? {
        if endpoint.request("ping").is_ok() {
            return Ok(Some(Process {
                pid: endpoint.pid,
                boot: "control".into(),
                started: endpoint.secret,
                executable: runner_executable()?,
            }));
        }
    }
    #[cfg(target_os = "linux")]
    return legacy_find_process(runner, root);
    #[cfg(not(target_os = "linux"))]
    Ok(None)
}

fn control_endpoint(
    runner: &LocalRunner,
    root: &Path,
) -> Result<Option<factory_platform::runner_control::Endpoint>> {
    let path = root.join("runner-control.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    factory_platform::ensure_private(&path)?;
    let endpoint: factory_platform::runner_control::Endpoint = serde_json::from_slice(&bytes)?;
    ensure!(
        endpoint.runner == runner.id.to_string()
            && endpoint.server == runner.server
            && endpoint.journal == root.join("runner.sqlite3"),
        crate::tr!("Prozessidentität hat sich geändert; kein Prozess beendet")
    );
    Ok(Some(endpoint))
}

#[cfg(target_os = "linux")]
fn legacy_find_process(runner: &LocalRunner, root: &Path) -> Result<Option<Process>> {
    let journal = root.join("runner.sqlite3");
    let record = root.join("runner-process.json");
    if record.exists() {
        let identity: Process = serde_json::from_slice(&fs::read(record)?)?;
        if owns_process(&identity, runner, &journal) {
            return Ok(Some(identity));
        }
    }
    // Also adopt surviving children after a crash between spawn and record write,
    // and the original built-in local runner from earlier GUI versions.
    let executable = runner_executable()?;
    let mut found = None;
    for entry in fs::read_dir("/proc")?.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(identity) = process(pid) else {
            continue;
        };
        if identity.executable == executable && owns_process(&identity, runner, &journal) {
            ensure!(
                found.is_none(),
                crate::tr!("Mehrere Prozesse für denselben lokalen Runner gefunden; keine Prozesse verändert")
            );
            found = Some(identity);
        }
    }
    if let Some(identity) = &found {
        atomic_json(&root.join("runner-process.json"), identity)?;
    }
    Ok(found)
}

fn start(runner: &LocalRunner) -> Result<()> {
    start_instance(runner, None)
}

fn start_instance(runner: &LocalRunner, instance: Option<InstanceId>) -> Result<()> {
    let root = runner.root()?;
    private_dir(&root)?;
    let owned_factory = runner.server == crate::persistence::LOCAL_FACTORY_URL;
    if let Some(process) = find_process(runner, &root)? {
        ensure!(!owned_factory || crate::persistence::owns_local_runner(runner.id, process.pid),
            "Älterer lokaler Runner läuft noch. Bitte gezielt beenden; fremde Prozesse werden nicht verändert.");
        ensure!(instance.is_none(), crate::tr!("Runner wurde noch nicht vollständig beendet"));
        return Ok(());
    }
    ensure!(
        root.join("runner.token").is_file(),
        crate::tr!("Gespeicherter Runner-Zugang fehlt")
    );
    let managed = root.join("managed-opencode.json");
    if !managed.exists() {
        // Keep this endpoint stable across runner/GUI restarts for journal recovery.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        atomic_json(
            &managed,
            &serde_json::json!({
                "port": port, "model_key_file": root.join("runner.token"),
            }),
        )?;
    }
    if owned_factory {
        migrate_builtin_model_key(&root, &managed)?;
    }
    let mut options = fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let log = options.open(root.join("factory-runner.log"))?;
    let mut command = Command::new(runner_executable()?);
    crate::persistence::configure_bundled_opencode(&mut command)?;
    if let Some(instance) = instance {
        command.args(["--instance-id", &instance.to_string()]);
    }
    if runner.restarting.is_some() {
        command.arg("--replace-managed-opencode");
    }
    command
        .args([
            "--server",
            &runner.server,
            "--id",
            &runner.id.to_string(),
            "--name",
            &runner.name,
            "--journal",
            &root.join("runner.sqlite3").display().to_string(),
            "--managed-opencode",
            &managed.display().to_string(),
            "--control-file",
            &root.join("runner-control.json").display().to_string(),
        ])
        .current_dir(&root)
        .env_remove("FACTORY_TOKEN")
        .env("FACTORY_TOKEN_FILE", root.join("runner.token"))
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000200); // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
    }
    if owned_factory {
        return crate::persistence::spawn_owned(runner.id.to_string(), &mut command);
    }
    let mut child = command.env_remove(factory_platform::GUI_LIFETIME_PIPE).spawn()?;
    // Reap eventual exits but keep the runner independent of GUI lifetime.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

async fn start_and_confirm(_client: &FactoryClient, runner: &LocalRunner) -> Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(identity) = find_process(runner, &runner.root()?)? {
        if identity.boot != "control" {
            let bytes = fs::read(format!("/proc/{}/cmdline", identity.pid))?;
            let managed = bytes
                .split(|b| *b == 0)
                .any(|arg| arg == b"--managed-opencode");
            if !managed && runner.server != crate::persistence::LOCAL_FACTORY_URL {
                if _client.runner_work_status(runner.id).await?.busy {
                    return Err(ConfirmationPending(crate::tr!(
                        "Runner bearbeitet noch Aufträge. Die automatische OpenCode-Einrichtung wartet bis zum nächsten Verbinden."
                    ).into()).into());
                }
                stop(runner).await?;
            }
        }
    }
    let expected = if find_process(runner, &runner.root()?)?.is_none() {
        wait_for_runner_release(&runner.root()?).await?;
        let instance = InstanceId::new();
        start_instance(runner, Some(instance))?;
        Some(instance)
    } else {
        start(runner)?;
        None
    };
    confirm_start(runner, expected).await
}

fn factory_temporarily_unavailable(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<ClientError>() {
        Some(ClientError::Transport | ClientError::RequestTimeout | ClientError::DesktopSnapshotTimeout) => true,
        Some(ClientError::Http { status, .. }) => status.is_server_error() || status.as_u16() == 429,
        _ => false,
    }
}

async fn confirm_start(runner: &LocalRunner, expected: Option<InstanceId>) -> Result<()> {
    let root = runner.root()?;
    let started = tokio::time::Instant::now();
    // Process replacement is confirmed locally, even while Factory is offline.
    let deadline = started + Duration::from_secs(15);
    loop {
        let running = find_process(runner, &root)?.is_some();
        if running && expected.is_none() {
            return Ok(());
        }
        if !running {
            if started.elapsed() < Duration::from_secs(2) {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
            bail!("{}", startup_diagnostic(&root, &runner.name));
        }
        if control_endpoint(runner,&root)?.is_some_and(|endpoint|
            restart_confirmed(&endpoint,expected) && endpoint.request("ping").is_ok()) {return Ok(());}
        if tokio::time::Instant::now() >= deadline {break;}
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    ensure!(find_process(runner, &root)?.is_some(), "{}", startup_diagnostic(&root, &runner.name));
    bail!("{}", crate::tr!(
        "Die lokale Runner-Steuerung hat die gestartete Instanz nach 15 Sekunden nicht bestätigt."
    ))
}

fn startup_diagnostic(root: &Path, name: &str) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let path = root.join("factory-runner.log");
    let tail = (|| -> Result<String> {
        let mut file = fs::File::open(&path)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(16 * 1024)))?;
        let mut bytes = vec![];
        file.take(16 * 1024).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })();
    match tail {
        Ok(text) if !text.trim().is_empty() => crate::tr!(
            "{name} wurde beim Start beendet.\nProtokoll: {}\n\n{}",
            path.display(),
            text.trim(),
            name = name
        ),
        _ => crate::tr!(
            "{name} wurde beim Start beendet. Protokoll: {}",
            path.display(),
            name = name
        ),
    }
}

async fn stop(runner: &LocalRunner) -> Result<()> {
    let root = runner.root()?;
    if let Some(endpoint) = control_endpoint(runner, &root)? {
        if endpoint.request("ping").is_ok() {
            endpoint.request("stop")?;
            for _ in 0..50 {
                if runner_locks_released(&root)? {
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            bail!("{}", crate::tr!("Runner beendet sich noch nicht; keine erzwungene Beendigung. Erneut entfernen versuchen.", ))
        }
    }
    #[cfg(target_os = "linux")]
    return legacy_stop(runner).await;
    #[cfg(not(target_os = "linux"))]
    Ok(())
}

#[cfg(target_os = "linux")]
async fn legacy_stop(runner: &LocalRunner) -> Result<()> {
    let root = runner.root()?;
    let Some(identity) = find_process(runner, &root)? else {
        return Ok(());
    };
    // Pin the process before rechecking its identity. Never signal a recycled PID.
    use std::os::fd::{AsRawFd, FromRawFd};
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, identity.pid, 0) };
    if fd < 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(());
        }
        return Err(error.into());
    }
    let fd = unsafe { std::os::fd::OwnedFd::from_raw_fd(fd as i32) };
    ensure!(
        owns_process(&identity, runner, &root.join("runner.sqlite3")),
        crate::tr!("Prozessidentität hat sich geändert; kein Prozess beendet")
    );
    let result = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            libc::SIGTERM,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if result < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    for _ in 0..50 {
        if !owns_process(&identity, runner, &root.join("runner.sqlite3")) {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    bail!("{}", crate::tr!("Runner beendet sich noch nicht; keine erzwungene Beendigung. Erneut entfernen versuchen.", ))
}

pub fn busy(snapshot: &Snapshot, id: RunnerId) -> bool {
    snapshot.commands.iter().any(|c| {
        c.runner_id == id && matches!(c.state, CommandState::Pending | CommandState::Accepted)
    }) || snapshot.streams.iter().any(|s| {
        s.runner_id == id && !matches!(s.status, StreamState::Idle | StreamState::Completed)
    })
}

fn runner_locks_released(root: &Path) -> Result<bool> {
    // The journal can be dropped before the old process finishes draining and
    // releasing its Factory registration. Its control lock remains held until
    // then. A failed ping (or a free journal alone) does not authorize a spawn.
    let mut locks = Vec::new();
    for name in ["runner.lock", "runner-control.lock"] {
        let path = root.join(name);
        let lock = match fs::OpenOptions::new().read(true).write(true).open(&path) {
            Ok(lock) => lock,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| path.display().to_string()),
        };
        match lock.try_lock() {
            Ok(()) => locks.push(lock),
            Err(fs::TryLockError::WouldBlock) => return Ok(false),
            Err(fs::TryLockError::Error(error)) =>
                return Err(error).with_context(|| path.display().to_string()),
        }
    }
    Ok(true)
}

async fn wait_for_runner_release(root: &Path) -> Result<()> {
    for _ in 0..50 {
        if runner_locks_released(root)? {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    bail!("{}", crate::tr!("Runner-Journal oder Runner-Steuerung ist noch belegt; kein zweiter Runner gestartet"))
}

#[test]
fn replacement_waits_for_control_lock_even_after_journal_release() {
    let root = tempfile::tempdir().unwrap();
    let journal = fs::File::create(root.path().join("runner.lock")).unwrap();
    let control = fs::File::create(root.path().join("runner-control.lock")).unwrap();
    journal.lock().unwrap();
    control.lock().unwrap();
    assert!(!runner_locks_released(root.path()).unwrap());
    drop(journal);
    assert!(!runner_locks_released(root.path()).unwrap(),
        "Journal release precedes control release during Runner departure");
    drop(control);
    assert!(runner_locks_released(root.path()).unwrap());
    assert!(runner_locks_released(root.path()).unwrap(),
        "Probing must release its own locks");
}

#[test]
fn replacement_checks_journal_without_requiring_a_control_file() {
    let root = tempfile::tempdir().unwrap();
    assert!(runner_locks_released(root.path()).unwrap());
    let journal = fs::File::create(root.path().join("runner.lock")).unwrap();
    journal.lock().unwrap();
    assert!(!runner_locks_released(root.path()).unwrap());
    drop(journal);
    assert!(runner_locks_released(root.path()).unwrap());
}

#[test]
fn runner_lock_io_errors_are_not_reported_as_release() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("runner-control.lock")).unwrap();
    assert!(runner_locks_released(root.path()).is_err());
}

#[tokio::test]
async fn restart_wait_remains_pending_until_control_release() {
    let root = tempfile::tempdir().unwrap();
    let journal = fs::File::create(root.path().join("runner.lock")).unwrap();
    let control = fs::File::create(root.path().join("runner-control.lock")).unwrap();
    control.lock().unwrap();
    // The old Runner has already dropped its journal, but is still departing.
    drop(journal);
    let waiting = wait_for_runner_release(root.path());
    tokio::pin!(waiting);
    tokio::select! {
        biased;
        result = &mut waiting => panic!("Replacement started before control release: {result:?}"),
        _ = std::future::ready(()) => {}
    }
    drop(control);
    waiting.await.unwrap();
}

async fn restart(runner: &LocalRunner) -> Result<()> {
    ensure!(!runner.removing, crate::tr!("Dieser Runner wird gerade entfernt"));
    let root = runner.root()?;
    // Validate all local prerequisites before stopping an existing process.
    runner_executable()?;
    ensure!(root.join("runner.token").is_file(), crate::tr!("Gespeicherter Runner-Zugang fehlt"));
    let instance:InstanceId=runner.restarting.context(crate::tr!("Neustartauftrag fehlt"))?.to_string().parse()?;
    // Resume an interrupted local restart without stopping the replacement again.
    if control_endpoint(runner,&root)?.is_some_and(|endpoint|
        restart_confirmed(&endpoint,Some(instance)) && endpoint.request("ping").is_ok()) {
        return Ok(());
    }
    stop(runner).await?;
    wait_for_runner_release(&root).await?;
    start_instance(runner, Some(instance))?;
    confirm_start(runner, Some(instance)).await?;
    Ok(())
}

fn restart_confirmed(endpoint: &factory_platform::runner_control::Endpoint, expected: Option<InstanceId>) -> bool {
    expected.is_none_or(|expected|endpoint.instance_id.as_deref()==Some(expected.to_string().as_str()))
}

async fn create(client: &FactoryClient, runner: &mut LocalRunner) -> Result<()> {
    let root = runner.root()?;
    private_dir(&root)?;
    let credential_path = root.join("credential.json");
    let credential: DeviceCredential = if credential_path.exists() {
        serde_json::from_slice(&fs::read(&credential_path)?)?
    } else {
        let credential = client.enroll_runner(runner.id, &runner.name).await?;
        // Save identity and secret together so a crash cannot lose the revocation ID.
        atomic_json(&credential_path, &credential)?;
        credential
    };
    validate_runner_credential(runner.id, &credential)?;
    if runner.device.is_none() {
        runner.name.clone_from(&credential.device.name);
    }
    let token_path = root.join("runner.token");
    let old_token = read_runner_token(&token_path)?;
    if old_token.as_deref() != Some(credential.token.as_str()) {
        if old_token.is_some() {
            // A stale token file must not win over the saved enrollment receipt.
            // Verify that receipt is still granted before replacing an existing secret;
            // never silently re-enroll a revoked or foreign runner.
            let devices = client.devices().await.context(crate::tr!(
                "Runner-Zugang konnte nicht geprüft werden. Unter Settings die Geräte/Zugänge prüfen."
            ))?;
            let device = devices.iter().find(|device| device.id == credential.device.id)
                .context(crate::tr!("Runner-Zugang ist dieser Factory nicht bekannt. Unter Settings die Geräte/Zugänge prüfen."))?;
            validate_runner_device(runner.id, device)?;
        }
        write_runner_token(&token_path, &credential.token)?;
    }
    runner.device = Some(credential.device.id);
    Ok(())
}

fn validate_runner_device(runner: RunnerId, device: &Device) -> Result<()> {
    ensure!(device.role == DeviceRole::Runner && device.runner_id == Some(runner),
        crate::tr!("Gespeicherter Zugang gehört nicht zu diesem Runner. Die Zuordnung unter Infrastruktur prüfen."));
    ensure!(!device.revoked,
        crate::tr!("Runner-Zugang wurde widerrufen. Unter Settings die Geräte/Zugänge prüfen; keine automatische Neuregistrierung."));
    Ok(())
}

fn validate_runner_credential(runner: RunnerId, credential: &DeviceCredential) -> Result<()> {
    validate_runner_device(runner, &credential.device)?;
    ensure!((32..=100).contains(&credential.token.len()) && credential.token.bytes().all(|byte| byte.is_ascii_graphic()),
        crate::tr!("Gespeicherter Runner-Zugang ist beschädigt. Unter Settings die Geräte/Zugänge prüfen."));
    Ok(())
}

fn read_runner_token(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(metadata) => {
            ensure!(metadata.is_file() && metadata.len() <= 130, crate::tr!("Runner-Zugang muss eine private reguläre Datei sein."));
            factory_platform::ensure_private(path)?;
            Ok(Some(fs::read_to_string(path)?.trim_end_matches(['\n', '\r']).to_owned()))
        }
    }
}

fn write_runner_token(path: &Path, token: &str) -> Result<()> {
    let parent = path.parent().context(crate::tr!("Verzeichnis fehlt"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    factory_platform::private_file(file.path())?;
    file.write_all(token.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    factory_platform::sync_dir(parent)?;
    Ok(())
}

/// Older integrated installations used the admin token or the central model key.
/// Migrate only those known generated paths, never a user's custom key/configuration.
fn migrate_builtin_model_key(root: &Path, managed: &Path) -> Result<()> {
    let mut settings: serde_json::Value = serde_json::from_slice(&fs::read(managed)?)?;
    let configured = settings.get("model_key_file").and_then(serde_json::Value::as_str).map(PathBuf::from);
    let target = root.join("runner.token");
    let legacy = [root.join("token"), root.join("factory.sqlite3.opencode/model.key")];
    let same_path = |a: &Path, b: &Path| a == b || a.canonicalize().ok().zip(b.canonicalize().ok())
        .is_some_and(|(a, b)| a == b);
    if configured.as_ref().is_some_and(|path| same_path(path, &target)) { return Ok(()); }
    if configured.as_ref().is_some_and(|path| !legacy.iter().any(|known| same_path(path, known))) {
        return Ok(());
    }
    ensure!(settings.is_object(), crate::tr!("Ungültige lokale Runner-Konfiguration"));
    settings["model_key_file"] = serde_json::json!(target);
    atomic_json(managed, &settings)
}

async fn remove(
    client: &FactoryClient,
    runners: &mut [LocalRunner],
    index: usize,
    catalog: &Path,
) -> Result<()> {
    ensure!(
        !client.runner_work_status(runners[index].id).await?.busy,
        crate::tr!("Runner hat noch Aufträge abzuschließen. Bitte deren Abschluss abwarten.")
    );
    // Persist removal intent before touching the process, so a GUI crash cannot
    // resurrect a runner whose removal was confirmed.
    runners[index].removing = true;
    atomic_json(catalog, &runners)?;
    if let Err(error) = client.remove_runner(runners[index].id).await {
        use factory_protocol::client::ClientError;
        let never_enrolled = runners[index].device.is_none() && matches!(&error,
            ClientError::Http { code: Some(ErrorCode::NotFound), .. });
        if !never_enrolled {
            if matches!(&error, ClientError::Http { code: Some(ErrorCode::WorkConflict), .. }) {
                runners[index].removing = false;
                atomic_json(catalog, &runners)?;
            }
            return Err(error.into());
        }
    }
    stop(&runners[index]).await?;
    runners[index].removed = true;
    runners[index].removing = false;
    atomic_json(catalog, &runners)?;
    Ok(())
}

pub async fn perform_restart(server: &str, id: RunnerId) -> Report {
    let result=async {
        let dir=config_dir()?;
        let _lock=lock(&dir)?;
        let catalog=dir.join("local-runners.json");
        let mut runners=read_catalog(&dir)?;
        let index=runners.iter().position(|runner|runner.id==id && runner.visible(server))
            .context(crate::tr!("Dieser Runner wird nicht von der GUI verwaltet"))?;
        if runners[index].restarting.is_none() {
            runners[index].restarting=Some(RequestId::new());
            atomic_json(&catalog,&runners)?;
        }
        restart(&runners[index]).await?;
        runners[index].restarting=None;
        atomic_json(&catalog,&runners)?;
        Ok(Some(crate::tr!("Lokaler Runner neu gestartet und bestätigt.").into()))
    }.await;
    Report {runners:load().ok(),outcome:action_outcome(result,server,false,true)}
}

pub async fn perform(client: &FactoryClient, server: &str, action: Action) -> Report {
    if let Action::Restart {id}=action {return perform_restart(server,id).await;}
    let restoring = matches!(&action, Action::Restore);
    let granting_claude = matches!(&action, Action::GrantClaude { .. });
    let starts_runner = restoring || matches!(&action, Action::Add | Action::Restart { .. });
    let result = async {
        if let Action::RemoveRemote(id) = action {
            client.remove_runner(id).await?;
            return Ok(Some(crate::tr!("Runner aus der Factory entfernt.").into()));
        }
        let dir = config_dir()?;
        let _lock = lock(&dir)?;
        let catalog = dir.join("local-runners.json");
        let mut runners = read_catalog(&dir)?;
        let message = match action {
            Action::Add => {
                let id = RunnerId::new();
                let mut runner = LocalRunner {
                    id,
                    server: server.into(),
                    name: "Local Runner 1".into(),
                    removing: false,
                    removed: false,
                    restarting: None,
                    device: None,
                    legacy: false,
                    builtin: false,
                };
                // Reserve the identity durably before creating credentials or processes.
                runners.push(runner.clone());
                atomic_json(&catalog, &runners)?;
                create(client, &mut runner).await?;
                *runners.last_mut().unwrap() = runner.clone();
                atomic_json(&catalog, &runners)?;
                start_and_confirm(client, &runner).await?;
                Some(crate::tr!("Lokaler Runner gestartet.").into())
            }
            Action::Remove(id) => {
                let index = runners
                    .iter()
                    .position(|r| r.id == id && r.visible(server))
                    .context(crate::tr!("Dieser Runner wird nicht von der GUI verwaltet"))?;
                remove(client, &mut runners, index, &catalog).await?;
                Some(
                    crate::tr!("Lokaler Runner entfernt. Lokale Arbeitsdaten bleiben erhalten.")
                        .into(),
                )
            }
            Action::RemoveRemote(_) => unreachable!(),
            Action::GrantClaude { id, login } => {
                let runner = runners.iter().find(|r| r.id == id && r.visible(server))
                    .context(crate::tr!("Dieser Runner wird nicht von der GUI verwaltet"))?;
                ensure!(!runner.removing, crate::tr!("Dieser Runner wird gerade entfernt"));
                save_claude_consent(&runner.root()?, &login)?;
                Some(crate::tr!("Freigabe gespeichert. Der Runner wird im Leerlauf automatisch neu gestartet und lädt die Claude-Modelle; laufende Sessions bleiben unverändert.").into())
            }
            Action::Restart { .. } => unreachable!(),
            Action::Restore => {
                let mut errors = vec![];
                let mut retry = false;
                for index in 0..runners.len() {
                    if !runners[index].visible(server) {
                        continue;
                    }
                    let restored = async {
                        if runners[index].removing {
                            remove(client, &mut runners, index, &catalog).await
                        } else if runners[index].restarting.is_some() {
                            restart(&runners[index]).await?;
                            runners[index].restarting = None;
                            atomic_json(&catalog, &runners)
                        } else {
                            create(client, &mut runners[index]).await?;
                            atomic_json(&catalog, &runners)?;
                            let root = runners[index].root()?;
                            let running = find_process(&runners[index], &root)?.is_some();
                            if claude_restart_pending(&root, runners[index].id, running)? {
                                // Automatic provider setup stays idle-only. An explicit
                                // user-requested restart never uses this background policy.
                                if client.runner_work_status(runners[index].id).await?.busy {
                                    return Err(RestoreDeferred.into());
                                }
                                let mut restarting = runners[index].clone();
                                let request = RequestId::new();
                                restarting.restarting = Some(request);
                                runners[index] = restarting;
                                atomic_json(&catalog, &runners)?;
                                restart(&runners[index]).await?;
                                runners[index].restarting = None;
                                atomic_json(&catalog, &runners)?;
                                return Ok(());
                            }
                            start_and_confirm(client, &runners[index]).await
                        }
                    }
                    .await;
                    if let Err(error) = restored {
                        if error.is::<ConfirmationPending>() {
                            // Keep confirming a persisted local process replacement.
                            retry |= runners[index].restarting.is_some();
                        } else if error.is::<RestoreDeferred>() || (factory_temporarily_unavailable(&error)
                            && !runners[index].removing
                        ) {
                            retry = true;
                        } else {
                            // Preserve the concrete cause for classification if only one runner failed.
                            errors.push(error.context(runners[index].name.clone()));
                        }
                    }
                }
                if errors.len() == 1 {
                    return Err(errors.pop().unwrap());
                }
                ensure!(errors.is_empty(), "{}", errors.iter().map(|error| format!("{error:#}")).collect::<Vec<_>>().join("\n"));
                if retry {
                    return Err(RestoreDeferred.into());
                }
                None
            }
        };
        Ok::<_, anyhow::Error>(message)
    }
    .await;
    Report {
        runners: load().ok(),
        outcome: if granting_claude {
            match result {
                Ok(Some(message)) => Outcome::ClaudeConsentSaved(message),
                result => action_outcome(result, server, restoring, starts_runner),
            }
        } else { action_outcome(result, server, restoring, starts_runner) },
    }
}

fn action_outcome(result: Result<Option<String>>, server: &str, restoring: bool, starts_runner: bool) -> Outcome {
    match result {
        Ok(message) => Outcome::Finished(message),
        Err(error) if restoring && (error.is::<CatalogBusy>() || error.is::<RestoreDeferred>()) => {
            Outcome::RetryRestore { server: server.into() }
        }
        Err(error) if error.is::<ConfirmationPending>() => {
            Outcome::Waiting(error.downcast_ref::<ConfirmationPending>().unwrap().0.clone())
        }
        Err(error) => Outcome::Failed {
            message: runner_action_message(starts_runner, &error),
            diagnostic: format!("{error:#}"),
        },
    }
}

fn runner_action_message(starts_runner: bool, error: &anyhow::Error) -> Option<String> {
    if matches!(error.downcast_ref::<ClientError>(), Some(ClientError::Http { code: Some(ErrorCode::WorkConflict), .. })) {
        return Some(crate::tr!("Runner hat noch Aufträge abzuschließen. Bitte deren Abschluss abwarten.").into());
    }
    if let Some(error) = error.downcast_ref::<CatalogBusy>() {
        return Some(error.to_string());
    }
    (starts_runner && incompatible_registration(error)).then(|| {
        crate::tr!("Runner kann nicht gestartet werden: Serverversion inkompatibel.").into()
    })
}

pub(crate) fn local_factory_runner_notice(diagnostic: &str) -> &'static str {
    // Startup diagnostics include a bounded, append-only log tail. Do not
    // mistake an old port collision for the most recent authentication failure.
    let latest = diagnostic.rsplit("\nError:").next().unwrap_or(diagnostic);
    if latest.contains("401") && latest.contains("model-gateway/catalog") {
        crate::tr!("Lokale Factory läuft, aber der Runner-Zugang wird abgelehnt. Unter Settings die Geräte/Zugänge prüfen.")
    } else if latest.contains("Factory-OpenCode kann 127.0.0.1:") && latest.contains("10048") {
        crate::tr!("Lokale Factory läuft, aber der OpenCode-Port des Runners ist belegt. Details im Log; prüfen unter Infrastruktur.")
    } else {
        crate::tr!("Lokale Factory läuft, aber der lokale Runner konnte nicht starten. Details im Log; prüfen unter Infrastruktur.")
    }
}

fn incompatible_registration(error: &anyhow::Error) -> bool {
    let diagnostic = format!("{error:#}");
    diagnostic.contains("Factory rejected the runner registration")
}

/// Register the original local-Factory runner in the same durable catalog.
#[cfg(not(test))]
pub async fn ensure_builtin(client: &FactoryClient, server: &str, root: &Path) -> Result<()> {
    let dir = config_dir()?;
    let _lock = lock(&dir)?;
    let mut runners = read_catalog(&dir)?;
    let id_path = root.join("runner-id");
    let old_id = fs::read_to_string(&id_path)
        .ok()
        .and_then(|s| s.trim().parse::<RunnerId>().ok());
    let existing = runners
        .iter()
        .position(|r| r.visible(server) && (r.builtin || Some(r.id) == old_id));
    let index = if let Some(index) = existing {
        index
    } else {
        let reuse_legacy = old_id.is_some_and(|id| !runners.iter().any(|r| r.id == id));
        let id = if reuse_legacy {
            old_id.unwrap()
        } else {
            RunnerId::new()
        };
        let runner = LocalRunner {
            id,
            server: server.into(),
            name: crate::tr!("Lokaler Desktop-Runner").into(),
            removing: false,
            removed: false,
            restarting: None,
            device: None,
            legacy: reuse_legacy,
            builtin: true,
        };
        runners.push(runner);
        atomic_json(&dir.join("local-runners.json"), &runners)?;
        // Keep the old ID file for upgrade compatibility; new runners use separate roots.
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        file.write_all(id.to_string().as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&id_path)?;
        runners.len() - 1
    };
    ensure!(
        !runners[index].removing,
        crate::tr!("Entfernen des lokalen Runners zuerst abschließen")
    );
    if runners[index].restarting.is_some() {
        restart(&runners[index]).await?;
        runners[index].restarting = None;
        atomic_json(&dir.join("local-runners.json"), &runners)?;
        return Ok(());
    }
    create(client, &mut runners[index]).await?;
    atomic_json(&dir.join("local-runners.json"), &runners)?;
    start_and_confirm(client, &runners[index]).await?;
    Ok(())
}

#[cfg(test)]
pub(crate) fn fixture(id: RunnerId, server: &str) -> LocalRunner {
    LocalRunner {
        id,
        server: server.into(),
        name: crate::tr!("Lokaler Test-Runner").into(),
        removing: false,
        removed: false,
        restarting: None,
        device: None,
        legacy: false,
        builtin: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credential(runner: RunnerId) -> DeviceCredential {
        DeviceCredential { device: Device {
            id: DeviceId::new(), name: "Test runner".into(), role: DeviceRole::Runner,
            runner_id: Some(runner), created_unix_ms: 1, revoked: false,
        }, token: "validated-runner-credential-".repeat(2) }
    }

    #[test]
    fn runner_token_can_be_reconciled_without_changing_identity_or_journal() {
        let root = tempfile::tempdir().unwrap();
        let id = RunnerId::new();
        let credential = credential(id);
        let path = root.path().join("runner.token");
        let journal = root.path().join("runner.sqlite3");
        fs::write(&journal, b"existing execution history").unwrap();
        write_runner_token(&path, "old-control-token-file-value-".repeat(2).as_str()).unwrap();
        validate_runner_credential(id, &credential).unwrap();
        assert_ne!(read_runner_token(&path).unwrap().as_deref(), Some(credential.token.as_str()));
        write_runner_token(&path, &credential.token).unwrap();
        assert_eq!(read_runner_token(&path).unwrap().as_deref(), Some(credential.token.as_str()));
        factory_platform::ensure_private(&path).unwrap();
        assert_eq!(fs::read(journal).unwrap(), b"existing execution history");
        assert_eq!(credential.device.runner_id, Some(id));
    }

    #[test]
    fn credential_repair_rejects_revocation_foreign_identity_and_admin_access() {
        let id = RunnerId::new();
        let mut credential = credential(id);
        credential.device.revoked = true;
        assert!(validate_runner_credential(id, &credential).is_err());
        credential.device.revoked = false;
        credential.device.runner_id = Some(RunnerId::new());
        assert!(validate_runner_credential(id, &credential).is_err());
        credential.device.runner_id = Some(id);
        credential.device.role = DeviceRole::Admin;
        assert!(validate_runner_credential(id, &credential).is_err());
        credential.device.role = DeviceRole::Runner;
        credential.token = "damaged".into();
        assert!(validate_runner_credential(id, &credential).is_err());
    }

    #[test]
    fn builtin_upgrade_migrates_generated_keys_without_changing_port_or_custom_configuration() {
        let root = tempfile::tempdir().unwrap();
        let managed = root.path().join("managed-opencode.json");
        for legacy in ["token", "factory.sqlite3.opencode/model.key"] {
            let source = root.path().join(legacy);
            fs::create_dir_all(source.parent().unwrap()).unwrap();
            fs::write(&source, b"private fixture key").unwrap();
            let settings = serde_json::json!({
                "port":55598, "model_key_file":source,
                "binary":"custom-opencode.exe", "config":"custom-profile.jsonc"
            });
            atomic_json(&managed, &settings).unwrap();
            migrate_builtin_model_key(root.path(), &managed).unwrap();
            let updated: serde_json::Value = serde_json::from_slice(&fs::read(&managed).unwrap()).unwrap();
            assert_eq!(updated["model_key_file"], serde_json::json!(root.path().join("runner.token")));
            for key in ["port", "binary", "config"] { assert_eq!(updated[key], settings[key]); }
            let once = fs::read(&managed).unwrap();
            migrate_builtin_model_key(root.path(), &managed).unwrap();
            assert_eq!(fs::read(&managed).unwrap(), once);
        }
        let custom = serde_json::json!({"port":55598,"model_key_file":root.path().join("explicit-custom.key")});
        atomic_json(&managed, &custom).unwrap();
        let before = fs::read(&managed).unwrap();
        migrate_builtin_model_key(root.path(), &managed).unwrap();
        assert_eq!(fs::read(managed).unwrap(), before, "Do not replace an explicitly configured custom key");
    }

    #[test]
    fn restart_keeps_identity_and_journal_and_requires_the_new_instance() {
        let id = RunnerId::new();
        let mut runner = fixture(id, "http://factory.invalid");
        let request = RequestId::new();
        runner.restarting = Some(request);
        let dir = tempfile::tempdir().unwrap();
        atomic_json(&dir.path().join("local-runners.json"), &vec![runner.clone()]).unwrap();
        let restored = read_catalog(dir.path()).unwrap();
        assert_eq!(restored[0].id, id);
        assert_eq!(restored[0].device, runner.device);
        assert_eq!(restored[0].server, runner.server);
        assert_eq!(restored[0].restarting, Some(request));
        assert!(!restored[0].removed);
        let expected = InstanceId::new();
        let mut endpoint=factory_platform::runner_control::Endpoint {
            port:1,secret:String::new(),pid:1,runner:id.to_string(),server:runner.server.clone(),
            journal:dir.path().join("runner.sqlite3"),instance_id:Some(InstanceId::new().to_string()),
        };
        assert!(!restart_confirmed(&endpoint,Some(expected)));
        endpoint.instance_id=None;
        assert!(!restart_confirmed(&endpoint,Some(expected)));
        assert!(restart_confirmed(&endpoint,None),"Existing processes can be adopted without a Factory request");
        endpoint.instance_id=Some(expected.to_string());
        assert!(restart_confirmed(&endpoint,Some(expected)));
    }

    #[test]
    fn work_metadata_remains_available_for_removal_without_gating_restart() {
        let app = crate::tests::fixture();
        let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
        let id = snapshot.runners[0].id;
        snapshot.commands[0].state = CommandState::Pending;
        snapshot.streams[0].status = StreamState::Queued;
        snapshot.commands[0].agent_progress = None;
        assert!(busy(&snapshot, id), "Removal must still reject queued work");
        snapshot.commands[0].state = CommandState::Accepted;
        assert!(busy(&snapshot, id));
        snapshot.streams[0].status = StreamState::Running;
        assert!(busy(&snapshot, id));
    }

    #[test]
    fn startup_failure_includes_bounded_log_content_not_just_the_path() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("factory-runner.log");
        fs::write(
            &path,
            format!("{}\nError: konkrete Startursache", "x".repeat(20_000)),
        )
        .unwrap();
        let diagnostic = startup_diagnostic(root.path(), "Test-Runner");
        assert!(diagnostic.contains("Test-Runner wurde beim Start beendet"));
        assert!(diagnostic.contains("Error: konkrete Startursache"));
        assert!(diagnostic.contains(&path.display().to_string()));
        assert!(diagnostic.len() < 17_000);
    }

    #[test]
    fn registration_rejection_is_classified_as_server_incompatibility() {
        assert!(incompatible_registration(&anyhow::anyhow!(
            "Runner wurde beim Start beendet: Factory rejected the runner registration"
        )));
        assert!(!incompatible_registration(&anyhow::anyhow!(
            "Gespeicherter Runner-Zugang fehlt"
        )));
    }

    #[test]
    fn local_factory_notice_uses_the_latest_failure_and_keeps_http_details_in_diagnostics() {
        let port = "Factory-OpenCode kann 127.0.0.1:55598 nicht öffnen\nCaused by: os error 10048";
        let access = "Factory-Modellzugang nicht verfügbar\nHTTP 401 Unauthorized http://127.0.0.1:17433/v1/model-gateway/catalog";
        let message = local_factory_runner_notice(&format!("Error: {port}\nError: {access}"));
        assert!(message.contains("Runner-Zugang wird abgelehnt"));
        assert!(!message.contains("401") && !message.contains("17433") && !message.contains("55598"));
        let message = local_factory_runner_notice(&format!("Error: {access}\nError: {port}"));
        assert!(message.contains("OpenCode-Port"));
        assert!(!message.contains("Zugang wird abgelehnt"));
    }

    #[test]
    fn catalog_survives_restart_and_keeps_removal_intent_and_factory_scope() {
        let root = tempfile::tempdir().unwrap();
        let mut a = fixture(RunnerId::new(), "https://factory-a.example");
        let mut b = fixture(RunnerId::new(), "https://factory-b.example");
        a.removing = true;
        b.removed = true;
        let path = root.path().join("local-runners.json");
        atomic_json(&path, &vec![a.clone(), b.clone()]).unwrap();
        let restored = read_catalog(root.path()).unwrap();
        assert_eq!(restored[0].id, a.id);
        assert!(restored[0].removing);
        assert!(restored[0].visible(&a.server));
        assert!(!restored[0].visible(&b.server));
        assert!(!restored[1].visible(&b.server));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn corrupt_catalog_is_not_silently_replaced() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("local-runners.json");
        fs::write(&path, "not a catalog").unwrap();
        assert!(read_catalog(root.path()).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "not a catalog");
    }

    #[test]
    fn simultaneous_guis_cannot_manage_the_same_processes_twice() {
        let root = tempfile::tempdir().unwrap();
        let first = lock(root.path()).unwrap();
        let error = lock(root.path()).unwrap_err();
        assert!(matches!(action_outcome(Err(error), "https://factory.example", true, true),
            Outcome::RetryRestore { server } if server == "https://factory.example"));
        drop(first);
        assert!(lock(root.path()).is_ok());
        assert!(!lock(&root.path().join("missing")).unwrap_err().is::<CatalogBusy>());
    }

    #[test]
    fn runner_confirmation_distinguishes_factory_retries_from_real_failures() {
        fn response(code: u16) -> anyhow::Error {
            ClientError::Http { status: code.try_into().unwrap(), code: None, current_revision: None, detail: None }.into()
        }

        for error in [ClientError::Transport.into(), ClientError::RequestTimeout.into(),
            ClientError::DesktopSnapshotTimeout.into(), response(429), response(503)] {
            assert!(factory_temporarily_unavailable(&error));
            assert!(builtin_start_error(error).is_none());
        }
        for error in [response(401), response(403), ClientError::InvalidResponse.into()] {
            assert!(!factory_temporarily_unavailable(&error));
            assert!(builtin_start_error(error).is_some());
        }
        let pending = || ConfirmationPending("Waiting for OpenCode".into()).into();
        assert!(builtin_start_error(pending()).is_none());
        assert!(matches!(action_outcome(Err(pending()), "https://factory.example", false, true),
            Outcome::Waiting(message) if message == "Waiting for OpenCode"));
    }

    #[test]
    fn process_adoption_requires_exact_id_server_and_journal_arguments() {
        let runner = fixture(RunnerId::new(), "https://factory.example");
        let journal = Path::new("/private/runner.sqlite3");
        let args: Vec<String> = [
            "factory-runner",
            "--server",
            &runner.server,
            "--id",
            &runner.id.to_string(),
            "--journal",
            "/private/runner.sqlite3",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert!(arguments_match(&args, &runner, journal));
        assert!(!arguments_match(
            &args,
            &runner,
            Path::new("/other/runner.sqlite3")
        ));
        let other = fixture(RunnerId::new(), &runner.server);
        assert!(!arguments_match(&args, &other, journal));
        let mut other_factory = runner.clone();
        other_factory.server = "https://other.example".into();
        assert!(!arguments_match(&args, &other_factory, journal));
        // Merely mentioning the values in unrelated arguments does not establish ownership.
        assert!(!arguments_match(&[args.join(" ")], &runner, journal));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn process_identity_parser_handles_parentheses_and_rejects_foreign_processes() {
        let fields = (3..=22)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        let stat = format!("123 (name with ) parentheses) {fields}");
        assert_eq!(start_ticks(&stat).unwrap(), "22");
        assert!(start_ticks("123 (bad) S").is_err());
        let identity = process(std::process::id()).unwrap();
        let runner = fixture(RunnerId::new(), "https://factory.example");
        assert!(!owns_process(
            &identity,
            &runner,
            Path::new("/private/runner.sqlite3")
        ));
        let mut recycled = identity;
        recycled.started = "0".into();
        assert!(!owns_process(
            &recycled,
            &runner,
            Path::new("/private/runner.sqlite3")
        ));
    }

    #[test]
    fn unfinished_commands_and_paused_or_uncertain_work_block_removal() {
        let app = crate::tests::fixture();
        let mut snapshot = app.snapshot.unwrap().as_ref().clone();
        let id = snapshot.runners[0].id;
        assert!(busy(&snapshot, id));
        assert!(!busy(&snapshot, RunnerId::new()));
        snapshot.commands[0].state = CommandState::Succeeded;
        for state in [
            StreamState::Running,
            StreamState::WaitingInput,
            StreamState::Paused,
            StreamState::Blocked,
            StreamState::Review,
            StreamState::Failed,
        ] {
            snapshot.streams[0].status = state;
            assert!(busy(&snapshot, id), "{state:?}");
        }
        snapshot.streams[0].status = StreamState::Completed;
        assert!(!busy(&snapshot, id));
        snapshot.commands[0].state = CommandState::Pending;
        assert!(busy(&snapshot, id));
    }
}
