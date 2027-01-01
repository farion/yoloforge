//! All network and blocking desktop operations stay off the egui thread.
use anyhow::Context as _;
use factory_core::*;
use factory_protocol::{
    client::{ClientError, FactoryClient},
    *,
};
use serde_json::Value;
use std::{path::PathBuf, sync::mpsc, time::Duration};

fn selected_project_for_view(
    query: &desktop_reads::ViewQuery,
    projects: &[Project],
) -> Option<ProjectId> {
    if query.direct.is_some() && query.project.is_some() {
        return query.project;
    }
    query
        .navigation_project
        .or(query.project)
        .or_else(|| projects.first().map(|p| p.id))
}

fn missing_project_details(
    view: &desktop_reads::ViewResponse,
    selected: Option<ProjectId>,
    details: &std::collections::BTreeMap<ProjectId, Project>,
) -> Vec<ProjectId> {
    view.snapshot
        .projects
        .iter()
        .filter(|project| {
            // A missing picker entry is not a negative answer. Older views omit
            // this metadata; resolve artwork for their projects by global ID too.
            (selected == Some(project.id)
                || view
                    .project_picker
                    .get(&project.id)
                    .is_none_or(|entry| entry.has_logo))
                && !details
                    .get(&project.id)
                    .is_some_and(|detail| detail.revision == project.revision)
        })
        .map(|project| project.id)
        .collect()
}

fn attach_project_details(
    projects: &mut [Project],
    details: &std::collections::BTreeMap<ProjectId, Project>,
) {
    for metadata in projects {
        if let Some(project) = details
            .get(&metadata.id)
            .filter(|p| p.revision == metadata.revision)
        {
            *metadata = project.clone();
        }
    }
}

async fn read_desktop_view<F>(
    query: &desktop_reads::ViewQuery,
    mut read: impl FnMut(desktop_reads::ViewQuery) -> F,
) -> Result<(desktop_reads::ViewResponse, Option<std::net::IpAddr>), ClientError>
where
    F: std::future::Future<
        Output = Result<(desktop_reads::ViewResponse, Option<std::net::IpAddr>), ClientError>,
    >,
{
    read(query.clone()).await
}

#[path = "backend/global_reads.rs"]
mod global_reads;
#[path = "shared_metadata.rs"]
mod shared_metadata;
pub(crate) use global_reads::GlobalModels;

