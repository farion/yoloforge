//! Durable, owner-verified desktop runner processes. Closing the GUI never stops them.
use anyhow::{bail, ensure, Context, Result};
use factory_core::*;
use factory_protocol::{
    client::{ClientError, FactoryClient},
    *,
};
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
    /// Local control is ready, but Factory may still show the previous process.
    #[serde(skip)]
    pub startup: Option<Startup>,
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
            let old = crate::persistence::data_dir()?
                .join("runners")
                .join(self.id.to_string());
            if cfg!(windows) && !old.try_exists()? {
                factory_platform::runner_paths::root(self.id)?
            } else {
                old
            }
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
    RetryRestore {
        server: String,
    },
    Failed {
        diagnostic: String,
        message: Option<String>,
    },
}

#[derive(Debug)]
struct ConfirmationPending(String);
impl std::error::Error for ConfirmationPending {}

impl std::fmt::Display for ConfirmationPending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug)]
struct CatalogBusy;
impl std::error::Error for CatalogBusy {}

impl std::fmt::Display for CatalogBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::tr!(
            "Lokale Runner werden bereits von einer anderen GUI verwaltet"
        ))
    }
}

#[derive(Debug)]
struct RestoreDeferred;
impl std::error::Error for RestoreDeferred {}

impl std::fmt::Display for RestoreDeferred {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Local runner restore will retry automatically")
    }
}

pub(crate) fn builtin_start_error(error: anyhow::Error) -> Option<String> {
    // The catalog will be reconciled after connecting to the healthy local Factory.
    (!error.is::<ConfirmationPending>()
        && !error.is::<RestoreDeferred>()
        && !error.is::<CatalogBusy>()
        && !factory_temporarily_unavailable(&error))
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

mod startup;
pub(crate) use startup::{reconcile, Startup};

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
    ensure!(
        login.is_absolute(),
        crate::tr!("Der Ordner der Claude-Code-Anmeldung muss absolut sein.")
    );
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(settings)?)?;
    value
        .as_object_mut()
        .context(crate::tr!("Die Runner-Einstellungen sind ungültig."))?
        .insert(
            "claude_agent_config_dir".into(),
            serde_json::to_value(login)?,
        );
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
    if !running {
        return Ok(false);
    }
    let settings = root.join("managed-opencode.json");
    if !settings.is_file() {
        return Ok(false);
    }
    let settings: serde_json::Value = serde_json::from_slice(&fs::read(settings)?)?;
    let Some(login) = settings["claude_agent_config_dir"].as_str() else {
        return Ok(false);
    };
    let runtime = if factory_platform::runner_paths::compact(root) {
        root.join("o")
    } else if cfg!(windows) && root.ends_with("local") {
        factory_platform::runner_paths::root(id)?.join("o")
    } else {
        root.join(format!("opencode-{id}"))
    };
    let config = runtime.join("config/opencode/opencode.jsonc");
    if !config.is_file() {
        return Ok(false);
    } // First startup already loads consent.
    let active: serde_json::Value = serde_json::from_slice(&fs::read(config)?)?;
    let allowed = active["policies"]
        .as_array()
        .and_then(|rules| {
            rules
                .iter()
                .rev()
                .find(|rule| rule["action"] == "provider.use" && rule["resource"] == "claude-agent")
        })
        .is_some_and(|rule| rule["effect"] == "allow");
    Ok(!allowed || active["providers"]["claude-agent"]["settings"]["configDir"] != login)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/local_runners/support/claude_agent_consent_keeps_the_runner_settings.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/local_runners/support/claude_consent_restarts_only_until_process_configuration_matches.rs"));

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
        Ok(()) => {}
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
            Err(fs::TryLockError::Error(error)) => {
                return Err(error).with_context(|| path.display().to_string())
            }
        }
    }
    Ok(true)
}

