//! All network and blocking desktop operations stay off the egui thread.
use anyhow::Context as _;
use factory_core::*;
use factory_protocol::{
    client::{ClientError, FactoryClient},
    *,
};
use serde_json::Value;
use std::{path::PathBuf, sync::mpsc, time::Duration};

async fn read_legacy_runner_work<F>(runner: RunnerId, mut read: impl FnMut(desktop_reads::ViewQuery) -> F)
    -> Result<Vec<RunnerWork>, ClientError>
where F: std::future::Future<Output = Result<desktop_reads::ViewResponse, ClientError>>,
{
    let mut query = desktop_reads::ViewQuery { view: "infrastructure".into(), independent_sync_status: true, ..Default::default() };
    let mut work = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut boot = None;
    loop {
        let view = read(query.clone()).await?;
        if *boot.get_or_insert(view.snapshot.boot_id) != view.snapshot.boot_id {
            return Err(ClientError::InvalidResponse);
        }
        work.extend(crate::connection_info::legacy_agent_work(&view.snapshot, runner)
            .filter_map(|(id, work)| seen.insert(id).then_some(work)));
        let Some(next) = view.next_sequence else { return Ok(work); };
        if next == 0 || query.before_sequence.is_some_and(|before| next >= before) {
            return Err(ClientError::InvalidResponse);
        }
        query.before_sequence = Some(next);
    }
}

fn selected_project_for_view(query: &desktop_reads::ViewQuery, projects: &[Project]) -> Option<ProjectId> {
    if query.direct.is_some() && query.project.is_some() { return query.project; }
    query.navigation_project.or(query.project).or_else(||projects.first().map(|p|p.id))
}

fn missing_project_details(
    view: &desktop_reads::ViewResponse,
    selected: Option<ProjectId>,
    details: &std::collections::BTreeMap<ProjectId, Project>,
) -> Vec<ProjectId> {
    view.snapshot.projects.iter().filter(|project| {
        // A missing picker entry is not a negative answer. Older views omit
        // this metadata; resolve artwork for their projects by global ID too.
        (selected == Some(project.id) || view.project_picker.get(&project.id).is_none_or(|entry| entry.has_logo))
            && !details.get(&project.id).is_some_and(|detail| detail.revision == project.revision)
    }).map(|project| project.id).collect()
}

fn attach_project_details(projects: &mut [Project], details: &std::collections::BTreeMap<ProjectId,Project>) {
    for metadata in projects {
        if let Some(project)=details.get(&metadata.id).filter(|p|p.revision==metadata.revision) {
            *metadata=project.clone();
        }
    }
}

async fn read_desktop_view<F>(
    query: &desktop_reads::ViewQuery,
    mut read: impl FnMut(desktop_reads::ViewQuery) -> F,
) -> Result<(desktop_reads::ViewResponse, Option<std::net::IpAddr>), ClientError>
where
    F: std::future::Future<Output = Result<(desktop_reads::ViewResponse, Option<std::net::IpAddr>), ClientError>>,
{
    let (mut head, peer) = read(query.clone()).await?;
    if query.view != "overview" {
        return Ok((head, peer));
    }

    // Keep the wire requests bounded, but publish only a complete board.
    // Starting at the head on every refresh also drops accepted or moved intents.
    let mut pages = Vec::new();
    let mut next = head.next.take();
    let mut request = query.clone();
    request.overview_page_only = head.snapshot.server_capabilities.iter()
        .any(|capability|capability==desktop_reads::PAGE_CONTEXT_CAPABILITY);
    while let Some(cursor) = next {
        request.before_key = Some(cursor.sort_key);
        request.before_id = Some(cursor.id.clone());
        let (mut page, _) = read(request.clone()).await?;
        if page.snapshot.boot_id != head.snapshot.boot_id
            || page.next.as_ref().is_some_and(|next| {
                (next.sort_key, &next.id) >= (cursor.sort_key, &cursor.id)
            })
        {
            return Err(ClientError::InvalidResponse);
        }
        next = page.next.take();
        pages.push(page);
    }
    crate::scroll_window::merge_metadata(&mut head, pages.iter());
    head.snapshot.commands.sort_by_key(|c| (c.created_unix_ms, c.id));
    head.previous = None;
    Ok((head, peer))
}

#[path = "shared_metadata.rs"]
mod shared_metadata;