pub enum Event {
    AttachmentPreparing(RequestId, RequestId, String),
    AttachmentPrepared(RequestId, RequestId, Result<InputAttachment, String>),
    Statistics(
        crate::statistics::Target,
        RequestId,
        Result<factory_core::statistics::Statistics, String>,
    ),
    StatisticsChanged(String),
    ModelSettingsChanged(String, String),
    GlobalModels(BootId, Box<GlobalModels>),
    SessionDataChanged(Option<factory_protocol::FactoryEvent>),
    ReleaseChanged(factory_protocol::FactoryEvent),
    SessionQuestions(CommandId, Vec<QuestionId>, Result<Vec<Question>, String>),
    NotificationRead(u64, Box<Event>),
    UnreadNotifications(Result<NotificationPage, String>, bool),
    SessionExecution(CommandId, CommandId, Result<RunnerCommand, String>),
    Snapshot(Result<Snapshot, String>),
    SnapshotAuthRejected(String),
    SnapshotPeer(Option<std::net::IpAddr>),
    Presence(DesktopPresence),
    PresenceFailure(String),
    DesktopViewFailed(desktop_reads::ViewQuery, ClientError),
    Instances(Result<Vec<OpenCodeInstance>, String>),
    Clients(Result<Vec<ClientPresence>, String>),
    Notifications(Result<NotificationPage, String>, bool),
    Events(Result<EventPage, String>),
    History(Result<EventHistoryPage, String>),
    Request(u64, Result<Value, Failure>),
    Archive(
        CommandId,
        u64,
        ArchiveRead,
        Result<Box<ArchiveWindow>, String>,
    ),
    OverviewArchive(
        CommandId,
        u64,
        Result<Vec<(CommandId, ArchiveWindow)>, String>,
    ),
    Attachment(RequestId, Result<InputAttachment, String>),
    QuestionImage(String, QuestionId, Result<PromptImage, String>),
    QuestionClipboardImage(String, QuestionId, PromptImage, PromptImage),
    Preview(String, Result<egui::ColorImage, String>, Duration),
    Saved(Result<String, String>),
    Local(Result<crate::persistence::LocalConnection, String>),
    LocalProgress(crate::local_startup::Step),
    LocalRunners(crate::local_runners::Report),
    RunnerStartupError(RunnerId, std::time::Instant, String),
    Access(Result<AccessView, String>),
    TaskPayload(TicketId, Revision, u64, Result<Ticket, String>),
    IntentArchivePage(u64, Result<IntentArchivePage, String>),
    DesktopView(
        factory_protocol::desktop_reads::ViewQuery,
        factory_protocol::desktop_reads::ViewResponse,
        Vec<crate::scroll_window::PageView>,
    ),
    IntentContext(
        TicketId,
        Result<factory_protocol::desktop_reads::IntentContext, String>,
    ),
    IntentDocument(
        TicketId,
        Result<Box<factory_protocol::desktop_reads::IntentDocument>, String>,
    ),
    IntentPhaseRefresh(
        TicketId,
        Result<Box<factory_protocol::desktop_reads::IntentContext>, String>,
    ),
    SessionContext(
        CommandId,
        Option<u64>,
        Result<factory_protocol::desktop_reads::SessionContext, String>,
    ),
    OpenArchivedIntent(u64, Result<Ticket, String>),
    TaskHistory(RequestId, Option<u64>, Result<TaskHistoryPage, String>),
    IntegrationPage(
        ProjectId,
        u64,
        Result<project_sync::IntegrationPage, Failure>,
    ),
    ProjectSyncStatus(ProjectId, u64, Option<project_sync::StatusView>),
    ProviderUsage(
        BootId,
        Result<Vec<factory_protocol::provider_usage::ProviderUsage>, Failure>,
    ),
    TabStatus(
        u64,
        Vec<(desktop_reads::TabStatusTarget, desktop_reads::TabStatus)>,
    ),
    LocalTarget(ProjectId, project_sync::TargetReport),
    LocalSyncFailure(ProjectId, String),
    LocalTargets(ProjectId, u64, Result<project_sync::TargetPage, Failure>),
    LocalCopyFolder(ProjectId, Option<String>),
    Merger(ProjectId, Result<project_sync::MergerView, Failure>),
    MergerTask(
        ProjectId,
        u64,
        Option<TicketId>,
        Result<project_sync::MergerView, Failure>,
    ),
}

pub struct Envelope {
    pub generation: u64,
    pub event: Event,
}

#[derive(Clone, Debug)]
pub struct Failure {
    pub message: String,
    pub uncertain: bool,
}
fn local_failure(error: impl std::fmt::Display) -> Failure {
    Failure {
        message: error.to_string(),
        uncertain: false,
    }
}
impl From<ClientError> for Failure {
    fn from(error: ClientError) -> Self {
        let uncertain = !matches!(&error, ClientError::Http { status, .. }
                if status.is_client_error() && !matches!(status.as_u16(), 401 | 408 | 429));
        Self {
            message: if matches!(error, ClientError::RequestTimeout) {
                crate::tr!("Zeitüberschreitung beim Laden der Factory-Antwort.").into()
            } else {
                error.to_string()
            },
            uncertain,
        }
    }
}
impl From<factory_protocol::client::RequestFailure> for Failure {
    fn from(error: factory_protocol::client::RequestFailure) -> Self {
        let mut failure = Self::from(error.error);
        if let Some(message) = error.message.filter(|s| !s.trim().is_empty()) {
            failure.message = format!("{message} ({})", failure.message);
        }
        failure
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/factory_request_timeout_does_not_claim_the_factory_is_unreachable.rs"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttachmentTarget {
    Prompt(RequestId),
    Question(QuestionId),
}

impl AttachmentTarget {
    fn preparing(self, import: RequestId, name: String) -> Option<Event> {
        match self {
            Self::Prompt(target) => Some(Event::AttachmentPreparing(target, import, name)),
            _ => None,
        }
    }