async fn await_runner_unlock(root: &Path) -> Result<()> {
    while !runner_locks_released(root)? {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

async fn wait_for_runner_release(root: &Path) -> Result<()> {
    // Let other catalog operations proceed while the old process drains.
    tokio::time::timeout(Duration::from_secs(5), await_runner_unlock(root))
        .await
        .map_err(|_| RestoreDeferred)?
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/local_runners/support/replacement_waits_for_control_lock_even_after_journal_release.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/local_runners/support/replacement_checks_journal_without_requiring_a_control_file.rs"));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/local_runners/support/runner_lock_io_errors_are_not_reported_as_release.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/local_runners/support/restart_wait_remains_pending_until_control_release.rs"
));

async fn restart(runner: &LocalRunner) -> Result<()> {
    ensure!(
        !runner.removing,
        crate::tr!("Dieser Runner wird gerade entfernt")
    );
    let root = runner.root()?;
    // Validate all local prerequisites before stopping an existing process.
    runner_executable()?;
    ensure!(
        root.join("runner.token").is_file(),
        crate::tr!("Gespeicherter Runner-Zugang fehlt")
    );
    let instance: InstanceId = runner
        .restarting
        .context(crate::tr!("Neustartauftrag fehlt"))?
        .to_string()
        .parse()?;
    // Resume an interrupted local restart without stopping the replacement again.
    if control_endpoint(runner, &root)?.is_some_and(|endpoint| {
        restart_confirmed(&endpoint, Some(instance)) && endpoint.request("ping").is_ok()
    }) {
        return Ok(());
    }
    stop(runner).await?;
    wait_for_runner_release(&root).await?;
    start_instance(runner, Some(instance))?;
    confirm_start(runner, Some(instance)).await?;
    Ok(())
}

fn restart_confirmed(
    endpoint: &factory_platform::runner_control::Endpoint,
    expected: Option<InstanceId>,
) -> bool {
    expected.is_none_or(|expected| {
        endpoint.instance_id.as_deref() == Some(expected.to_string().as_str())
    })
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
    ensure!(
        (32..=100).contains(&credential.token.len())
            && credential.token.bytes().all(|byte| byte.is_ascii_graphic()),
        crate::tr!(
            "Gespeicherter Runner-Zugang ist beschädigt. Unter Settings die Geräte/Zugänge prüfen."
        )
    );
    Ok(())
}

fn read_runner_token(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(metadata) => {
            ensure!(
                metadata.is_file() && metadata.len() <= 130,
                crate::tr!("Runner-Zugang muss eine private reguläre Datei sein.")
            );
            factory_platform::ensure_private(path)?;
            Ok(Some(
                fs::read_to_string(path)?
                    .trim_end_matches(['\n', '\r'])
                    .to_owned(),
            ))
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
    let configured = settings
        .get("model_key_file")
        .and_then(serde_json::Value::as_str)
        .map(PathBuf::from);
    let target = root.join("runner.token");
    let legacy = [
        root.join("token"),
        root.join("factory.sqlite3.opencode/model.key"),
    ];
    let same_path = |a: &Path, b: &Path| {
        a == b
            || a.canonicalize()
                .ok()
                .zip(b.canonicalize().ok())
                .is_some_and(|(a, b)| a == b)
    };
    if configured
        .as_ref()
        .is_some_and(|path| same_path(path, &target))
    {
        return Ok(());
    }
    if configured
        .as_ref()
        .is_some_and(|path| !legacy.iter().any(|known| same_path(path, known)))
    {
        return Ok(());
    }
    ensure!(
        settings.is_object(),
        crate::tr!("Ungültige lokale Runner-Konfiguration")
    );
    settings["model_key_file"] = serde_json::json!(target);
    atomic_json(managed, &settings)
}

async fn remove(
    client: &FactoryClient,
    runners: &mut [LocalRunner],
    index: usize,
    catalog: &Path,
) -> Result<()> {
    // Persist removal intent before touching the process, so a GUI crash cannot
    // resurrect a runner whose removal was confirmed.
    runners[index].removing = true;
    atomic_json(catalog, &runners)?;
    if let Err(error) = client.remove_runner(runners[index].id).await {
        use factory_protocol::client::ClientError;
        let never_enrolled = runners[index].device.is_none()
            && matches!(
                &error,
                ClientError::Http {
                    code: Some(ErrorCode::NotFound),
                    ..
                }
            );
        if !never_enrolled {
            if matches!(
                &error,
                ClientError::Http {
                    code: Some(ErrorCode::WorkConflict),
                    ..
                }
            ) {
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
    let result = async {
        let dir = config_dir()?;
        let catalog = dir.join("local-runners.json");
        let mut pending = None;
        loop {
            let guard = match lock(&dir) {
                Err(error) if pending.is_some() && error.is::<CatalogBusy>() => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
                result => result?,
            };
            let mut runners = read_catalog(&dir)?;
            let index = runners
                .iter()
                .position(|runner| runner.id == id && runner.visible(server))
                .context(crate::tr!("Dieser Runner wird nicht von der GUI verwaltet"))?;
            if pending.is_some() && pending != runners[index].restarting {
                // Another GUI completed or superseded this request while we waited.
                return Ok(None);
            }
            if runners[index].restarting.is_none() {
                runners[index].restarting = Some(RequestId::new());
                atomic_json(&catalog, &runners)?;
            }
            match restart(&runners[index]).await {
                Err(error) if error.root_cause().is::<RestoreDeferred>() => {
                    pending = runners[index].restarting;
                    let root = runners[index].root()?;
                    drop(guard);
                    // Manual restarts also run offline. Wait locally without
                    // resending stop or holding the catalog during a long drain.
                    await_runner_unlock(&root).await?;
                }
                result => {
                    result?;
                    runners[index].restarting = None;
                    atomic_json(&catalog, &runners)?;
                    return Ok(None);
                }
            }
        }
    }
    .await;
    let mut runners = load().ok();
    if let Some(runner) = runners
        .iter_mut()
        .flatten()
        .find(|r| r.id == id && r.visible(server))
    {
        runner.startup = Some(Startup::confirmed(runner, result.as_ref().err()));
    }
    Report {
        runners,
        outcome: action_outcome(result, server, false, true),
    }
}

pub async fn perform(client: &FactoryClient, server: &str, action: Action) -> Report {
    if let Action::Restart { id } = action {
        return perform_restart(server, id).await;
    }
    let restoring = matches!(&action, Action::Restore);
    let granting_claude = matches!(&action, Action::GrantClaude { .. });
    let starts_runner = restoring || matches!(&action, Action::Add | Action::Restart { .. });
    let mut starts = std::collections::BTreeMap::new();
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
                    startup: None,
                    device: None,
                    legacy: false,
                    builtin: false,
                };
                // Reserve the identity durably before creating credentials or processes.
                runners.push(runner.clone());
                atomic_json(&catalog, &runners)?;
                let created=create(client, &mut runner).await;
                if let Err(error)=&created {starts.insert(id,Startup::Failed(format!("{error:#}")));}
                created?;
                *runners.last_mut().unwrap() = runner.clone();
                atomic_json(&catalog, &runners)?;
                let started=start_and_confirm(client, &runner).await;
                if !started.as_ref().is_err_and(|error| error.is::<RestoreDeferred>()) {
                    starts.insert(id,Startup::confirmed(&runner,started.as_ref().err()));
                }
                started?;
                None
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
                    let runner=&runners[index];
                    if !runner.removing && !runner.removed && !restored.as_ref().is_err_and(|e|
                        e.is::<RestoreDeferred>() || e.is::<ConfirmationPending>()) {
                        starts.insert(runner.id,Startup::confirmed(runner,restored.as_ref().err()));
                    }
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
        runners: load().ok().map(|mut runners| {
            for runner in &mut runners {
                runner.startup = starts.remove(&runner.id);
            }
            runners
        }),
        outcome: if granting_claude {
            match result {
                Ok(Some(message)) => Outcome::ClaudeConsentSaved(message),
                result => action_outcome(result, server, restoring, starts_runner),
            }
        } else {
            action_outcome(result, server, restoring, starts_runner)
        },
    }
}

fn action_outcome(
    result: Result<Option<String>>,
    server: &str,
    restoring: bool,
    starts_runner: bool,
) -> Outcome {
    match result {
        Ok(message) => Outcome::Finished(message),
        Err(error) if error.is::<RestoreDeferred>() || (restoring && error.is::<CatalogBusy>()) => {
            Outcome::RetryRestore {
                server: server.into(),
            }
        }
        Err(error) if error.is::<ConfirmationPending>() => Outcome::Waiting(
            error
                .downcast_ref::<ConfirmationPending>()
                .unwrap()
                .0
                .clone(),
        ),
        Err(error) => Outcome::Failed {
            message: runner_action_message(starts_runner, &error),
            diagnostic: format!("{error:#}"),
        },
    }
}

fn runner_action_message(starts_runner: bool, error: &anyhow::Error) -> Option<String> {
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
            startup: None,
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
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/local_runners/support/fixture.rs"
));

#[cfg(test)]
#[path = "../tests/unit/local_runners/tests.rs"]
mod tests;

#[path = "local_runners/lifecycle.rs"]
mod lifecycle;
#[path = "local_runners/process_identity.rs"]
mod process_identity;
use lifecycle::confirm_start;
use lifecycle::factory_temporarily_unavailable;
use lifecycle::start_and_confirm;
use lifecycle::start_instance;
#[cfg(test)]
use lifecycle::startup_diagnostic;
use lifecycle::stop;
#[cfg(any(target_os = "linux", test))]
#[cfg(test)]
use process_identity::arguments_match;
use process_identity::control_endpoint;
use process_identity::find_process;
#[cfg(target_os = "linux")]
use process_identity::owns_process;
#[cfg(target_os = "linux")]
#[cfg(test)]
use process_identity::process;
use process_identity::runner_executable;
#[cfg(target_os = "linux")]
#[cfg(test)]
use process_identity::start_ticks;
