use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use factory_core::*;
use factory_protocol::client::FactoryClient;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
mod format;
mod bridge;
pub(crate) mod workspace;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// A failed startup read must never authorize saving the fallback snapshot,
    /// even if the original file becomes readable again before shutdown.
    #[serde(skip)]
    pub(crate) load_error: Option<String>,
    pub workspaces: Vec<workspace::Window>,
    /// Historical delivery journal imported by the bridge, never an executable outbox.
    pub bridge_retired_delivery: Option<serde_json::Value>,
    pub local_copies: Vec<LocalCopy>,
    pub local_copy_migrations: std::collections::BTreeSet<(String,ProjectId)>,
    pub merger_drafts: Vec<MergerDraft>,
    pub merger_submissions: Vec<MergerSubmission>,
    pub language: crate::i18n::Language,
    pub task_keep_open: bool,
    pub task_as_draft: bool,
    pub hide_overview_session_activity: bool,
    /// Local device presentation only; never part of a Factory request.
    pub sidebar_collapsed: bool,
    /// Explicit consent for this desktop's Factory; only a path, never a token.
    pub local_factory_claude_login: Option<PathBuf>,
    pub cached_projects: Vec<CachedProjects>,
    pub offline_tasks: Vec<OfflineTask>,
    pub session_prompts: Vec<SessionPromptDraft>,
    pub pending_chat_prompts: std::collections::BTreeMap<u64, String>,
    pub archived_orchestrator_failures: std::collections::BTreeSet<CommandId>,
    pub server: String,
    pub credential_file: Option<PathBuf>,
    pub project: Option<ProjectId>,
    pub page: crate::model::Page,
    pub desktop_notifications: bool,
    pub task_drafts: Vec<TaskDraft>,
    pub direct_intent_drafts: Vec<DirectIntentDraft>,
    /// Local presentation state: successfully confirmed actions.
    pub executed_direct_actions: std::collections::BTreeSet<(String, CommandId, String)>,
    pub pending_direct_actions: std::collections::BTreeMap<u64, (String, CommandId, String)>,
    pub pending: Vec<PendingWrite>,
    pub question_drafts: Vec<QuestionDraft>,
    pub form_drafts: Vec<FormDraft>,
    pub project_saves: Vec<crate::project_settings::StoredSave>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct DirectIntentDraft {
    pub direct: CommandId,
    pub draft: TaskDraft,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalCopy {
    #[serde(default)]
    pub import_existing: bool,
    pub server: String,
    pub project: ProjectId,
    pub path: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerDraft {
    pub server: String,
    pub project: ProjectId,
    pub prompt: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergerSubmission {
    pub server: String,
    pub project: ProjectId,
    pub local_request: u64,
    pub request: RequestId,
    pub prompt: String,
    pub command: Option<CommandId>,
}
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/persistence/support/retired_sidebar_pages_restore_to_their_replacements.rs"));
impl Settings {
    pub(crate) fn from_startup(loaded: &Result<Self>) -> Self {
        match loaded {
            Ok(settings) => settings.clone(),
            Err(error) => Self { load_error: Some(format!("{error:#}")), ..Self::default() },
        }
    }

    pub fn startup_server(&self, requested: String) -> String {
        if requested.is_empty() {
            self.server.clone()
        } else {
            requested
        }
    }

    pub fn credential_for(&self, server: &str) -> Option<&PathBuf> {
        if self.server.trim_end_matches('/') == server.trim_end_matches('/') {
            self.credential_file.as_ref()
        } else {
            None
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct CachedProjects {
    pub server: String,
    pub projects: Vec<Project>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct OfflineTask {
    pub id: RequestId,
    pub draft: TaskDraft,
    pub project_name: String,
    #[serde(default)]
    pub edit: Option<TaskDraft>,
    #[serde(default)]
    pub sync_request: Option<u64>,
    #[serde(default)]
    pub sync_error: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct SessionPromptDraft {
    pub id: RequestId,
    pub draft: TaskDraft,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct FormDraft {
    pub server: String,
    pub title: String,
    pub help: String,
    pub method: String,
    pub path: String,
    pub body: serde_json::Value,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct QuestionDraft {
    pub server: String,
    pub question: QuestionId,
    pub values: std::collections::BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub custom_answers: std::collections::BTreeMap<String, CustomQuestionAnswer>,
    pub decision: String,
    #[serde(default)]
    pub images: Vec<PromptImage>,
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomQuestionAnswer {
    pub selected: bool,
    pub text: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct PendingWrite {
    #[serde(default)]
    pub import_existing: bool,
    #[serde(default)]
    pub local_copy_path: Option<String>,
    pub id: u64,
    pub server: String,
    pub method: String,
    pub path: String,
    pub body: serde_json::Value,
    pub label: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct TaskDraft {
    #[serde(default)]
    pub base: Option<TaskDraftBase>,
    #[serde(default)]
    pub queue_resolution: Option<DraftQueueResolution>,
    #[serde(default)]
    pub edit_token: Option<RequestId>,
    pub server: String,
    pub project: ProjectId,
    pub ticket: Option<TicketId>,
    pub revision: Revision,
    pub prompt: String,
    pub images: Vec<PromptImage>,
    pub files: Vec<PromptFile>,
    pub requested_session: Option<CommandId>,
    #[serde(default)]
    pub requested_runner: Option<factory_core::RunnerId>,
    #[serde(default)]
    pub include_project_knowledge: bool,
    #[serde(default)]
    pub grill_me: Option<bool>,
    #[serde(default)]
    pub implementer: Option<factory_protocol::models::ModelSelection>,
    #[serde(default)]
    pub reasoning: factory_core::Reasoning,
    #[serde(default)]
    pub local_mcps: Option<Vec<String>>,
    #[serde(default)]
    pub model_loaded: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TaskDraftBase {
    pub content: String,
    pub model_known: bool,
    pub implementer: Option<factory_protocol::models::ModelSelection>,
    #[serde(default)]
    pub reasoning: factory_core::Reasoning,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftQueueResolution {
    Conflict,
    LocalCopySaved,
}

impl TaskDraft {
    /// Reuse the queue's baseline comparison when reopening an editor as well.
    /// A reservation/metadata revision is not a content conflict.
    pub(crate) fn rebase_onto(&self, fresh: &Self) -> Option<Self> {
        let mut local = self.clone();
        if !local.model_loaded {
            local.implementer = fresh.implementer.clone();
            local.reasoning = fresh.reasoning.clone();
        }
        if local.local_mcps.is_none() { local.local_mcps = fresh.local_mcps.clone(); }
        let content = local.content_digest();
        let same = content == fresh.content_digest() && local.implementer == fresh.implementer && local.reasoning == fresh.reasoning;
        let unchanged = self.base.as_ref().is_some_and(|base|
            base.content == content && (!self.model_loaded
                || base.model_known && base.implementer == self.implementer && base.reasoning == self.reasoning));
        let server_unchanged = self.base.as_ref().is_some_and(|base|
            base.content == fresh.content_digest() && (if base.model_known {
                base.implementer == fresh.implementer && base.reasoning == fresh.reasoning
            } else { !self.model_loaded }));
        if same || unchanged { return Some(fresh.clone()); }
        if !server_unchanged { return None; }
        local.revision = fresh.revision;
        local.base = fresh.base.clone();
        local.edit_token = fresh.edit_token;
        local.model_loaded = fresh.model_loaded;
        local.queue_resolution = None;
        Some(local)
    }

    pub fn content_digest(&self) -> String {
        let mut hash = Sha256::new();
        serde_json::to_writer(&mut hash, &(
            &self.prompt, &self.images, &self.files, self.requested_session, &self.local_mcps,
        )).expect("draft content is serializable");
        if self.include_project_knowledge {
            hash.update(b"include-project-knowledge");
        }
        if self.grill_me == Some(true) {
            hash.update(b"grill-me");
        }
        if let Some(runner) = self.requested_runner {
            hash.update(b"requested-runner");
            hash.update(runner.to_string());
        }
        format!("{:x}", hash.finalize())
    }
}

pub fn data_dir() -> Result<PathBuf> {
    #[cfg(test)]
    return test_data_dir();
    #[cfg(not(test))]
    {
    let dirs = directories::ProjectDirs::from("de", "yoloforge", "YoloForge")
        .context(crate::tr!("Kein Benutzerverzeichnis verfügbar"))?;
    let path = dirs.data_local_dir().to_path_buf();
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    factory_platform::private_dir(&path)?;
    Ok(path)
    }
}
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/persistence/support/test_data_dir.rs"));
pub fn load_settings() -> Result<Settings> {
    format::load_settings_in(&data_dir()?)
}

/// Connection preferences are independent of window state and drafts.
/// An explicit disconnect overrides the saved desktop connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RememberedFactory {
    /// Set explicitly in the current on-disk format.
    #[serde(default)]
    pub local: Option<bool>,
    pub server: String,
    pub credential_file: PathBuf,
}

impl RememberedFactory {
    pub(crate) fn starts_local(&self) -> bool {
        self.local == Some(true)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum RememberedConnection {
    Connected(RememberedFactory),
    Disconnected(()),
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/persistence/support/remembered_connection_survives_unrelated_settings_writes_and_bad_desktop_json.rs"));

pub(crate) fn load_remembered_factory() -> Result<Option<RememberedConnection>> {
    read_remembered_factory(&data_dir()?)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/persistence/support/stateless_disconnect_overrides_legacy_credentials_and_reconnect_restores_them.rs"));

fn read_remembered_factory(directory: &Path) -> Result<Option<RememberedConnection>> {
    format::load_connection_in(directory)
}

pub(crate) fn save_remembered_factory(connection: &RememberedFactory) -> Result<()> {
    write_remembered_factory(&data_dir()?, &RememberedConnection::Connected(connection.clone()))
}

pub(crate) fn save_local_factory_choice() -> Result<()> {
    save_remembered_factory(&RememberedFactory {
        local: Some(true),
        server: LOCAL_FACTORY_URL.into(),
        credential_file: data_dir()?.join("local").join("token"),
    })
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/persistence/support/local_factory_choice_survives_restart_before_startup_finishes_and_disconnect_clears_it.rs"));

pub(crate) fn save_disconnected_factory() -> Result<()> {
    write_remembered_factory(&data_dir()?, &RememberedConnection::Disconnected(()))
}

fn write_remembered_factory(directory: &Path, connection: &RememberedConnection) -> Result<()> {
    format::save_connection_in(directory, connection)
}

impl Settings {
    pub(crate) fn apply_remembered_factory(&mut self, connection: RememberedConnection) {
        match connection {
            RememberedConnection::Connected(connection) => {
                self.server = connection.server;
                self.credential_file = Some(connection.credential_file);
            }
            RememberedConnection::Disconnected(()) => {
                self.server.clear();
                self.credential_file = None;
            }
        }
    }
}

pub fn desktop_client_id() -> Result<RequestId> {
    desktop_client_id_in(&data_dir()?)
}

/// Publish a fully written identity atomically, including simultaneous first
/// starts. A corrupt/unreadable identity is an error, never silently replaced.
fn desktop_client_id_in(directory: &Path) -> Result<RequestId> {
    let path = directory.join("desktop-client-id");
    let read = || -> Result<RequestId> {
        fs::read_to_string(&path)?
            .trim()
            .parse()
            .context(crate::tr!("Gespeicherte Desktop-ID ist ungültig; Datei wurde nicht verändert"))
    };
    match fs::read_to_string(&path) {
        Ok(id) => return id.trim().parse().context(crate::tr!("Gespeicherte Desktop-ID ist ungültig; Datei wurde nicht verändert")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context(crate::tr!("Desktop-ID konnte nicht gelesen werden")),
    }
    format::validate_before_identity_or_token_write(directory)?;
    let id = RequestId::new();
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(id.to_string().as_bytes())?;
    temporary.as_file().sync_all()?;
    match temporary.persist_noclobber(&path) {
        Ok(_) => {
            factory_platform::sync_dir(directory)?;
            Ok(id)
        }
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => read(),
        Err(error) => Err(error).context(crate::tr!("Desktop-ID konnte nicht dauerhaft gespeichert werden")),
    }
}
pub fn save_settings(settings: &Settings) -> Result<()> {
    format::save_settings_in(&data_dir()?, settings)
}

/// Credentials are separate from desktop drafts and readable only by their owner.
pub fn save_connection_token(server: &str, token: &str) -> Result<PathBuf> {
    format::validate_before_identity_or_token_write(&data_dir()?)?;
    let dirs = directories::ProjectDirs::from("de", "yoloforge", "YoloForge")
        .context(crate::tr!("Kein Benutzerverzeichnis verfügbar"))?;
    save_connection_token_in(dirs.config_dir(), server, token)
}

fn save_connection_token_in(directory: &Path, server: &str, token: &str) -> Result<PathBuf> {
    if let Some(parent) = directory.parent() { fs::create_dir_all(parent)?; }
    factory_platform::private_dir(directory)?;
    let path = directory.join(format!("connection-{:x}.token", Sha256::digest(server.as_bytes())));
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    factory_platform::private_file(temporary.path())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporary.as_file().set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    temporary.write_all(token.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(&path).context(crate::tr!("Zugangstoken konnte nicht gespeichert werden"))?;
    factory_platform::sync_dir(directory)?;
    Ok(path)
}

pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .context(crate::tr!("Datei existiert bereits oder kann nicht angelegt werden"))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub async fn download_file(
    client: &FactoryClient,
    command: CommandId,
    hash: &str,
    name: &str,
) -> Result<String> {
    let index = client.archive_files(command, None).await?;
    let meta = index
        .files
        .iter()
        .find(|f| f.sha256 == hash)
        .context(crate::tr!("Datei nicht mehr verfügbar"))?;
    download_archive_bytes(client,command,meta,name,false).await
}

pub async fn download_archive_bytes(client: &FactoryClient, command: CommandId, meta: &ArchiveBlob, name: &str, child: bool) -> Result<String> {
    let hash=&meta.sha256;
    ensure!(
        meta.bytes <= ARCHIVE_BLOB_LIMIT,
        crate::tr!("Datei überschreitet Exportgrenze")
    );
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < meta.bytes {
        let chunk = if child { client.subagent_asset_chunk(command, hash, bytes.len() as u64).await? }
            else { client.archive_file_chunk(command, hash, bytes.len() as u64).await? };
        ensure!(
            (if child {chunk.file.sha256==*hash && chunk.file.bytes==meta.bytes} else {chunk.file==*meta})
                && chunk.offset == bytes.len() as u64,
            crate::tr!("Dateiidentität verändert")
        );
        let data = chunk.bytes().map_err(anyhow::Error::msg)?;
        ensure!(
            bytes.len() as u64 + data.len() as u64 <= meta.bytes,
            crate::tr!("Ungültige Dateigröße")
        );
        bytes.extend(data);
    }
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)) == *hash,
        crate::tr!("SHA256-Prüfung fehlgeschlagen")
    );
    let name = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(crate::tr!("Anhang"))
        .to_string();
    tokio::task::spawn_blocking(move || {
        if let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() {
            write_new(&path, &bytes)?;
            Ok(path.display().to_string())
        } else {
            Ok(crate::tr!("Export abgebrochen").into())
        }
    })
    .await?
}

pub fn image_bytes(image: &PromptImage) -> Vec<u8> {
    STANDARD.decode(&image.data).unwrap_or_default()
}

pub struct LocalConnection {
    pub runner_ready: bool,
    pub server: String,
    pub token: String,
    pub credential_file: PathBuf,
    pub runner_error: Option<String>,
}

pub const LOCAL_FACTORY_URL: &str = "http://127.0.0.1:17433";
include!(concat!(env!("OUT_DIR"), "/factory_runtime.rs"));

fn unpack_runtime(runtime: &[(&str, &[u8])], cache: &Path) -> Result<PathBuf> {
    let entries: Vec<_> = runtime.iter().map(|(name, payload)| (*name, *payload, Sha256::digest(payload))).collect();
    let mut fingerprint = Sha256::new();
    for (_, _, digest) in &entries { fingerprint.update(digest); }
    factory_platform::private_dir(cache)?;
    let destination = cache.join(format!("{:x}", fingerprint.finalize()));
    factory_platform::private_dir(&destination)?;
    let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .open(destination.join("extract.lock"))?;
    lock.lock()?;
    for (name, payload, digest) in entries {
        let size = payload.len() as u64;
        let path = if Path::new(name).extension().is_some() { destination.join(name) }
            else { destination.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)) };
        let present = if name.ends_with(".dll") { path.is_file() } else { factory_platform::is_executable(&path) };
        if present && factory_platform::ensure_private(&path).is_ok() {
            let mut existing = fs::File::open(&path)?;
            let mut hash = Sha256::new();
            if existing.metadata()?.len() == size && std::io::copy(&mut existing, &mut hash)? == size
                && hash.finalize() == digest
            {
                continue;
            }
        }
        let mut file = tempfile::NamedTempFile::new_in(&destination)?;
        file.write_all(payload)?;
        file.as_file().sync_all()?;
        factory_platform::set_private_executable(file.path())?;
        file.persist(&path)?;
    }
    Ok(destination)
}

pub(crate) fn embedded_image_bin() -> Result<Option<PathBuf>> {
    if EMBEDDED_VIPS.is_empty() { return Ok(None); }
    static BIN: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let mut bin = BIN.lock().unwrap_or_else(|p| p.into_inner());
    if bin.is_none() {
        *bin = Some(unpack_runtime(EMBEDDED_VIPS, &data_dir()?.join("image-runtime"))?);
    }
    Ok(bin.clone())
}

pub(crate) fn verify_local_runtime(cache: &Path) -> Result<()> {
    ensure!(EMBEDDED_RUNTIME.len() == 3, "Keine eingebettete Factory-Laufzeit");
    let directory = unpack_runtime(EMBEDDED_RUNTIME, cache)?;
    for (name, _) in EMBEDDED_RUNTIME {
        ensure!(std::process::Command::new(directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
            .arg("--version").status()?.success(), "{name} --version fehlgeschlagen");
    }
    #[cfg(windows)]
    {
        ensure!(!EMBEDDED_VIPS.is_empty(), "Missing embedded libvips");
        let bin = unpack_runtime(EMBEDDED_VIPS, &cache.join("image-runtime"))?;
        for name in ["vips.exe", "vipsheader.exe"] {
            ensure!(std::process::Command::new(bin.join(name)).arg("--version")
                .status()?.success(), "{name} --version failed");
        }
    }
    Ok(())
}

pub(crate) fn companion_binary(name: &str) -> Result<PathBuf> {
    static RUNTIME: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let gui = std::env::current_exe()?;
    if !EMBEDDED_RUNTIME.is_empty() {
        let mut cached = RUNTIME.lock().unwrap_or_else(|p| p.into_inner());
        if cached.is_none() {
            *cached = Some(unpack_runtime(EMBEDDED_RUNTIME, &data_dir()?.join("runtime"))?);
        }
        let directory = cached.as_ref().expect("initialized runtime path");
        return Ok(directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)));
    }
    // Never execute Cargo outputs on Windows: the running image would prevent
    // Cargo from replacing it on the next build. Reuse immutable runtime copies
    // so an already running service can keep its version while a new one builds.
    let directory = gui.parent().context(crate::tr!("Programmverzeichnis fehlt"))?;
    let source = directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    #[cfg(windows)]
    return development_companion(&source, name, &data_dir()?.join("runtime-development"));
    #[cfg(not(windows))]
    Ok(source)
}

#[cfg(any(windows, test))]
fn development_companion(source: &Path, name: &str, cache: &Path) -> Result<PathBuf> {
    let payload = match fs::read(source) {
        Ok(payload) => payload,
        // Optional OpenCode can still use the override or managed download;
        // callers retain their existing error for missing required binaries.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(source.to_path_buf()),
        Err(error) => return Err(error.into()),
    };
    factory_platform::private_dir(cache)?;
    let directory = unpack_runtime(&[(name, &payload)], &cache.join(name))?;
    Ok(directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
}

/// Release packages use their included runtime. Cargo development builds can
/// still fall back to the existing explicit override or managed download.
pub(crate) fn configure_bundled_opencode(command: &mut std::process::Command) -> Result<()> {
    let binary = companion_binary("opencode")?;
    if binary.is_file() {
        command.env("FACTORY_OPENCODE_BIN", binary);
    }
    Ok(())
}

type OwnedChildren = std::collections::BTreeMap<String, std::process::Child>;
static LOCAL_CHILDREN: std::sync::Mutex<Option<OwnedChildren>> =
    std::sync::Mutex::new(Some(std::collections::BTreeMap::new()));

pub(crate) struct LocalServicesGuard;
impl Drop for LocalServicesGuard {
    fn drop(&mut self) {
        let children = LOCAL_CHILDREN.lock().unwrap_or_else(|p| p.into_inner()).take();
        stop_owned(children.unwrap_or_default());
    }
}

fn stop_owned(mut children: OwnedChildren) {
    for child in children.values_mut() { drop(child.stdin.take()); }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !children.is_empty() && std::time::Instant::now() < deadline {
        children.retain(|_, child| !matches!(child.try_wait(), Ok(Some(_))));
        if !children.is_empty() { std::thread::sleep(std::time::Duration::from_millis(25)); }
    }
    for mut child in children.into_values() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

pub(crate) fn spawn_owned(name: String, command: &mut std::process::Command) -> Result<()> {
    let mut local = LOCAL_CHILDREN.lock().unwrap_or_else(|p| p.into_inner());
    let children = local.as_mut().context("YoloForge wird beendet")?;
    if name != "factoryd" {
        ensure!(children.contains_key("factoryd"), "Lokale Factory zuerst in dieser GUI starten");
    }
    if let Some(child) = children.get_mut(&name) {
        ensure!(child.try_wait()?.is_some(), "Lokaler Dienst wird bereits von dieser GUI verwaltet");
    }
    let child = command.stdin(std::process::Stdio::piped())
        .env(factory_platform::GUI_LIFETIME_PIPE, "1").spawn()?;
    children.insert(name, child);
    Ok(())
}

pub(crate) fn owns_local_runner(id: RunnerId, pid: u32) -> bool {
    LOCAL_CHILDREN.lock().unwrap_or_else(|p| p.into_inner()).as_mut()
        .and_then(|children| children.get_mut(&id.to_string()))
        .is_some_and(|child| child.id() == pid && matches!(child.try_wait(), Ok(None)))
}

#[cfg(not(test))]
struct LocalStartup(bool);
#[cfg(not(test))]
impl Drop for LocalStartup {
    fn drop(&mut self) {
        if self.0 {
            let children = LOCAL_CHILDREN.lock().unwrap_or_else(|p| p.into_inner())
                .as_mut().map(std::mem::take).unwrap_or_default();
            stop_owned(children);
        }
    }
}

fn factoryd_arguments(root: &Path, claude_login: Option<&Path>) -> Vec<String> {
    let mut arguments = vec!["--listen".into(), "127.0.0.1:17433".into(),
        "--database".into(), root.join("factory.sqlite3").display().to_string()];
    if let Some(login) = claude_login.filter(|login| login.is_absolute()).and_then(Path::to_str) {
        arguments.extend(["--claude-agent-config-dir".into(), login.into()]);
    }
    arguments
}

#[cfg(not(test))]
pub async fn start_local(progress: impl Fn(crate::local_startup::Step)) -> Result<LocalConnection> {
    use crate::local_startup::Step;
    progress(Step::Environment);
    // Reject unsupported local documents before creating tokens, identities or
    // service files, rather than discovering the fence after startup writes.
    let settings = load_settings()?;
    let root = data_dir()?.join("local");
    // Older installations used ordinary mkdir permissions. This directory is
    // application-owned; tighten only its own permissions, never its contents.
    factory_platform::repair_private_dir(&root)?;
    let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .open(root.join("gui-start.lock"))?;
    lock.try_lock().context("Die lokale Factory wird bereits gestartet")?;
    let owned = {
        let mut local = LOCAL_CHILDREN.lock().unwrap_or_else(|p| p.into_inner());
        match local.as_mut().and_then(|children| children.get_mut("factoryd")) {
            Some(child) => child.try_wait()?.is_none(),
            None => false,
        }
    };
    let token_path = root.join("token");
    if !token_path.exists() {
        write_new(
            &token_path,
            format!("{}{}", RequestId::new(), RequestId::new()).as_bytes(),
        )?;
        factory_platform::private_file(&token_path)?;
    }
    let token = fs::read_to_string(&token_path)?;
    let server = LOCAL_FACTORY_URL.to_string();
    let client = FactoryClient::new_desktop(&server, &token, desktop_client_id()?)?;
    let start = |binary: &str, arguments: &[String]| -> Result<()> {
        let executable = companion_binary(binary)?;
        ensure!(executable.is_file(), crate::tr!("Eingebettete Factory-Laufzeit fehlt: {}", binary));
        let log = OpenOptions::new()
            .append(true)
            .create(true)
            .open(root.join(format!("{binary}.log")))?;
        let mut command = std::process::Command::new(executable);
        configure_bundled_opencode(&mut command)?;
        command
            .args(arguments)
            .current_dir(&root)
            .env_remove("FACTORY_TOKEN")
            .env("FACTORY_TOKEN_FILE", &token_path)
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
        spawn_owned(binary.into(), &mut command)
    };
    let mut startup = LocalStartup(false);
    progress(Step::Server);
    if !owned {
        // Do not adopt a standalone server or leave it running on GUI exit.
        std::net::TcpListener::bind(("127.0.0.1", 17433)).context(
            crate::tr!("Port 17433 ist bereits belegt. Eine ältere lokale Factory bitte gezielt beenden; fremde Prozesse werden nicht verändert."))?;
        start("factoryd", &factoryd_arguments(&root, settings.local_factory_claude_login.as_deref()))?;
        startup.0 = true;
        let mut ready = false;
        for _ in 0..30 {
            if client.desktop_presence().await.is_ok() {
                ready = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
        ensure!(ready, crate::tr!("Lokaler Server startet nicht. Diagnose: {}", root.join("factoryd.log").display()));
    }
    progress(Step::Access);
    client.desktop_view(&factory_protocol::desktop_reads::ViewQuery {
        view:"metadata".into(),..Default::default()
    }).await.map_err(|error| anyhow::anyhow!("{}", crate::tr!("Lokaler Server auf Port 17433 läuft, ist aber nicht mit dieser GUI kompatibel oder nicht erreichbar ({error}). Eine ältere laufende factoryd-Version zuerst gezielt neu starten; es werden keine fremden oder laufenden Prozesse automatisch beendet.", error = error)))?;
    // The control API is healthy. Keep it reachable even when its worker cannot
    // authenticate/start, otherwise the user cannot open Settings to repair access.
    progress(Step::Runner);
    let runner_result = crate::local_runners::ensure_builtin(&client, &server, &root).await;
    let runner_ready = runner_result.is_ok();
    let runner_error = runner_result.err().and_then(crate::local_runners::builtin_start_error);
    startup.0 = false;
    Ok(LocalConnection {
        runner_ready,
        server,
        token,
        credential_file: token_path,
        runner_error,
    })
}

#[cfg(test)]
#[path = "../tests/unit/persistence/tests.rs"]
mod tests;