    fn prepared(
        self,
        server: String,
        import: RequestId,
        result: Result<InputAttachment, String>,
    ) -> Event {
        match self {
            Self::Prompt(target) => Event::AttachmentPrepared(target, import, result),
            _ => self.event(server, result),
        }
    }

    pub(crate) fn event(self, server: String, result: Result<InputAttachment, String>) -> Event {
        match self {
            Self::Prompt(target) => Event::Attachment(target, result),
            Self::Question(question) => match result {
                Ok(InputAttachment::ClipboardImage { jpeg, original }) => {
                    Event::QuestionClipboardImage(server, question, jpeg, original)
                }
                result => Event::QuestionImage(
                    server,
                    question,
                    result.and_then(|attachment| match attachment {
                        InputAttachment::Image(image) => Ok(image),
                        _ => Err("PNG, JPEG, GIF oder WebP erforderlich".into()),
                    }),
                ),
            },
        }
    }
}

pub enum InputAttachment {
    Image(PromptImage),
    ClipboardImage {
        jpeg: PromptImage,
        original: PromptImage,
    },
    File(PromptFile),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveRead {
    Latest,
    Newer(u64),
    Older(Option<u64>),
}

async fn read_session_archive<F>(
    mode: ArchiveRead,
    fetch: impl FnOnce(Option<u64>, Option<u64>) -> F,
) -> Result<ArchiveWindow, String>
where
    F: std::future::Future<Output = Result<ArchiveWindow, String>>,
{
    match mode {
        ArchiveRead::Latest => fetch(None, None).await,
        ArchiveRead::Newer(after) => fetch(Some(after), None).await,
        ArchiveRead::Older(before) => fetch(None, before).await,
    }
}

#[cfg(test)]
#[path = "../tests/unit/backend/archive_tests.rs"]
mod archive_tests;

pub struct Backend {
    wake: std::sync::Arc<WindowWake>,
    external_files: std::sync::Arc<std::sync::Mutex<Vec<tempfile::TempDir>>>,
    sender_id: RequestId,
    runtime: std::sync::Arc<RuntimeGuard>,
    shared: std::rc::Rc<std::cell::RefCell<DesktopConnection>>,
    connection_revision: u64,
    tx: mpsc::Sender<Envelope>,
    pub rx: mpsc::Receiver<Envelope>,
    ctx: egui::Context,
    client: Option<FactoryClient>,
    pub(crate) desktop_id: Option<RequestId>,
    connection: Option<tokio::task::JoinHandle<()>>,
    intent_archive_read: Option<AbortTask>,
    desktop_scope: tokio::sync::watch::Sender<factory_protocol::desktop_reads::ViewQuery>,
    desktop_pending: bool,
    pub generation: u64,
    notification_epoch: std::sync::Arc<std::sync::atomic::AtomicU64>,
    storage_tx: tokio::sync::mpsc::UnboundedSender<StorageWrite>,
    #[cfg(test)]
    manual_snapshots: bool,
}
/// One Factory identity, write queue and checkout worker for the whole desktop.
/// Each window has its own read scope and response queue.
#[derive(Default)]
struct DesktopConnection {
    revision: u64,
    client: Option<FactoryClient>,
    desktop_id: Option<RequestId>,
    local_sync: Option<local_copies::LocalSync>,
    local_copies: Vec<crate::persistence::LocalCopy>,
    reads: std::sync::Arc<CommonReads>,
}

#[derive(Default)]
struct CommonReads {
    sync: std::sync::Arc<local_copies::SyncWake>,
    online: tokio::sync::watch::Sender<bool>,
    presence: std::sync::Mutex<Option<AbortTask>>,
    tasks: std::sync::Mutex<CommonReadTasks>,
    subscribers: std::sync::Arc<std::sync::Mutex<Vec<std::sync::Weak<ReadSubscriber>>>>,
    cached: std::sync::Arc<std::sync::Mutex<CommonReadCache>>,
    presence_changed: tokio::sync::watch::Sender<()>,
    activity_changed: tokio::sync::watch::Sender<u64>,
    models_changed: tokio::sync::watch::Sender<()>,
    usage_changed: tokio::sync::watch::Sender<()>,
    project_details: tokio::sync::Mutex<std::collections::BTreeMap<ProjectId, Project>>,
}
#[derive(Default)]
struct CommonReadTasks {
    boot: Option<BootId>,
    retired_boots: std::collections::BTreeSet<BootId>,
    feed: Option<AbortTask>,
    metadata: Option<AbortTask>,
    models: Option<AbortTask>,
    usage: Option<AbortTask>,
}
#[derive(Default)]
struct CommonReadCache {
    local_targets: std::collections::BTreeMap<ProjectId, project_sync::TargetReport>,
    presence: Option<DesktopPresence>,
    presence_error: Option<String>,
    access: Option<Result<AccessView, String>>,
    instances: Option<Result<Vec<OpenCodeInstance>, String>>,
    clients: Option<Result<Vec<ClientPresence>, String>>,
    models: Option<(BootId, GlobalModels)>,
    usage: Option<(BootId, Result<Vec<provider_usage::ProviderUsage>, Failure>)>,
    usage_rows: Option<Vec<provider_usage::ProviderUsage>>,
}
struct ReadSubscriber {
    sender: Sender,
    scope: tokio::sync::watch::Receiver<desktop_reads::ViewQuery>,
    dirty: tokio::sync::watch::Sender<u64>,
}

fn each_reader(
    subscribers: &std::sync::Mutex<Vec<std::sync::Weak<ReadSubscriber>>>,
    mut visit: impl FnMut(&ReadSubscriber),
) {
    subscribers.lock().unwrap().retain(|weak| {
        let Some(reader) = weak.upgrade() else {
            return false;
        };
        visit(&reader);
        true
    });
}

impl CommonReads {
    fn subscribe(&self, reader: ReadSubscriber) -> std::sync::Arc<ReadSubscriber> {
        let reader = std::sync::Arc::new(reader);
        // Register and replay under the same lock order as publishers, so a new
        // window cannot miss an update between cache replay and subscription.
        let cached = self.cached.lock().unwrap();
        self.subscribers
            .lock()
            .unwrap()
            .push(std::sync::Arc::downgrade(&reader));
        for (&project, report) in &cached.local_targets {
            reader
                .sender
                .send(Event::LocalTarget(project, report.clone()));
        }
        if let Some(value) = &cached.presence {
            reader.sender.send(Event::Presence(value.clone()));
        }
        if let Some(error) = &cached.presence_error {
            reader.sender.send(Event::PresenceFailure(error.clone()));
        }
        if let Some(value) = &cached.access {
            reader.sender.send(Event::Access(value.clone()));
        }
        if let Some(value) = &cached.instances {
            reader.sender.send(Event::Instances(value.clone()));
        }
        if let Some(value) = &cached.clients {
            reader.sender.send(Event::Clients(value.clone()));
        }
        if let Some((boot, value)) = &cached.models {
            reader
                .sender
                .send(Event::GlobalModels(*boot, Box::new(value.clone())));
        }
        cached.send_usage(&reader.sender);
        reader
    }