pub enum Event {
    Statistics(crate::statistics::Target, RequestId, Result<factory_core::statistics::Statistics,String>),
    StatisticsChanged(String),
    ModelSettingsChanged(String,String),
    SessionDataChanged(Option<factory_protocol::FactoryEvent>),
    SessionQuestions(CommandId, Vec<QuestionId>, Result<Vec<Question>,String>),
    NotificationRead(u64, Box<Event>),
    UnreadNotifications(Result<NotificationPage, String>, bool),
    SessionExecution(CommandId, CommandId, Result<RunnerCommand, String>),
    Snapshot(Result<Snapshot, String>),
    SnapshotAuthRejected(String),
    SnapshotPeer(Option<std::net::IpAddr>),
    Presence(DesktopPresence),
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
    OverviewArchive(CommandId, u64, Result<Vec<(CommandId, ArchiveWindow)>, String>),
    Attachment(RequestId, Result<InputAttachment, String>),
    QuestionImage(String, QuestionId, Result<PromptImage, String>),
    Preview(String, Result<egui::ColorImage, String>),
    Saved(Result<String, String>),
    Local(Result<crate::persistence::LocalConnection, String>),
    LocalProgress(crate::local_startup::Step),
    LocalRunners(crate::local_runners::Report),
    Access(Result<AccessView, String>),
    TaskPayload(TicketId, Revision, u64, Result<Ticket, String>),
    IntentArchivePage(u64, Result<IntentArchivePage, String>),
    DesktopView(factory_protocol::desktop_reads::ViewQuery, factory_protocol::desktop_reads::ViewResponse, Vec<crate::scroll_window::PageView>),
    IntentContext(TicketId, Result<factory_protocol::desktop_reads::IntentContext,String>),
    IntentPhaseRefresh(TicketId, Result<Box<factory_protocol::desktop_reads::IntentContext>,String>),
    SessionContext(CommandId, Option<u64>, Result<factory_protocol::desktop_reads::SessionContext,String>),
    OpenArchivedIntent(u64, Result<Ticket, String>),
    TaskHistory(RequestId, Option<u64>, Result<TaskHistoryPage, String>),
    IntegrationPage(ProjectId, u64, Result<project_sync::IntegrationPage, Failure>),
    ProjectSyncStatus(ProjectId, u64, Option<project_sync::StatusView>),
    ProviderUsage(u64, Result<Vec<factory_protocol::provider_usage::ProviderUsage>,Failure>),
    TabStatus(u64, Vec<(desktop_reads::TabStatusTarget, desktop_reads::TabStatus)>),
    LocalTarget(ProjectId, project_sync::TargetReport),
    LocalSyncFailure(ProjectId,String),
    LocalTargets(ProjectId, u64, Result<project_sync::TargetPage, Failure>),
    LocalCopyFolder(ProjectId, Option<String>),
    Merger(ProjectId, Result<project_sync::MergerView, Failure>),
    MergerTask(ProjectId, u64, Option<TicketId>, Result<project_sync::MergerView, Failure>),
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
    Failure {message:error.to_string(),uncertain:false}
}
impl From<ClientError> for Failure {
    fn from(error: ClientError) -> Self {
        let uncertain =
            !matches!(&error, ClientError::Http { status, .. }
                if status.is_client_error() && !matches!(status.as_u16(), 401 | 408 | 429));
        Self {
            message: if matches!(error, ClientError::RequestTimeout) {
                crate::tr!("Zeitüberschreitung beim Laden der Factory-Antwort.").into()
            } else { error.to_string() },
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
    pub(crate) fn event(self, server: String, result: Result<InputAttachment, String>) -> Event {
        match self {
            Self::Prompt(target) => Event::Attachment(target, result),
            Self::Question(question) => Event::QuestionImage(server, question, result.and_then(|attachment| match attachment {
                InputAttachment::Image(image) => Ok(image),
                InputAttachment::File(_) => Err("PNG, JPEG, GIF oder WebP erforderlich".into()),
            })),
        }
    }
}

pub enum InputAttachment {
    Image(PromptImage),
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
    local_sync_wakeup: std::sync::Arc<tokio::sync::Notify>,
    local_sync_immediate: std::sync::Arc<std::sync::Mutex<std::collections::BTreeSet<ProjectId>>>,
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
    local_sync: Option<AbortTask>,
    local_copies: Vec<crate::persistence::LocalCopy>,
    reads: std::sync::Arc<CommonReads>,
}

#[derive(Default)]
struct CommonReads {
    tasks: std::sync::Mutex<CommonReadTasks>,
    subscribers: std::sync::Arc<std::sync::Mutex<Vec<std::sync::Weak<ReadSubscriber>>>>,
    cached: std::sync::Arc<std::sync::Mutex<CommonReadCache>>,
    presence_changed: std::sync::Arc<tokio::sync::Notify>,
    project_details: tokio::sync::Mutex<std::collections::BTreeMap<ProjectId, Project>>,
}
#[derive(Default)]
struct CommonReadTasks {
    boot: Option<BootId>,
    feed: Option<AbortTask>,
    presence: Option<AbortTask>,
    metadata: Option<AbortTask>,
    metadata_at: Option<std::time::Instant>,
}
#[derive(Default)]
struct CommonReadCache {
    presence: Option<DesktopPresence>,
    access: Option<Result<AccessView, String>>,
    instances: Option<Result<Vec<OpenCodeInstance>, String>>,
    clients: Option<Result<Vec<ClientPresence>, String>>,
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
        let Some(reader) = weak.upgrade() else { return false; };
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
        self.subscribers.lock().unwrap().push(std::sync::Arc::downgrade(&reader));
        if let Some(value) = &cached.presence { reader.sender.send(Event::Presence(value.clone())); }
        if let Some(value) = &cached.access { reader.sender.send(Event::Access(value.clone())); }
        if let Some(value) = &cached.instances { reader.sender.send(Event::Instances(value.clone())); }
        if let Some(value) = &cached.clients { reader.sender.send(Event::Clients(value.clone())); }
        reader
    }

    fn observe(&self, snapshot: &Snapshot, client: &FactoryClient, sync: &std::sync::Arc<tokio::sync::Notify>) {
        let mut tasks = self.tasks.lock().unwrap();
        if tasks.boot != Some(snapshot.boot_id) {
            *tasks = CommonReadTasks { boot: Some(snapshot.boot_id), ..Default::default() };
            *self.cached.lock().unwrap() = CommonReadCache::default();
        }
        if tasks.feed.as_ref().is_none_or(|task| task.0.is_finished()) {
            let client = client.clone();
            let subscribers = self.subscribers.clone();
            let sync = sync.clone();
            let presence_changed = self.presence_changed.clone();
            let mut after = snapshot.event_cursor;
            tasks.feed = Some(AbortTask(tokio::spawn(async move {
                loop {
                    if let Ok(mut stream) = client.desktop_event_stream(after).await {
                        sync.notify_one();
                        each_reader(&subscribers, |reader| {
                            reader.sender.send(Event::StatisticsChanged(String::new()));
                            reader.sender.send(Event::ModelSettingsChanged(String::new(),String::new()));
                            reader.sender.send(Event::SessionDataChanged(None));
                            reader.dirty.send_modify(|v| *v = v.wrapping_add(1));
                        });
                        while let Ok(Some(event)) = stream.next().await {
                            after = event.sequence;
                            wake_local_sync(&sync, &event);
                            if event.kind == "command.updated" { presence_changed.notify_one(); }
                            each_reader(&subscribers, |reader| {
                                if crate::tab_activity::event_relevant(&event.kind) || matches!(event.kind.as_str(),"archive.subagents"|"archive.file") {
                                    reader.sender.send(Event::SessionDataChanged(Some(event.clone())));
                                }
                                if event.kind.starts_with("models.") {
                                    reader.sender.send(Event::ModelSettingsChanged(event.kind.clone(),event.aggregate_id.clone()));
                                }
                                if event.kind == "statistics.updated" {
                                    reader.sender.send(Event::StatisticsChanged(event.aggregate_id.clone()));
                                } else if event.kind!="archive.subagents" && desktop_event_relevant(&reader.scope.borrow(), &event) {
                                    reader.dirty.send_modify(|v| *v = v.wrapping_add(1));
                                }
                            });
                        }
                    }
                    each_reader(&subscribers, |reader| {
                        reader.dirty.send_modify(|v| *v = v.wrapping_add(1));
                    });
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            })));
        }
        let live = snapshot.server_capabilities.iter().any(|c| c == DESKTOP_PRESENCE_CAPABILITY);
        if live && tasks.presence.as_ref().is_none_or(|task| task.0.is_finished()) {
            let client = client.clone();
            let cached = self.cached.clone();
            let subscribers = self.subscribers.clone();
            let changed = self.presence_changed.clone();
            tasks.presence = Some(AbortTask(tokio::spawn(async move {
                loop {
                    let seconds = match client.desktop_presence().await {
                        Ok(state) => {
                            let working = state.runners.iter().any(|runner|
                                runner.connection == ConnectionState::Online
                                && (runner.release_running || runner.syncing()
                                    || runner.project_sync.is_some_and(|sync| sync.projects > 0)
                                    || state.runner_activity.as_ref().and_then(|a| a.get(&runner.id))
                                        .is_some_and(|counts| counts.running > 0 || counts.queued > 0)));
                            let mut cache = cached.lock().unwrap();
                            cache.presence = Some(state.clone());
                            each_reader(&subscribers, |reader| reader.sender.send(Event::Presence(state.clone())));
                            if working { 2 } else { 10 }
                        }
                        Err(_) => {
                            each_reader(&subscribers, |reader| {
                                reader.dirty.send_modify(|v| *v = v.wrapping_add(1));
                            });
                            10
                        }
                    };
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(seconds)) => {},
                        _ = changed.notified() => {},
                    }
                }
            })));
        } else if !live {
            tasks.presence = None;
        }
        if tasks.metadata.as_ref().is_none_or(|task| task.0.is_finished())
            && tasks.metadata_at.is_none_or(|at| at.elapsed() >= Duration::from_secs(60))
        {
            tasks.metadata_at = Some(std::time::Instant::now());
            let client = client.clone();
            let cached = self.cached.clone();
            let subscribers = self.subscribers.clone();
            tasks.metadata = Some(AbortTask(tokio::spawn(async move {
                let access = client.management_request("GET", "/v1/me", &Value::Null).await
                    .map_err(|e| e.to_string()).and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()));
                {
                    let mut cache = cached.lock().unwrap();
                    cache.access = Some(access.clone());
                    each_reader(&subscribers, |reader| reader.sender.send(Event::Access(access.clone())));
                }
                if !live {
                    let instances = client.instances().await.map_err(|e| e.to_string());
                    {
                        let mut cache = cached.lock().unwrap();
                        cache.instances = Some(instances.clone());
                        each_reader(&subscribers, |reader| reader.sender.send(Event::Instances(instances.clone())));
                    }
                    let clients = client.management_request("GET", "/v1/desktop/clients", &Value::Null).await
                        .map_err(|e| e.to_string()).and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string()));
                    let mut cache = cached.lock().unwrap();
                    cache.clients = Some(clients.clone());
                    each_reader(&subscribers, |reader| reader.sender.send(Event::Clients(clients.clone())));
                }
            })));
        }
    }
}
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/project_windows_share_factory_resources_but_not_read_scopes_or_response_queues.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/project_windows_replay_common_data_and_keep_broadcasts_after_a_peer_closes.rs"));

impl Backend {
    pub(crate) fn project_window(&self, ctx: egui::Context, project: ProjectId) -> Self {
        let (tx, rx) = mpsc::channel();
        let (desktop_scope, _) = tokio::sync::watch::channel(desktop_reads::ViewQuery {
            project: Some(project), navigation_project: Some(project), ..Default::default()
        });
        let mut backend = Self {
            sender_id: RequestId::new(),
            runtime: self.runtime.clone(), shared: self.shared.clone(), connection_revision: 0,
            tx, rx, ctx, client: None, desktop_id: None, connection: None,
            local_sync_wakeup: self.local_sync_wakeup.clone(),
            local_sync_immediate: self.local_sync_immediate.clone(),
            intent_archive_read: None, desktop_scope, desktop_pending: false, generation: 0,
            notification_epoch: self.notification_epoch.clone(), storage_tx: self.storage_tx.clone(),
            #[cfg(test)]
            manual_snapshots: self.manual_snapshots,
        };
        backend.sync_connection();
        backend
    }