    fn observe(self: &std::sync::Arc<Self>, snapshot: &Snapshot, client: &FactoryClient) -> bool {
        let mut tasks = self.tasks.lock().unwrap();
        if !*self.online.borrow() {
            return false;
        }
        if tasks.retired_boots.contains(&snapshot.boot_id) {
            return false;
        }
        if tasks.boot != Some(snapshot.boot_id) {
            let mut retired_boots = std::mem::take(&mut tasks.retired_boots);
            if let Some(boot) = tasks.boot {
                retired_boots.insert(boot);
            }
            *tasks = CommonReadTasks {
                boot: Some(snapshot.boot_id),
                retired_boots,
                ..Default::default()
            };
            let mut cache = self.cached.lock().unwrap();
            *cache = CommonReadCache {
                presence: cache.presence.take(),
                local_targets: std::mem::take(&mut cache.local_targets),
                ..Default::default()
            };
        }
        if tasks.feed.as_ref().is_none_or(|task| task.0.is_finished()) {
            let client = client.clone();
            let subscribers = self.subscribers.clone();
            let sync = self.sync.clone();
            let presence_changed = self.presence_changed.clone();
            let online = self.online.subscribe();
            let activity_changed = self.activity_changed.clone();
            let models_changed = self.models_changed.clone();
            let usage_changed = self.usage_changed.clone();
            let mut after = snapshot.event_cursor;
            tasks.feed = Some(AbortTask(tokio::spawn(async move {
                let mut reconnect = false;
                loop {
                    if let Ok(mut stream) = client.desktop_event_stream(after).await {
                        sync.notify_one();
                        if reconnect {
                            activity_changed.send_modify(|n| *n = n.wrapping_add(1));
                            models_changed.send_replace(());
                            usage_changed.send_replace(());
                        }
                        reconnect = true;
                        each_reader(&subscribers, |reader| {
                            reader.sender.send(Event::StatisticsChanged(String::new()));
                            reader
                                .sender
                                .send(Event::ModelSettingsChanged(String::new(), String::new()));
                            reader.sender.send(Event::SessionDataChanged(None));
                            reader.dirty.send_modify(|v| *v = v.wrapping_add(1));
                        });
                        while let Ok(Some(event)) = stream.next().await {
                            after = event.sequence;
                            wake_local_sync(&sync, &event);
                            if (matches!(
                                event.kind.as_str(),
                                "command.created"
                                    | "command.updated"
                                    | "release.started"
                                    | "release.finished"
                            ) || event.kind.starts_with("runner."))
                                && *online.borrow()
                            {
                                activity_changed.send_modify(|n| *n = n.wrapping_add(1));
                            }
                            if event.kind.starts_with("models.") {
                                models_changed.send_replace(());
                                usage_changed.send_replace(());
                            }
                            each_reader(&subscribers, |reader| {
                                if matches!(
                                    event.kind.as_str(),
                                    "release.started" | "release.finished"
                                ) {
                                    reader.sender.send(Event::ReleaseChanged(event.clone()));
                                }
                                if crate::tab_activity::event_relevant(&event.kind)
                                    || matches!(
                                        event.kind.as_str(),
                                        "archive.updated"
                                            | "archive.subagents"
                                            | "archive.file"
                                            | "project.mcp.local"
                                    )
                                    || event.kind.starts_with("mcp.")
                                {
                                    reader
                                        .sender
                                        .send(Event::SessionDataChanged(Some(event.clone())));
                                }
                                if event.kind.starts_with("models.") {
                                    reader.sender.send(Event::ModelSettingsChanged(
                                        event.kind.clone(),
                                        event.aggregate_id.clone(),
                                    ));
                                }
                                if event.kind == "statistics.updated" {
                                    reader
                                        .sender
                                        .send(Event::StatisticsChanged(event.aggregate_id.clone()));
                                } else if !matches!(
                                    event.kind.as_str(),
                                    "archive.updated" | "archive.subagents"
                                ) && desktop_event_relevant(
                                    &reader.scope.borrow(),
                                    &event,
                                ) {
                                    reader.dirty.send_modify(|v| *v = v.wrapping_add(1));
                                }
                            });
                        }
                    }
                    // A broken event stream is a reason to check reachability,
                    // not to fetch every window while the Factory may be down.
                    if *online.borrow() {
                        presence_changed.send_replace(());
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            })));
        }
        let live = snapshot
            .server_capabilities
            .iter()
            .any(|c| c == DESKTOP_PRESENCE_CAPABILITY);
        self.start_globals(&mut tasks, snapshot.boot_id, client);
        if tasks
            .metadata
            .as_ref()
            .is_none_or(|task| task.0.is_finished())
        {
            let client = client.clone();
            let cached = self.cached.clone();
            let subscribers = self.subscribers.clone();
            tasks.metadata = Some(AbortTask(tokio::spawn(async move {
                loop {
                    let access = client
                        .management_request("GET", "/v1/me", &Value::Null)
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()));
                    {
                        let mut cache = cached.lock().unwrap();
                        cache.access = Some(access.clone());
                        each_reader(&subscribers, |reader| {
                            reader.sender.send(Event::Access(access.clone()))
                        });
                    }
                    if !live {
                        let instances = client.instances().await.map_err(|e| e.to_string());
                        {
                            let mut cache = cached.lock().unwrap();
                            cache.instances = Some(instances.clone());
                            each_reader(&subscribers, |reader| {
                                reader.sender.send(Event::Instances(instances.clone()))
                            });
                        }
                        let clients = client
                            .management_request("GET", "/v1/desktop/clients", &Value::Null)
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()));
                        let mut cache = cached.lock().unwrap();
                        cache.clients = Some(clients.clone());
                        each_reader(&subscribers, |reader| {
                            reader.sender.send(Event::Clients(clients.clone()))
                        });
                    }
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
            })));
        }
        true
    }
}
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/project_windows_share_factory_resources_but_not_read_scopes_or_response_queues.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/project_windows_replay_common_data_and_keep_broadcasts_after_a_peer_closes.rs"));

// Values and Secrets writes are deliberately never queued on disk or retried.

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/backend/support/impl_Backend.rs"
));

#[cfg(test)]
#[path = "../tests/unit/backend/indexed_reads_tests.rs"]
mod indexed_reads_tests;

#[derive(Default)]
struct SnapshotStatus {
    can_retry: bool,
}

#[cfg(test)]
#[path = "../tests/unit/backend/startup_tests.rs"]
mod startup_tests;
impl Drop for Backend {
    fn drop(&mut self) {
        if let Some(task) = self.connection.take() {
            task.abort();
        }
    }
}
/// egui coalesces requests until the next pass. A hidden window deliberately
/// runs no passes, so mailbox delivery must have its own SDL notification.
#[derive(Default)]
struct WindowWake {
    notify: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    pending: std::sync::atomic::AtomicBool,
}

impl WindowWake {
    fn send(&self, ctx: &egui::Context) {
        if let Some(notify) = self.notify.get() {
            if !self.pending.swap(true, std::sync::atomic::Ordering::AcqRel) {
                notify();
            }
        } else {
            ctx.request_repaint();
        }
    }
}

impl Backend {
    pub(crate) fn set_window_wake(&self, notify: impl Fn() + Send + Sync + 'static) {
        let _ = self.wake.notify.set(Box::new(notify));
    }

    pub(crate) fn begin_receive(&self) {
        self.wake
            .pending
            .store(false, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn continue_receive(&self) {
        self.wake.send(&self.ctx);
    }
}

#[derive(Clone)]
struct Sender {
    wake: std::sync::Arc<WindowWake>,
    id: RequestId,
    tx: mpsc::Sender<Envelope>,
    ctx: egui::Context,
    generation: u64,
    local_readers: Option<std::sync::Arc<CommonReads>>,
}
impl Sender {
    fn send(&self, event: Event) {
        if let Some(readers) = &self.local_readers {
            match &event {
                Event::LocalTarget(project, report) => {
                    let mut cache = readers.cached.lock().unwrap();
                    cache.local_targets.insert(*project, report.clone());
                    each_reader(&readers.subscribers, |reader| {
                        if reader.sender.id != self.id {
                            reader
                                .sender
                                .send(Event::LocalTarget(*project, report.clone()));
                        }
                    });
                }
                Event::LocalSyncFailure(project, error) => {
                    each_reader(&readers.subscribers, |reader| {
                        if reader.sender.id != self.id {
                            reader
                                .sender
                                .send(Event::LocalSyncFailure(*project, error.clone()));
                        }
                    });
                }
                _ => {}
            }
        }
        let _ = self.tx.send(Envelope {
            generation: self.generation,
            event,
        });
        self.wake.send(&self.ctx);
    }
}
struct StorageWrite {
    sender: Sender,
    settings: crate::persistence::Settings,
    request: Option<DurableRequest>,
    ack: Option<mpsc::Sender<anyhow::Result<()>>>,
}

#[cfg(test)]
#[path = "../tests/unit/backend/settings_write_tests.rs"]
mod settings_write_tests;

struct DurableRequest {
    id: u64,
    client: FactoryClient,
    online: tokio::sync::watch::Receiver<bool>,
    sender: Sender,
    method: String,
    path: String,
    body: Value,
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/backend/support/sync_checkout.rs"
));

mod availability;
#[cfg(test)]
#[path = "../tests/unit/backend/availability_tests.rs"]
mod availability_tests;
#[cfg(test)]
#[path = "../tests/unit/backend/local_sync_tests.rs"]
mod local_sync_tests;

struct AbortTask(tokio::task::JoinHandle<()>);

#[cfg(test)]
#[path = "../tests/unit/backend/provider_usage_tests.rs"]
mod provider_usage_tests;
#[cfg(test)]
#[path = "../tests/unit/backend/retired_routes_tests.rs"]
mod retired_routes_tests;

struct RuntimeGuard(Option<tokio::runtime::Runtime>);
impl std::ops::Deref for RuntimeGuard {
    type Target = tokio::runtime::Runtime;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("runtime alive")
    }
}
impl Drop for RuntimeGuard {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}
impl Drop for AbortTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/backend/support/clipboard_attachment_keeps_the_screenshot_bytes.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/backend/support/thumbnail_respects_the_renderer_texture_limit.rs"
));