    pub(crate) fn sync_connection(&mut self) -> bool {
        let shared = self.shared.borrow();
        if self.connection_revision == shared.revision { return false; }
        self.connection_revision = shared.revision;
        self.client = shared.client.clone();
        self.desktop_id = shared.desktop_id;
        drop(shared);
        self.generation += 1;
        self.cancel_intent_archive_read();
        if let Some(task) = self.connection.take() { task.abort(); }
        if let Some(client) = self.client.clone() { self.start_reads(client); }
        true
    }
    pub(crate) fn notification_epoch(&self) -> u64 {
        self.notification_epoch.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub(crate) fn invalidate_notification_reads(&self) {
        self.notification_epoch.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
    }
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let (desktop_scope,_) = tokio::sync::watch::channel(factory_protocol::desktop_reads::ViewQuery::default());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()
            .expect("Tokio runtime");
        let (storage_tx, mut storage_rx) = tokio::sync::mpsc::unbounded_channel::<StorageWrite>();
        runtime.spawn(async move {
            while let Some(write) = storage_rx.recv().await {
                let result = tokio::task::spawn_blocking(move || crate::persistence::save_settings(&write.settings))
                    .await.context(crate::tr!("Schreibaufgabe für desktop.json wurde abgebrochen"))
                    .and_then(|result| result.context(crate::tr!("desktop.json konnte nicht gespeichert werden")));
                if let Some(ack) = write.ack {
                    let _ = ack.send(result);
                    continue;
                }
                if let Some(request) = write.request {
                    if result.is_ok() {
                        tokio::spawn(async move { request.sender.send(Event::Request(request.id, perform_request(&request.client, &request.method, &request.path, &request.body).await)); });
                    } else {
                        request.sender.send(Event::Request(request.id, Err(Failure { message: crate::tr!("Nicht gesendet: lokales Anfragejournal konnte nicht gespeichert werden.").into(), uncertain: false })));
                    }
                } else if result.is_err() {
                    write.sender.send(Event::Saved(Err(crate::tr!("Lokales Speichern fehlgeschlagen. Entwurf vor dem Beenden sichern.").into())));
                }
            }
        });
        Self {
            sender_id: RequestId::new(),
            runtime: std::sync::Arc::new(RuntimeGuard(Some(runtime))),
            shared: Default::default(),
            connection_revision: 0,
            tx,
            rx,
            ctx,
            client: None,
            desktop_id: None,
            connection: None,
            local_sync_wakeup: Default::default(),
            local_sync_immediate: Default::default(),
            intent_archive_read: None,
            desktop_scope,
            desktop_pending: false,
            generation: 0,
            notification_epoch: Default::default(),
            storage_tx,
            #[cfg(test)]
            manual_snapshots: false,
        }
    }
    pub fn persist(&self, settings: crate::persistence::Settings) {
        let _ = self.storage_tx.send(StorageWrite {
            sender: self.sender(),
            settings,
            request: None,
            ack: None,
        });
    }
    /// Save a local preference without blocking the UI or applying it before confirmation.
    pub fn persist_confirmed(&self, settings: crate::persistence::Settings) -> mpsc::Receiver<anyhow::Result<()>> {
        let (tx, rx) = mpsc::channel();
        if let Err(error) = self.storage_tx.send(StorageWrite {
            sender: self.sender(),
            settings, request: None, ack: Some(tx),
        }) {
            if let Some(ack) = error.0.ack {
                let _ = ack.send(Err(anyhow::anyhow!(crate::tr!("Schreibdienst für desktop.json ist nicht verfügbar"))));
            }
        }
        rx
    }
    pub fn flush(&self, settings: crate::persistence::Settings) -> anyhow::Result<()> {
        wait_for_settings_write(self.persist_confirmed(settings), Duration::from_secs(5))
    }
    pub fn connect(&mut self, server: &str, token: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!self.is_connected(), crate::tr!("Bitte zuerst die bestehende Verbindung trennen."));
        #[cfg(not(test))]
        let desktop_id = crate::persistence::desktop_client_id()?;
        #[cfg(test)]
        let desktop_id = if self.manual_snapshots {
            RequestId::new()
        } else {
            crate::persistence::desktop_client_id()?
        };
        let client = FactoryClient::new_desktop(server, token, desktop_id)?;
        {
            let mut shared = self.shared.borrow_mut();
            shared.revision += 1;
            shared.client = Some(client.clone());
            shared.desktop_id = Some(desktop_id);
            shared.reads = Default::default();
            self.connection_revision = shared.revision;
        }
        if let Some(task) = self.connection.take() {
            task.abort();
        }
        self.generation += 1;
        self.client = Some(client.clone());
        self.desktop_id = Some(desktop_id);
        self.start_reads(client);
        Ok(())
    }
    fn start_reads(&mut self, client: FactoryClient) {
        #[cfg(test)]
        if self.manual_snapshots { return; }
        let sender = self.sender();
        let mut scope = self.desktop_scope.subscribe();
        let local_sync_wakeup = self.local_sync_wakeup.clone();
        let common = self.shared.borrow().reads.clone();
        self.connection = Some(self.runtime.spawn(async move {
            let mut live_presence = false;
            let mut snapshots = SnapshotStatus::default();
            let mut online = false;
            let (dirty_tx, mut dirty_rx) = tokio::sync::watch::channel(0_u64);
            let _subscription = common.subscribe(ReadSubscriber {
                sender: sender.clone(), scope: scope.clone(), dirty: dirty_tx,
            });
            let mut first = true;
            let mut window=crate::scroll_window::Window::default();
            let mut search_query=String::new();
            let mut shared_metadata=shared_metadata::Shared::default();
            loop {
                if !first {
                    let delay = snapshot_retry_delay(online,live_presence);
                    tokio::select! {
                        _ = scope.changed() => {},
                        _ = wait_for_snapshot(&mut dirty_rx,delay,Duration::from_millis(250)) => {},
                    }
                }
                first = false;
                let query = scope.borrow_and_update().clone();
                if query.q!=search_query {
                    search_query=query.q.clone();
                    tokio::select! {
                        _=tokio::time::sleep(Duration::from_millis(250))=>{},
                        changed=scope.changed()=>{
                            if changed.is_err() {break;}
                            first=true;
                            continue;
                        }
                    }
                }
                let request=shared_metadata.prepare(&query);
                let result=tokio::select! {
                    result=read_desktop_view(&request, |request| {
                        let client = &client;
                        async move { client.desktop_view(&request).await }
                    })=>result,
                    changed=scope.changed()=>{
                        if changed.is_err() {break;}
                        first=true;
                        continue;
                    }
                };
                if *scope.borrow()!=query { first=true; continue; }
                let result=result.and_then(|(mut view,peer)| {
                    if shared_metadata.receive(&query,&mut view) {Ok((view,peer))}
                    else {Err(ClientError::InvalidResponse)}
                });
                match result {
                    Ok((view, peer)) => {
                        if !view.snapshot.server_capabilities.iter().any(|c| c == factory_core::INTENT_STATE_CAPABILITY) {
                            sender.send(Event::Snapshot(Err(crate::tr!("Für eindeutige Intent-Zustände ist ein Factory-Server-Update erforderlich. Aktualisiere den Server und verbinde dich erneut.").into())));
                            online = false;
                            continue;
                        }
                        if !view.snapshot.server_capabilities.iter().any(|c|c==factory_protocol::desktop_reads::SCROLL_CAPABILITY) {
                            sender.send(Event::Snapshot(Err(crate::tr!("Für automatische Listen ist ein Factory-Server-Update erforderlich.").into())));
                            online=false;
                            continue;
                        }
                        if *scope.borrow()!=query { first=true; continue; }
                         // Keep artwork out of the byte-bounded list response and
                         // resolve cache misses by global project ID, not view scope.
                          let mut view=window.receive(&query,view);
                          let mut project_details = tokio::select! {
                              details = common.project_details.lock() => details,
                              _ = scope.changed() => { first = true; continue; }
                          };
                         project_details.retain(|id, detail| view.snapshot.projects.iter()
                             .any(|p| p.id == *id && p.revision == detail.revision));
                         let selected = selected_project_for_view(&query, &view.snapshot.projects);
                          let missing = missing_project_details(&view, selected, &project_details);
                         let fetch = async {
                             for batch in missing.chunks(6) {
                                 let mut requests = tokio::task::JoinSet::new();
                                 for &id in batch {
                                     let client = client.clone();
                                      requests.spawn(async move { client.project(id).await });
                                 }
                                 while let Some(result) = requests.join_next().await {
                                     if let Ok(Ok(project)) = result { project_details.insert(project.id, project); }
                                 }
                             }
                         };
                         tokio::select! {
                             _ = fetch => {},
                             _ = scope.changed() => { first = true; continue; }
                         }
                          attach_project_details(&mut view.snapshot.projects,&project_details);
                          drop(project_details);
                        if *scope.borrow()!=query { first=true; continue; }
                         let snapshot = &mut view.snapshot;
                         snapshot.tickets=view.rows.iter().map(factory_protocol::desktop_reads::IntentRow::list_ticket).collect();
                        snapshots.succeeded();
                        online = true;
                        live_presence = snapshot.server_capabilities.iter()
                            .any(|capability| capability == DESKTOP_PRESENCE_CAPABILITY);
                        common.observe(snapshot, &client, &local_sync_wakeup);
                        sender.send(Event::SnapshotPeer(peer));
                         sender.send(Event::DesktopView(query.clone(),view,window.views()));
                    }
                    Err(error) if snapshots.report_failure(&error) => {
                        online = false;
                        let message = snapshot_error(&error);
                        if matches!(&error, ClientError::Http { status, .. } if matches!(status.as_u16(), 401 | 403)) {
                            sender.send(Event::SnapshotAuthRejected(message));
                        } else {
                            sender.send(Event::Snapshot(Err(message)));
                        }
                    }
                    Err(_) => { online = false; }
                }
            }
        }));
    }
    pub fn is_connected(&self) -> bool {
        self.client.is_some()
    }
    pub fn set_desktop_scope(&mut self,query: factory_protocol::desktop_reads::ViewQuery) {
        let current = crate::scroll_window::scope(self.desktop_scope.borrow().clone());
        if current!=query {
            self.desktop_pending=true;
            self.desktop_scope.send_replace(query);
        }
    }
    pub fn next_desktop_page(&mut self,next: Option<factory_protocol::desktop_reads::PageCursor>,sequence: Option<u64>) {
        if self.desktop_pending {return;}
        if next.is_none() && sequence.is_none() { return; }
        let mut query = self.desktop_scope.borrow().clone();
        query.reverse=false;
        query.before_key=next.as_ref().map(|c| c.sort_key);
        query.before_id=next.map(|c| c.id);
        query.before_sequence=sequence;
        self.desktop_pending=true;
        self.desktop_scope.send_replace(query);
    }
    pub fn previous_desktop_page(&mut self,previous: factory_protocol::desktop_reads::PageCursor) {
        if self.desktop_pending {return;}
        let mut query=self.desktop_scope.borrow().clone();
        query.reverse=true;
        if query.view=="infrastructure" {
            query.before_sequence=Some(previous.sort_key);
        } else {
            query.before_key=Some(previous.sort_key);
            query.before_id=Some(previous.id);
        }
        self.desktop_pending=true;
        self.desktop_scope.send_replace(query);
    }
    pub fn desktop_loaded(&mut self) {self.desktop_pending=false;}
    pub(crate) fn loading_more_desktop_rows(&self) -> bool {
        let query=self.desktop_scope.borrow();
        self.desktop_pending && !query.reverse
            && (query.before_id.is_some() || query.before_sequence.is_some())
    }
    pub fn revisit_desktop_page(&mut self,query: factory_protocol::desktop_reads::ViewQuery) {
        let current=self.desktop_scope.borrow().clone();
        if self.desktop_pending || current==query
            || crate::scroll_window::scope(current)!=crate::scroll_window::scope(query.clone()) {return;}
        self.desktop_pending=true;
        self.desktop_scope.send_replace(query);
    }
    pub fn desktop_query_is_current(&self,query: &factory_protocol::desktop_reads::ViewQuery) -> bool {
        *self.desktop_scope.borrow()==*query
    }
    pub(crate) fn desktop_scope_is_current(&self, query: &factory_protocol::desktop_reads::ViewQuery) -> bool {
        crate::scroll_window::scope(self.desktop_scope.borrow().clone())
            == crate::scroll_window::scope(query.clone())
    }
    pub fn intent_context(&self,id: TicketId,before: Option<u64>) {
        let Some(client)=self.client.clone() else { return; };
        let sender=self.sender();
        self.runtime.spawn(async move {
            sender.send(Event::IntentContext(id,client.intent_context(id,before).await.map_err(|e|e.to_string())));
        });
    }
    pub fn refresh_intent_phases(&self,id: TicketId) {
        let Some(client)=self.client.clone() else { return; };
        let sender=self.sender();
        self.runtime.spawn(async move {
            sender.send(Event::IntentPhaseRefresh(id,client.intent_context(id,None).await
                .map(Box::new).map_err(|e|e.to_string())));
        });
    }
    pub fn session_context(&self,root: CommandId,before: Option<u64>) {
        let Some(client)=self.client.clone() else { return; };
        let sender=self.sender();
        self.runtime.spawn(async move {
            sender.send(Event::SessionContext(root,before,client.session_context(root,before).await.map_err(|e|e.to_string())));
        });
    }
    pub fn session_questions(&self,root: CommandId,ids: Vec<QuestionId>) {
        let Some(client)=self.client.clone() else {return;};
        let sender=self.sender();
        self.runtime.spawn(async move {
            let result=client.management_request("POST","/v1/questions/details",
                &serde_json::json!(desktop_reads::QuestionDetailQuery {ids:ids.clone()})).await
                .map_err(|e|e.to_string()).and_then(|value|serde_json::from_value(value).map_err(|e|e.to_string()));
            sender.send(Event::SessionQuestions(root,ids,result));
        });
    }
    pub fn session_execution(&self, root: CommandId, id: CommandId) {
        let Some(client) = self.client.clone() else { return; };
        let sender = self.sender();
        self.runtime.spawn(async move {
            sender.send(Event::SessionExecution(root, id,
                client.command_execution_context(id).await.map(|context| context.command).map_err(|e| e.to_string())));
        });
    }
    pub fn disconnect(&mut self) {
        {
            let mut shared = self.shared.borrow_mut();
            shared.local_sync = None;
            shared.local_copies.clear();
            shared.client = None;
            shared.desktop_id = None;
            shared.reads = Default::default();
            shared.revision += 1;
            self.connection_revision = shared.revision;
        }
        self.local_sync_immediate.lock().unwrap().clear();
        self.desktop_pending=false;
        self.desktop_scope.send_replace(Default::default());
        self.cancel_intent_archive_read();
        if let Some(task) = self.connection.take() {
            task.abort();
        }
        self.client = None;
        self.desktop_id = None;
        // Ignore already queued responses from the previous connection.
        self.generation += 1;
    }
    fn sender(&self) -> Sender {
        Sender {
            id: self.sender_id,
            tx: self.tx.clone(),
            ctx: self.ctx.clone(),
            generation: self.generation,
            local_readers: None,
        }
    }
    pub fn context(&self) -> &egui::Context {
        &self.ctx
    }
    
    
    pub fn request(&self, id: u64, method: String, path: String, body: Value) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.runtime.spawn(async move {
            sender.send(Event::Request(
                id,
                perform_request(&client, &method, &path, &body).await,
            ));
        });
    }
    // Values and Secrets writes are deliberately never queued on disk or retried.
    pub(crate) fn values_request(&self, method: &'static str, path: String, body: Value)
        -> Option<tokio::sync::oneshot::Receiver<Result<Value, Failure>>> {
        let client = self.client.clone()?;
        let ctx = self.ctx.clone();
        let (tx,rx) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let _ = tx.send(perform_request(&client,method,&path,&body).await);
            ctx.request_repaint();
        });
        Some(rx)
    }
    pub(crate) fn legacy_runner_work(&self, runner: RunnerId)
        -> Option<tokio::sync::oneshot::Receiver<Result<Vec<RunnerWork>, String>>>
    {
        let client = self.client.clone()?;
        let ctx = self.ctx.clone();
        let (mut tx, rx) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let result = tokio::select! {
                result = read_legacy_runner_work(runner, |query| {
                    let client = &client;
                    async move { client.desktop_view(&query).await.map(|(view, _)| view) }
                }) => result,
                _ = tx.closed() => return,
            };
            let _ = tx.send(result.map_err(|error| error.to_string()));
            ctx.request_repaint();
        });
        Some(rx)
    }
    pub(crate) fn tab_status(&self, tabs: Vec<desktop_reads::TabStatusTarget>, request: u64) {
        #[cfg(test)]
        if self.manual_snapshots {return;}
        use factory_protocol::desktop_reads::{PAGE_SIZE, TabStatus, TabStatusQuery};
        let Some(client) = self.client.clone() else { return; };
        let sender = self.sender();
        self.runtime.spawn(async move {
            let mut statuses = Vec::new();
            for batch in tabs.chunks(PAGE_SIZE) {
                let body = serde_json::json!(TabStatusQuery { tabs: batch.to_vec() });
                if let Ok(value) = perform_request(&client, "POST", "/v1/desktop/tab-status", &body).await {
                    if let Ok(rows) = serde_json::from_value::<Vec<TabStatus>>(value) {
                        if rows.len() == batch.len() { statuses.extend(batch.iter().copied().zip(rows)); }
                    }
                }
            }
            sender.send(Event::TabStatus(request, statuses));
        });
    }

    pub(crate) fn project_sync_status(&self, project: ProjectId, request: u64, compare: bool) {
        let Some(client) = self.client.clone() else { return; };
        let sender = self.sender();
        self.runtime.spawn(async move {
            let path = format!("/v1/projects/{project}/sync-status?compare={compare}");
            let view = perform_request(&client, "GET", &path, &Value::Null).await.ok()
                .and_then(|value| serde_json::from_value(value).ok());
            sender.send(Event::ProjectSyncStatus(project, request, view));
        });
    }

    pub(crate) fn provider_usage(&self, request: u64) {
        let Some(client)=self.client.clone() else {return;};
        let sender=self.sender();
        self.runtime.spawn(async move {
            let rows=read_provider_usage(&client).await;
            sender.send(Event::ProviderUsage(request,rows));
        });
    }

    pub(crate) fn statistics(&self, target: crate::statistics::Target,request:RequestId) {
        let Some(client)=self.client.clone() else {return;};
        let sender=self.sender();
        self.runtime.spawn(async move {
            let result=perform_request(&client,"GET",&target.path(),&Value::Null).await
                .map_err(|error|error.message)
                .and_then(|value|serde_json::from_value(value).map_err(|error|error.to_string()));
            sender.send(Event::Statistics(target,request,result));
        });
    }

    pub(crate) fn integrations(&self, project: ProjectId, revision: u64) {
        let Some(client) = self.client.clone() else { return; };
        let sender = self.sender();
        self.runtime.spawn(async move {
            let path = format!("/v1/projects/{project}/integrations?pending_only=true");
            let result = perform_request(&client, "GET", &path, &Value::Null).await.and_then(decode_integration);
            sender.send(Event::IntegrationPage(project, revision, result));
        });
    }
    pub(crate) fn local_targets(&self, project: ProjectId, request: u64, after: Option<String>) {
        let Some(client)=self.client.clone() else {return;};
        let sender=self.sender();
        self.runtime.spawn(async move {
            let mut path=format!("/v1/projects/{project}/local-targets");
            if let Some(after)=after {path.push_str(&format!("?after={after}"));}
            let result=perform_request(&client,"GET",&path,&Value::Null).await.and_then(|value|
                serde_json::from_value(value).map_err(|e|Failure {message:e.to_string(),uncertain:false}));
            sender.send(Event::LocalTargets(project,request,result));
        });
    }
    pub(crate) fn choose_local_copy(&self, project: ProjectId) {
        #[cfg(test)]
        if self.manual_snapshots { return; }
        // This is a local action. The app retains the originating server even if
        // the connection changes while the system picker is open.
        let mut sender = self.sender();
        sender.generation = u64::MAX;
        crate::native_dialog::spawn(move || {
            let folder=rfd::FileDialog::new().pick_folder()
                .and_then(|path|path.into_os_string().into_string().ok());
            sender.send(Event::LocalCopyFolder(project,folder));
        });
    }
    pub(crate) fn project_merger_page(&self, project: ProjectId, requests: Vec<RequestId>, git_before: Option<u64>, git_integration: Option<u64>, intent:Option<TicketId>) {
        self.project_merger_read(project,requests,git_before,git_integration,None,intent);
    }
    pub(crate) fn project_merger_tasks(&self,project:ProjectId,requests:Vec<RequestId>,git_before:Option<u64>,tasks_before:Option<u64>) {
        self.project_merger_read(project,requests,git_before,None,tasks_before,None);
    }
    fn project_merger_read(&self, project: ProjectId, requests: Vec<RequestId>, git_before: Option<u64>, git_integration: Option<u64>, tasks_before:Option<u64>, intent:Option<TicketId>) {
        let Some(client)=self.client.clone() else {return;};
        let sender=self.sender();
        self.runtime.spawn(async move {
            let result=perform_request(&client,"POST",&format!("/v1/projects/{project}/merger/open"),
                &serde_json::json!(project_sync::MergerQuery {requests,git_before,timeline:true,git_integration,tasks_before}))
                .await.and_then(|value|serde_json::from_value(value)
                    .map_err(|e|Failure {message:e.to_string(),uncertain:false}));
            sender.send(match git_integration {
                Some(id)=>Event::MergerTask(project,id,intent,result),
                None=>Event::Merger(project,result),
            });
        });
    }

    pub(crate) fn configure_local_copies(&mut self, server: &str, settings: &[crate::persistence::LocalCopy]) {
        let copies=settings.iter().filter(|c|c.server.trim_end_matches('/')==server.trim_end_matches('/')).cloned().collect::<Vec<_>>();
        let mut shared = self.shared.borrow_mut();
        if shared.local_copies==copies && shared.local_sync.is_some() {return;}
        let Some(client)=self.client.clone() else {return;};
        #[cfg(test)]
        if self.manual_snapshots {return;}
        shared.local_sync=None;
        for removed in shared.local_copies.iter().filter(|old|!copies.iter().any(|c|c.project==old.project)) {
            let client=client.clone();let project=removed.project;
            self.runtime.spawn(async move {let _=perform_request(&client,"DELETE",&format!("/v1/projects/{project}/local-targets"),&Value::Null).await;});
        }
        shared.local_copies=copies.clone();
        let mut sender=self.sender();
        sender.local_readers = Some(shared.reads.subscribers.clone());
        let desktop=self.desktop_id;
        let changed=self.local_sync_wakeup.clone();
        let immediate=self.local_sync_immediate.clone();
        shared.local_sync=Some(AbortTask(self.runtime.spawn(async move {
            let name=std::env::var("COMPUTERNAME").or_else(|_|std::env::var("HOSTNAME"))
                .unwrap_or_else(|_|"Desktop".into()).chars().take(80).collect::<String>();
            let result: anyhow::Result<()> = async {
                let wake=changed.clone();
                let mut watcher=factory_platform::file_changes::FileChanges::new(move ||wake.notify_one())?;
                let mut quiet = std::collections::BTreeMap::new();
                let mut retries = std::collections::BTreeMap::<ProjectId,std::time::Instant>::new();
                loop {
                    let mut next = None;
                    watcher.update(copies.iter().map(|copy|PathBuf::from(&copy.path)).collect())?;
                    watcher.check()?;
                    for copy in &copies {
                        if let Some(due)=retries.get(&copy.project).copied().filter(|due|*due>std::time::Instant::now()) {
                            next=Some(next.map_or(due,|old:std::time::Instant|old.min(due)));
                            continue;
                        }
                        retries.remove(&copy.project);
                        let mut report=project_sync::TargetReport {auto_submit_at_ms:None,name:name.clone(),path:copy.path.clone(),
                            commit:None,phase:project_sync::TargetPhase::Waiting};
                        let force = immediate.lock().unwrap().remove(&copy.project);
                        let gate = quiet.entry(copy.project).or_insert_with(crate::personal_checkout::QuietPeriod::default);
                        let result=sync_local_copy(&client,copy,&mut report,&sender,desktop,gate,force).await;
                        if matches!(result,Ok(false)) {
                            if force { immediate.lock().unwrap().insert(copy.project); }
                            let due = std::time::Instant::now() + Duration::from_secs(1);
                            retries.insert(copy.project,due);
                            next = Some(next.map_or(due, |old: std::time::Instant| old.min(due)));
                            continue;
                        }
                        if let Err(error)=result {
                            if force { immediate.lock().unwrap().insert(copy.project); }
                            eprintln!("Local checkout {}/{}: {error:#}",copy.project,copy.path);
                            sender.send(Event::LocalSyncFailure(copy.project,error.to_string()));
                            report.phase=project_sync::TargetPhase::Unavailable;
                            report.auto_submit_at_ms = None;
                            let due = std::time::Instant::now() + Duration::from_secs(5);
                            retries.insert(copy.project,due);
                            next = Some(next.map_or(due, |old: std::time::Instant| old.min(due)));
                        }
                        if let Some(due) = gate.wake_at().filter(|_|report.auto_submit_at_ms.is_some()) {
                            next = Some(next.map_or(due, |old: std::time::Instant| old.min(due)));
                        }
                        let _=perform_request(&client,"PUT",&format!("/v1/projects/{}/local-targets",copy.project),&serde_json::json!(&report)).await;
                        sender.send(Event::LocalTarget(copy.project,report));
                    }
                    match next {
                        Some(due) => { tokio::select! {
                            _ = changed.notified() => {},
                            _ = tokio::time::sleep_until(due.into()) => {},
                        } }
                        None => changed.notified().await,
                    }
                }
            }.await;
            if let Err(error)=result {
                for copy in &copies {
                    sender.send(Event::LocalSyncFailure(copy.project,error.to_string()));
                    let report=project_sync::TargetReport {auto_submit_at_ms:None,name:name.clone(),path:copy.path.clone(),
                        commit:None,phase:project_sync::TargetPhase::Unavailable};
                    let _=perform_request(&client,"PUT",&format!("/v1/projects/{}/local-targets",copy.project),&serde_json::json!(&report)).await;
                    sender.send(Event::LocalTarget(copy.project,report));
                }
            }
        })));
    }
    pub(crate) fn take_over_local(&self, project: ProjectId) {
        self.local_sync_immediate.lock().unwrap().insert(project);
        self.local_sync_wakeup.notify_one();
    }
    pub fn reconcile(&self, id: u64, method: String, path: String, body: Value) {
        let Some(client) = self.client.clone() else { return; };
        let sender = self.sender();
        self.runtime.spawn(async move {
            if matches!(method.as_str(), "LOCAL_SSH_SAVE" | "RUNNER_HELPER") {
                sender.send(Event::Request(id, crate::operations::reconcile(&method, &path, &body).await));
                return;
            }
            if oauth_completion_path(&method, &path) {
                sender.send(Event::Request(id, oauth_completion_status(&client, &path, &body).await));
                return;
            }
            if method == "POST" && path.starts_with("/v1/devices/") && path.ends_with("/revoke") {
                match client.management_request_detailed("GET", "/v1/devices", &Value::Null).await {
                    Ok(value) => {
                        let target = path.trim_start_matches("/v1/devices/").trim_end_matches("/revoke");
                        match value.as_array().and_then(|devices| devices.iter().find(|d| d["id"] == target)) {
                            Some(device) if device["revoked"] == true => {
                                sender.send(Event::Request(id, Ok(device.clone())));
                                return;
                            }
                            Some(device) if device["revoked"] == false => {}
                            _ => {
                                sender.send(Event::Request(id, Err(Failure { message: "Device missing from revocation status read".into(), uncertain: true })));
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        sender.send(Event::Request(id, Err(error.into())));
                        return;
                    }
                }
            }
            if method == "DELETE" && path.starts_with("/v1/projects/") && path.contains("/releases/") {
                let observation = client.management_request_detailed("GET", &path, &Value::Null).await;
                match observation {
                    Ok(value) => {
                        use factory_protocol::releases::{Detail, Status};
                        let run = serde_json::from_value::<Detail>(value).ok().map(|detail| detail.release);
                        match run.filter(|run| path == format!("/v1/projects/{}/releases/{}", run.project, run.id)) {
                            Some(run) if run.cancel_requested || run.status != Status::Running => {
                                sender.send(Event::Request(id, Ok(Value::Null)));
                                return;
                            }
                            Some(_) => {} // The exact run is active and has no cancel flag yet.
                            None => {
                                sender.send(Event::Request(id, Err(Failure { message: "Invalid release cancellation receipt".into(), uncertain: true })));
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        sender.send(Event::Request(id, Err(error.into())));
                        return;
                    }
                }
            }
            if method == "POST" && path.starts_with("/v1/projects/") && path.ends_with("/releases") {
                if let Some(run) = body["request_id"].as_str() {
                    let detail = format!("{path}/{run}");
                    match client.management_request_detailed("GET", &detail, &Value::Null).await {
                        Ok(value) => {
                            sender.send(Event::Request(id, Ok(value["release"].clone())));
                            return;
                        }
                        Err(error) if matches!(&error.error, ClientError::Http { status, .. } if status.as_u16() == 404) => {}
                        Err(error) => {
                            sender.send(Event::Request(id, Err(error.into())));
                            return;
                        }
                    }
                }
            }
            sender.send(Event::Request(id, perform_request(&client, &method, &path, &body).await));
        });
    }
    pub fn durable_request(
        &self,
        id: u64,
        settings: crate::persistence::Settings,
        method: String,
        path: String,
        body: Value,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        let _ = self.storage_tx.send(StorageWrite {
            sender: self.sender(),
            settings,
            request: Some(DurableRequest {
                id,
                client,
                sender,
                method,
                path,
                body,
            }),
            ack: None,
        });
    }
    pub fn events(&self, after: u64) {
        let Some(c) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.runtime.spawn(async move {
            s.send(Event::Events(
                c.management_request(
                    "GET",
                    &format!("/v1/desktop/events?after={after}"),
                    &Value::Null,
                )
                .await
                .map_err(|e| e.to_string())
                .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())),
            ));
        });
    }
    pub fn task_payload(&self, id: TicketId, revision: Revision, request: u64) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.runtime.spawn(async move {
            sender.send(Event::TaskPayload(
                id,
                revision,
                request,
                client.task_payload(id).await.map_err(|e| e.to_string()),
            ));
        });
    }
    pub fn cancel_intent_archive_read(&mut self) {
        self.intent_archive_read = None;
    }
    pub fn intent_archive_page(&mut self, project: ProjectId, query: IntentArchiveQuery, request: u64) -> bool {
        let Some(client) = self.client.clone() else { return false; };
        let sender = self.sender();
        self.intent_archive_read = Some(AbortTask(self.runtime.spawn(async move {
            sender.send(Event::IntentArchivePage(request,
                client.intent_archive(project, &query).await.map_err(|error| error.to_string())));
        })));
        true
    }
    pub fn open_archived_intent(&self, id: TicketId, request: u64) -> bool {
        let Some(client) = self.client.clone() else { return false; };
        let sender = self.sender();
        self.runtime.spawn(async move {
            sender.send(Event::OpenArchivedIntent(request,
                client.task_payload(id).await.map_err(|error| error.to_string())));
        });
        true
    }
    pub fn task_history(&self, dialog: RequestId, ticket: TicketId, before: Option<u64>) {
        let Some(client) = self.client.clone() else { return };
        let sender = self.sender();
        self.runtime.spawn(async move {
            let mut path = format!("/v1/tasks/{ticket}/history");
            if let Some(before) = before {
                path.push_str(&format!("?before={before}"));
            }
            let result = client.management_request("GET", &path, &Value::Null).await
                .map_err(|e| e.to_string())
                .and_then(|value| serde_json::from_value(value).map_err(|e| e.to_string()));
            sender.send(Event::TaskHistory(dialog, before, result));
        });
    }
    pub fn history(&self, before: Option<u64>) {
        let Some(c) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.runtime.spawn(async move {
            let path = before.map_or_else(
                || "/v1/events/history".to_string(),
                |v| format!("/v1/events/history?before={v}"),
            );
            s.send(Event::History(
                c.management_request("GET", &path, &Value::Null)
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())),
            ));
        });
    }
    pub fn notification_head(&self) {
        let Some(client)=self.client.clone() else { return; };
        let sender=self.sender();
        let epoch=self.notification_epoch();
        self.runtime.spawn(async move {
            sender.send(Event::NotificationRead(epoch,Box::new(Event::Notifications(
                client.notifications(None).await.map_err(|e|e.to_string()),false))));
        });
    }
    pub fn unread_notifications(&self, before: Option<u64>) {
        let Some(client) = self.client.clone() else { return; };
        let sender = self.sender();
        let epoch=self.notification_epoch();
        self.runtime.spawn(async move {
            sender.send(Event::NotificationRead(epoch,Box::new(Event::UnreadNotifications(client.unread_notifications(before).await
                .map_err(|e| e.to_string()), before.is_some()))));
        });
    }
    pub(crate) fn file_preview(&self, ctx: egui::Context, command: CommandId, target: String,
        result: crate::conversation::FilePreviewResult) {
        let Some(client) = self.client.clone() else {
            *result.lock().unwrap() = Some(Err(()));
            return;
        };
        self.runtime.spawn(async move {
            let preview = client.file_preview(command, &factory_protocol::file_preview::Request { target, offset: None, version: None }).await.map_err(|_| ());
            *result.lock().unwrap() = Some(preview);
            ctx.request_repaint();
        });
    }

    pub(crate) fn save_workspace_file(&self, command: CommandId, target: String) {
        let Some(client) = self.client.clone() else { return; };
        let sender = self.sender();
        self.runtime.spawn(async move {
            let result = async {
                use base64::Engine;
                use std::io::Write;
                use factory_protocol::file_preview::{Preview, Request, CHUNK_SIZE};
                let name = std::path::Path::new(&target).file_name().unwrap_or_default().to_string_lossy().into_owned();
                let path = tokio::task::spawn_blocking(move || rfd::FileDialog::new().set_file_name(name).save_file()).await?;
                let Some(path) = path else { return Ok::<_, anyhow::Error>(crate::tr!("Export abgebrochen").to_string()); };
                let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(std::path::Path::new(".")))?;
                let mut offset = 0u64;
                let mut version = None;
                loop {
                    let reply = client.file_preview(command, &Request { target: target.clone(), offset: Some(offset), version: version.clone() }).await?;
                    let Preview::Download { data, bytes, version: received } = reply else {
                        anyhow::bail!("{}", crate::tr!("Die Datei ist im Worktree nicht verfügbar."));
                    };
                    anyhow::ensure!(version.as_ref().is_none_or(|v| v == &received), "File changed during download");
                    let chunk = base64::engine::general_purpose::STANDARD.decode(data)?;
                    anyhow::ensure!(chunk.len() <= CHUNK_SIZE && offset + chunk.len() as u64 <= bytes
                        && (!chunk.is_empty() || offset == bytes), "Invalid file chunk");
                    file.write_all(&chunk)?;
                    offset += chunk.len() as u64;
                    version = Some(received);
                    if offset == bytes { break; }
                }
                file.as_file().sync_all()?;
                file.persist(&path).map_err(|e| e.error)?;
                Ok(path.display().to_string())
            }.await;
            sender.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }

    pub fn archive(&self, id: CommandId, mode: ArchiveRead, request: u64, versions: bool) {
        let Some(c) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.runtime.spawn(async move {
            let result = read_session_archive(mode, |after, before| {
                let c = &c;
                async move {
                    if versions {
                        c.archive_window(id, after, before).await
                    } else {
                        c.conversation_window(id, after, before).await
                    }.map_err(|e| e.to_string())
                }
            }).await;
            s.send(Event::Archive(id, request, mode, result.map(Box::new)));
        });
    }
    pub fn overview_archive(&self, execution: CommandId, request: u64, commands: Vec<CommandId>, known: Vec<(CommandId, u64)>) -> bool {
        let Some(client) = self.client.clone() else { return false; };
        let sender = self.sender();
        self.runtime.spawn(async move {
            let result = async {
                if commands.iter().copied().eq(known.iter().map(|(id, _)| *id)) {
                    // Idle turns often have nothing new. Check the cursors before
                    // reading and projecting another full transcript window.
                    let mut unchanged = Vec::new();
                    for (id, sequence) in known {
                        let window = client.conversation_window(id, Some(sequence), None).await?;
                        if window.latest_sequence != sequence { break; }
                        unchanged.push((id, window));
                    }
                    if unchanged.len() == commands.len() { return Ok(unchanged); }
                }
                let mut windows = Vec::new();
                for command in commands {
                    windows.push((command, client.conversation_window(command, None, None).await?));
                }
                Ok(windows)
            }.await;
            sender.send(Event::OverviewArchive(execution, request, result.map_err(|e: ClientError| e.to_string())));
        });
        true
    }
    pub fn pick_attachments(&self, target: RequestId) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            if let Some(paths) = rfd::FileDialog::new()
                .set_title(crate::tr!("Bilder und Dateien anhängen"))
                .pick_files()
            {
                for path in paths {
                    s.send(Event::Attachment(target, load_attachment(&path)));
                }
            }
        });
    }
    pub fn pick_question_images(&self, server: String, question: QuestionId) {
        let sender = self.sender();
        self.runtime.spawn_blocking(move || {
            if let Some(paths) = rfd::FileDialog::new().set_title(crate::tr!("Bilder hinzufügen"))
                .add_filter("PNG, JPEG, GIF, WebP", &["png", "jpg", "jpeg", "gif", "webp"]).pick_files()
            {
                for path in paths {
                    let image = load_attachment(&path).and_then(|attachment| match attachment {
                        InputAttachment::Image(image) => Ok(image),
                        InputAttachment::File(_) => Err("PNG, JPEG, GIF oder WebP erforderlich".into()),
                    });
                    sender.send(Event::QuestionImage(server.clone(), question, image));
                }
            }
        });
    }
    pub fn load_attachments(&self, target: RequestId, paths: Vec<PathBuf>) {
        self.load_native_attachments(String::new(), AttachmentTarget::Prompt(target), paths);
    }
    pub(crate) fn load_native_attachments(&self, server: String, target: AttachmentTarget, paths: Vec<PathBuf>) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            for path in paths {
                s.send(target.event(server.clone(), load_attachment(&path)));
            }
        });
    }
    pub(crate) fn attach_clipboard_image(&self, server: String, target: AttachmentTarget, name: &'static str, bytes: Vec<u8>) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            s.send(target.event(server, clipboard_attachment(name, &bytes)));
        });
    }
    pub(crate) fn save_log(&self, rows: Vec<crate::log_view::Row>, anonymized: bool,
        source_name: impl Fn(crate::views::LogSource) -> String + Send + 'static) {
        let sender = self.sender();
        self.runtime.spawn_blocking(move || {
            let name = if anonymized { "yoloforge-log-anonymized.txt" } else { "yoloforge-log.txt" };
            if let Some(path) = rfd::FileDialog::new().set_title(crate::tr!("Log exportieren"))
                .set_file_name(name).save_file()
            {
                let text = crate::log_view::export_text(&rows, anonymized, source_name);
                sender.send(Event::Saved(crate::persistence::write_new(&path, text.as_bytes())
                    .map(|()| path.display().to_string())
                    .map_err(|error| crate::tr!("Log konnte nicht gespeichert werden: {error}", error = error.to_string()))));
            }
        });
    }

    pub fn save_json(&self, name: &str, value: Value) {
        let s = self.sender();
        let name = name.to_string();
        self.runtime.spawn_blocking(move || {
            if let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() {
                s.send(Event::Saved(
                    crate::persistence::write_new(
                        &path,
                        &serde_json::to_vec_pretty(&value).unwrap_or_default(),
                    )
                    .map(|()| path.display().to_string())
                    .map_err(|e| e.to_string()),
                ));
            }
        });
    }
    pub fn save_screenshot(&self, path: PathBuf, pixels: std::sync::Arc<egui::ColorImage>) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            let result = (|| -> anyhow::Result<String> {
                let bytes = pixels
                    .pixels
                    .iter()
                    .flat_map(|p| p.to_array())
                    .collect::<Vec<_>>();
                let image =
                    image::RgbaImage::from_raw(pixels.size[0] as u32, pixels.size[1] as u32, bytes)
                        .ok_or_else(|| anyhow::anyhow!("{}", crate::tr!("Ungültiger Screenshot", )))?;
                let mut data = std::io::Cursor::new(Vec::new());
                image::DynamicImage::ImageRgba8(image)
                    .write_to(&mut data, image::ImageFormat::Png)?;
                crate::persistence::write_new(&path, &data.into_inner())?;
                Ok(path.display().to_string())
            })();
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }
    pub fn preview(
        &self,
        key: String,
        image: PromptImage,
        full: bool,
        max_texture_side: usize,
    ) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            let bytes = crate::persistence::image_bytes(&image);
            let result = decode_preview(bytes, full, max_texture_side);
            s.send(Event::Preview(key, result.map_err(|e| e.to_string())));
        });
    }
    pub fn save_archive_file(&self, command: CommandId, hash: String, name: String) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.runtime.spawn(async move {
            let result = crate::persistence::download_file(&client, command, &hash, &name).await;
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }
    pub fn save_subagent_file(&self, root: CommandId, file: ArchiveBlob) {
        let Some(client)=self.client.clone() else { return; };
        let s=self.sender();
        self.runtime.spawn(async move {
            let result=crate::persistence::download_archive_bytes(&client,root,&file,&file.name,true).await;
            s.send(Event::Saved(result.map_err(|e|e.to_string())));
        });
    }
    pub fn export_archive(&self, commands: Vec<CommandId>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.runtime.spawn(async move {
            let result = async {
                use std::io::Write;
                let path = tokio::task::spawn_blocking(|| rfd::FileDialog::new().set_file_name("opencode-archiv.jsonl").save_file()).await?;
                let Some(path) = path else { return Ok::<_, anyhow::Error>(crate::tr!("Export abgebrochen").to_string()); };
                anyhow::ensure!(!path.exists(), crate::tr!("Zieldatei existiert bereits"));
                let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(std::path::Path::new(".")))?;
                for command in commands {
                    let mut page = client.archive(command, 0, None).await?;
                    let revision = page.status.as_ref().map_or(0, |s| s.revision);
                    writeln!(file, "{}", serde_json::json!({"command_id":command,"status":page.status,"termination":page.termination}))?;
                    loop {
                        for entry in &page.entries { writeln!(file, "{}", serde_json::json!({"command_id":command,"entry":entry}))?; }
                        let after = page.next_after;
                        if page.entries.is_empty() { break; }
                        page = client.archive(command, after, Some(revision)).await?;
                        anyhow::ensure!(page.next_after >= after, crate::tr!("Archivcursor rückläufig"));
                    }
                }
                writeln!(file, "{{\"export_complete\":true}}")?;
                file.as_file().sync_all()?; file.persist_noclobber(&path).map_err(|e| e.error)?;
                Ok(path.display().to_string())
            }.await;
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }
    pub fn save_input_file(&self, name: String, data: String) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            use base64::Engine;
            let result = (|| -> anyhow::Result<String> {
                anyhow::ensure!(data.len() <= 6 * 1024 * 1024, crate::tr!("Inline-Datei zu groß"));
                let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(
                        std::path::Path::new(&name)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                    )
                    .save_file()
                {
                    crate::persistence::write_new(&path, &bytes)?;
                    Ok(path.display().to_string())
                } else {
                    Ok(crate::tr!("Export abgebrochen").into())
                }
            })();
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }
    pub fn start_local(&self) {
        // Render/interaction tests must never start user services.
        #[cfg(test)]
        {
            self.context().data_mut(|data| data.insert_temp(egui::Id::new("test-local-factory-started"), true));
            return;
        }
        #[cfg(not(test))]
        {
            let s = self.sender();
            self.runtime.spawn(async move {
                s.send(Event::Local(
                    crate::persistence::start_local(|step| s.send(Event::LocalProgress(step)))
                        .await
                        .map_err(|e| e.to_string()),
                ));
            });
        }
    }
    pub fn local_runners(&self, server: String, action: crate::local_runners::Action) {
        let client = self.client.clone();
        let mut sender = self.sender();
        // Local process operations must finish even if the UI changes connections.
        sender.generation = u64::MAX;
        self.runtime.spawn(async move {
            let report=match action {
                crate::local_runners::Action::Restart {id}=>crate::local_runners::perform_restart(&server,id).await,
                action=> {
                    let Some(client)=client else {return;};
                    crate::local_runners::perform(&client,&server,action).await
                }
            };
            sender.send(Event::LocalRunners(report));
        });
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/impl_Backend.rs"));

#[cfg(test)]
#[path = "../tests/unit/backend/indexed_reads_tests.rs"]
mod indexed_reads_tests;

fn wake_local_sync(wakeup: &tokio::sync::Notify, event: &FactoryEvent) {
    if event.kind == "project.sync" {
        wakeup.notify_one();
    }
}

fn desktop_event_relevant(query: &factory_protocol::desktop_reads::ViewQuery,event: &FactoryEvent) -> bool {
    if event.kind.starts_with("project.") || event.payload.is_null() { return true; }
    if let (Some(project),Some(owner))=(query.project,event.payload["project_id"].as_str()) {
        if project.to_string()!=owner { return false; }
    }
    if let (Some(root),Some(owner))=(query.session,event.payload["root_command_id"].as_str()) {
        if root.to_string()!=owner && query.intent.is_none_or(|id|event.aggregate_id!=id.to_string()) { return false; }
    }
    true
}

fn decode_preview(
    bytes: Vec<u8>,
    full: bool,
    max_texture_side: usize,
) -> anyhow::Result<egui::ColorImage> {
    let mut reader =
        image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let decoded = reader.decode()?;
    let max_texture_side = u32::try_from(max_texture_side.max(1)).unwrap_or(u32::MAX);
    let (max_width, max_height) = if full {
        (max_texture_side, max_texture_side)
    } else {
        (256.min(max_texture_side), 192.min(max_texture_side))
    };
    let decoded = decoded.thumbnail(max_width, max_height).into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [decoded.width() as usize, decoded.height() as usize],
        decoded.as_raw(),
    ))
}
#[derive(Default)]
struct SnapshotStatus {
    can_retry: bool,
}

impl SnapshotStatus {
    fn succeeded(&mut self) {
        self.can_retry = true;
    }

    fn report_failure(&mut self, error: &ClientError) -> bool {
        let transient = match error {
            ClientError::Transport | ClientError::RequestTimeout | ClientError::DesktopSnapshotTimeout => true,
            ClientError::Http { status, code, .. } =>
                status.is_server_error() || status.as_u16() == 429
                    || (status.as_u16() == 404 && code.is_none()),
            ClientError::InvalidResponse | ClientError::DesktopReadTooLarge
                | ClientError::UnsupportedIntentState => false,
        };
        // Only an already established connection gets a grace attempt.
        !std::mem::take(&mut self.can_retry) || !transient
    }
}

fn snapshot_retry_delay(online:bool,live_presence:bool)->Option<Duration> {
    if online && live_presence {None}
    else {Some(Duration::from_secs(if online {10} else {3}))}
}

async fn wait_for_snapshot(
    dirty: &mut tokio::sync::watch::Receiver<u64>,
    fallback: Option<Duration>,
    batch: Duration,
) {
    tokio::select! {
        _ = async {
            if let Some(delay)=fallback {tokio::time::sleep(delay).await;}
            else {std::future::pending::<()>().await;}
        } => {}
        changed = dirty.changed() => {
            if changed.is_ok() {
                // Fixed batching window: continuous events cannot postpone a
                // refresh forever. Consume only events preceding the request.
                tokio::time::sleep(batch).await;
                dirty.borrow_and_update();
            } else {
                if let Some(delay)=fallback {tokio::time::sleep(delay).await;}
                else {std::future::pending::<()>().await;}
            }
        }
    }
}