#[path = "backend/archive_reads.rs"]
mod archive_reads;
#[path = "backend/attachment_decode.rs"]
mod attachment_decode;
#[path = "backend/connection.rs"]
mod connection;
#[path = "backend/files.rs"]
mod files;
#[path = "backend/local_copies.rs"]
mod local_copies;
#[path = "backend/request_transport.rs"]
mod request_transport;
#[path = "backend/requests.rs"]
mod requests;
#[path = "backend/snapshot_reads.rs"]
mod snapshot_reads;
pub(crate) mod sync_cli;
pub(crate) mod workspace_file;
use attachment_decode::clipboard_attachment;
use attachment_decode::load_attachment;
use request_transport::decode_integration;
pub(crate) use request_transport::journal_reconcilable;
pub(crate) use request_transport::oauth_completion_path;
use request_transport::oauth_completion_status;
use request_transport::perform_request;
use request_transport::read_provider_usage;
#[cfg(test)]
use request_transport::sync_checkout_with_quiet;
use request_transport::sync_local_copy;
use request_transport::wait_for_settings_write;
use snapshot_reads::decode_thumbnail;
use snapshot_reads::desktop_event_relevant;
use snapshot_reads::snapshot_retry_delay;
use snapshot_reads::wait_for_snapshot;
use snapshot_reads::wake_local_sync;
pub(crate) use snapshot_reads::{missing_chat, snapshot_error};