fn snapshot_error(error: &ClientError) -> String {
    match error {
        ClientError::UnsupportedIntentState =>
            crate::tr!("Factory und Desktop-GUI für eindeutige Intent-Zustände gemeinsam aktualisieren.").into(),
        ClientError::Http { status, .. } if status.as_u16() == 404 =>
            crate::tr!("Desktop-API antwortet mit HTTP 404 (/v1/desktop/snapshot). Bei einer zuvor funktionierenden Verbindung das Proxy-Routing und den Factory-Healthcheck prüfen. Bei einer neuen Verbindung auch die Serveradresse und Factory-Version prüfen.").into(),
        ClientError::Http { status, .. } if matches!(status.as_u16(), 401 | 403) =>
            crate::tr!("Zugang zum Server abgelehnt. Unter „Verbindung …“ Serveradresse und Zugangstoken prüfen; ein Projekt muss dafür noch nicht eingerichtet sein.").into(),
        ClientError::Transport =>
            crate::tr!("Server nicht erreichbar. Unter „Verbindung …“ einen vorhandenen Server wählen oder eine lokale Factory starten. Die Verbindung wird automatisch erneut geprüft.").into(),
        _ => error.to_string(),
    }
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
#[derive(Clone)]
struct Sender {
    id: RequestId,
    tx: mpsc::Sender<Envelope>,
    ctx: egui::Context,
    generation: u64,
    local_readers: Option<std::sync::Arc<std::sync::Mutex<Vec<std::sync::Weak<ReadSubscriber>>>>>,
}
impl Sender {
    fn send(&self, event: Event) {
        if let Some(readers) = &self.local_readers {
            match &event {
                Event::LocalTarget(project, report) => {
                    each_reader(readers, |reader| {
                        if reader.sender.id != self.id {
                            reader.sender.send(Event::LocalTarget(*project, report.clone()));
                        }
                    });
                }
                Event::LocalSyncFailure(project, error) => {
                    each_reader(readers, |reader| {
                        if reader.sender.id != self.id {
                            reader.sender.send(Event::LocalSyncFailure(*project, error.clone()));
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
        self.ctx.request_repaint();
    }
}
struct StorageWrite {
    sender: Sender,
    settings: crate::persistence::Settings,
    request: Option<DurableRequest>,
    ack: Option<mpsc::Sender<anyhow::Result<()>>>,
}

fn wait_for_settings_write(rx: mpsc::Receiver<anyhow::Result<()>>, timeout: Duration) -> anyhow::Result<()> {
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(anyhow::anyhow!(crate::tr!("Schreibdienst für desktop.json wurde beendet"))),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(anyhow::anyhow!(crate::tr!(
            "Schreibdienst für desktop.json antwortete nicht innerhalb von {} Sekunden", timeout.as_secs()
        ))),
    }
}

#[cfg(test)]
#[path = "../tests/unit/backend/settings_write_tests.rs"]
mod settings_write_tests;

struct DurableRequest {
    id: u64,
    client: FactoryClient,
    sender: Sender,
    method: String,
    path: String,
    body: Value,
}
async fn sync_local_copy(client: &FactoryClient, copy: &crate::persistence::LocalCopy,
    report: &mut project_sync::TargetReport, sender: &Sender, desktop: Option<RequestId>,
    quiet: &mut crate::personal_checkout::QuietPeriod, force: bool) -> anyhow::Result<bool> {
    let response=match perform_request(client,"GET",&format!("/v1/projects/{}/local-sync",copy.project),&Value::Null).await {
        Ok(value)=>value,Err(error)=>{
            eprintln!("Local checkout connection {}/{}: {}",copy.project,copy.path,error.message);
            return Ok(false);
        },
    };
    sync_checkout_with_quiet(client, copy, report, sender, serde_json::from_value(response)?,desktop,quiet,force).await
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/sync_checkout.rs"));

async fn sync_checkout_with_quiet(client: &FactoryClient, copy: &crate::persistence::LocalCopy,
    report: &mut project_sync::TargetReport, sender: &Sender, state: project_sync::CheckoutState,
    desktop: Option<RequestId>, quiet: &mut crate::personal_checkout::QuietPeriod, force: bool) -> anyhow::Result<bool> {
    client.synchronize_checkout(copy.project, &copy.path, copy.import_existing, state,
        desktop.map_or(project_sync::QuietOwner::UnidentifiedDesktop,project_sync::QuietOwner::Desktop), report, quiet, force,
        |report| sender.send(Event::LocalTarget(copy.project,report.clone()))).await
}

#[cfg(test)]
#[path = "../tests/unit/backend/local_sync_tests.rs"]
mod local_sync_tests;

struct AbortTask(tokio::task::JoinHandle<()>);
pub(crate) fn oauth_completion_path(method: &str, path: &str) -> bool {
    method == "POST" && path.starts_with("/v1/model-settings/accesses/") && path.ends_with("/oauth/complete")
}

pub(crate) fn journal_reconcilable(method: &str, path: &str, body: &Value) -> bool {
    matches!(method, "LOCAL_SSH_SAVE" | "RUNNER_HELPER") ||
        matches!(method, "POST" | "PATCH" | "PUT" | "DELETE") && (
            body["request_id"].is_string() || body["task"]["request_id"].is_string()
            || (method == "POST" && path == "/v1/tasks/submit-with-model"
                && body["submission"]["task"]["request_id"].is_string())
            || oauth_completion_path(method, path)
            || (method == "POST" && path.starts_with("/v1/devices/") && path.ends_with("/revoke"))
            || (method == "DELETE" && path.starts_with("/v1/projects/") && path.contains("/releases/")))
}

async fn oauth_completion_status(client: &FactoryClient, path: &str, body: &Value) -> Result<Value, Failure> {
    use serde_json::json;
    let malformed = || Failure { message: "Invalid OAuth completion receipt".into(), uncertain: true };
    let attempt = body["attempt_id"].as_str().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
        .ok_or_else(malformed)?;
    let value = match client.management_request_detailed("GET", &format!("{path}/{attempt}"), &Value::Null).await {
        Ok(value) => value,
        Err(error) if matches!(&error.error, ClientError::Http { status, .. } if status.as_u16() == 404) => {
            return Ok(json!({"state":"status_unsupported"}));
        }
        Err(error) => return Err(error.into()),
    };
    let access = path.strip_prefix("/v1/model-settings/accesses/").and_then(|rest| rest.split('/').next()).ok_or_else(malformed)?;
    if value["attempt_id"] != attempt || value["access_id"] != access { return Err(malformed()); }
    let outcome = &value["outcome"];
    if outcome["connected"] == true || outcome["cancelled"] == true || matches!(outcome["state"].as_str(),
        Some("interrupted" | "expired" | "wrong_account" | "not_imported" | "provider_unresolved")) {
        Ok(outcome.clone())
    } else if matches!(outcome["state"].as_str(), Some("completing" | "not_started")) {
        Err(Failure { message: format!("OAuth completion status: {}", outcome["state"]), uncertain: true })
    } else { Err(malformed()) }
}

fn decode_integration<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, Failure> {
    serde_json::from_value(value).map_err(|error| Failure { message: error.to_string(), uncertain: true })
}

fn missing_intent_settings_route(method: &str, path: &str, failure: &factory_protocol::client::RequestFailure) -> bool {
    method == "GET"
        && path.strip_prefix("/v1/tasks/").and_then(|path| path.strip_suffix("/settings"))
            .is_some_and(|id| id.parse::<TicketId>().is_ok())
        && matches!(&failure.error, ClientError::Http { status, code: Some(ErrorCode::NotFound), .. } if status.as_u16() == 404)
        && failure.message.as_deref() == Some("Route not found")
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/missing_settings_route_is_distinct_from_a_missing_intent.rs"));

async fn read_provider_usage(client: &FactoryClient) -> Result<Vec<factory_protocol::provider_usage::ProviderUsage>,Failure> {
    let response=client.management_request_detailed("GET","/v1/models/usage",&Value::Null).await
        .map_err(|error| {
            if matches!(&error.error,ClientError::Http {status,..} if status.as_u16()==404) {
                local_failure(crate::tr!("Diese Factory unterstützt die Kontingentabfrage noch nicht."))
            } else {Failure::from(error)}
        })?;
    serde_json::from_value(response)
        .map_err(|_|local_failure(crate::tr!("Die Factory hat ungültige Kontingentdaten geliefert.")))
}

#[cfg(test)]
#[path = "../tests/unit/backend/provider_usage_tests.rs"]
mod provider_usage_tests;

async fn perform_request(
    client: &FactoryClient,
    method: &str,
    path: &str,
    body: &Value,
) -> Result<Value, Failure> {
    if matches!(
        method,
        "LOCAL_SSH_READ" | "LOCAL_SSH_SAVE" | "RUNNER_HELPER"
    ) {
        crate::operations::execute(method, path, body).await
    } else {
        let result = client
            .management_request_detailed(method, path, body)
            .await;
        if result.as_ref().is_err_and(|error| missing_intent_settings_route(method, path, error)) {
            // Older factories can still serve the prompt and runner assignment.
            return Ok(Value::Null);
        }
        let result = result
            .map_err(|error| {
                if path.starts_with("/v1/model-settings/accesses/") && path.contains("/oauth") {
                    let message = error.message.unwrap_or_else(|| crate::tr!("Die Anfrage zur ChatGPT-Anmeldung konnte nicht abgeschlossen werden.").into());
                    let mut failure = Failure::from(error.error);
                    failure.message = message;
                    return failure;
                }
                let missing=matches!(&error.error,ClientError::Http {status,..} if status.as_u16()==404);
                let mut failure=Failure::from(error);
                if missing && path.starts_with("/v1/tasks/") && path.ends_with("/edit") {
                    failure.message=crate::tr!("Bearbeitungsreservierung nicht verfügbar. Aktuellen Serverstand prüfen; bei einem älteren Server factoryd aktualisieren und neu starten (Schema 33). Ohne bestätigte Reservierung wird die Aufgabe nicht zum Bearbeiten geöffnet.").into();
                }
                failure
            });
        if oauth_completion_path(method, path) && !result.as_ref().is_ok_and(|v| v["connected"] == true || v["cancelled"] == true) {
            // A non-success response can have raced a completion that the
            // Factory already started. All further requests are reads.
            oauth_completion_status(client, path, body).await
        } else { result }
    }
}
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

fn clipboard_attachment(name: &str, bytes: &[u8]) -> Result<InputAttachment, String> {
    let image = PromptImage::from_bytes(name.into(), bytes).map_err(str::to_string)?;
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .and_then(|reader| reader.into_dimensions().map_err(std::io::Error::other))
        .map_err(|_| crate::tr!("Das Bild in der Zwischenablage konnte nicht gelesen werden.").to_owned())?;
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(crate::tr!("Bildgröße ungültig (maximal 8192 × 8192).").into());
    }
    Ok(InputAttachment::Image(image))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/clipboard_attachment_keeps_the_screenshot_bytes.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/backend/support/full_preview_respects_the_renderer_texture_limit.rs"));

fn load_attachment(path: &std::path::Path) -> Result<InputAttachment, String> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(crate::tr!("Ungültiger Dateiname"))?
        .to_string();
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(&mut file, (TASK_FILE_BYTES + 1) as u64),
        &mut bytes,
    )
    .map_err(|e| e.to_string())?;
    if let Ok(image) = PromptImage::from_bytes(name.clone(), &bytes) {
        Ok(InputAttachment::Image(image))
    } else {
        PromptFile::from_bytes(name, &bytes)
            .map(InputAttachment::File)
            .map_err(str::to_string)
    }
}
