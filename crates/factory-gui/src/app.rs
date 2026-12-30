use crate::{
    backend::{ArchiveRead, Backend, Event, Failure, InputAttachment},
    design,
    diagnostics::Severity,
    dialogs::{Dialog, ImagePreview},
    model::*,
    persistence::{PendingWrite, Settings},
};
use egui::{self, Color32, RichText};
use factory_core::*;
use factory_protocol::*;
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::{Duration, Instant},
};

pub const BLUE: Color32 = Color32::from_rgb(54, 139, 231);
pub const GREEN: Color32 = Color32::from_rgb(93, 203, 137);
pub const PURPLE: Color32 = Color32::from_rgb(180, 143, 235);
/// Factory provenance, distinct from purple user interaction.
pub const PETROL: Color32 = Color32::from_rgb(65, 173, 181);
pub const RED: Color32 = Color32::from_rgb(248, 116, 107);
pub const MUTED: Color32 = Color32::from_rgb(173, 180, 192);
pub(crate) const WINDOW_TITLE: &str = "YoloForge";

#[cfg(test)]
#[path = "../tests/unit/app/indexed_context_tests.rs"]
mod indexed_context_tests;
#[cfg(test)]
#[path = "../tests/unit/app/intent_loading_tests.rs"]
mod intent_loading_tests;
#[cfg(test)]
#[path = "../tests/unit/app/image_render_stability.rs"]
mod image_render_stability;

fn session_prompt_target(request: &PendingWrite) -> Option<(CommandId, bool)> {
    if request.method != "POST" { return None; }
    let (path, direct) = if let Some(path) = request.path.strip_prefix("/v1/commands/") {
        (path, false)
    } else {
        (request.path.strip_prefix("/v1/directs/")?, true)
    };
    let (id, action) = path.split_once('/')?;
    if !(if direct {matches!(action,"prompt"|"idle/prompt")}
        else {matches!(action,"prompt"|"queued-prompt"|"manual-prompt"|"idle/manual-prompt")}) {
        return None;
    }
    Some((id.parse().ok()?, direct))
}

fn completed_prompt_target(request: &PendingWrite) -> Option<(TicketId, bool)> {
    let (id, action) = request.path.strip_prefix("/v1/tasks/")?.split_once('/')?;
    let implementation = match action { "implementation-prompt" => true, "discussion-prompt" => false, _ => return None };
    Some((id.parse().ok()?, implementation))
}

fn prompt_targets_root(request: &PendingWrite, tab: &SessionTab, root: CommandId) -> bool {
    session_prompt_target(request).is_some_and(|(target, direct)| {
        if direct { tab.direct_id == Some(target) } else { root == target }
    }) || completed_prompt_target(request).is_some_and(|(id, _)| tab.intent == Some(id))
        || request.method=="POST" && tab.intent.is_some_and(|id|request.path==format!("/v1/tasks/{id}/inputs"))
}
pub const AMBER: Color32 = Color32::from_rgb(244, 190, 84);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToastKind { Info, Success, Warning, Action, Error }

impl ToastKind {
    fn severity(self) -> Severity {
        match self {
            Self::Info | Self::Success => Severity::Info,
            Self::Warning | Self::Action => Severity::Warn,
            Self::Error => Severity::Error,
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Info => BLUE,
            Self::Success => GREEN,
            Self::Warning => AMBER,
            Self::Action => PURPLE,
            Self::Error => RED,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Toast(pub String, pub Instant, pub ToastKind, pub Option<(Option<ProjectLogo>, String)>, RequestId);

impl Toast {
    fn new(message: String, kind: ToastKind, logo: Option<(Option<ProjectLogo>, String)>) -> Self {
        Self(message, Instant::now(), kind, logo, RequestId::new())
    }
}

pub struct SessionTab {
    pub(crate) merger: bool,
    pub(crate) merger_draft: String,
    pub(crate) merger_prompt_request: Option<u64>,
    pub(crate) merger_sent_prompt: Option<String>,
    pub(crate) merger_poll: Instant,
    pub(crate) merger_reading: bool,
    pub(crate) merger_read_error: Option<String>,
    pub(crate) merger_blocker: Option<String>,
    pub(crate) merger_preparing: bool,
    pub(crate) merger_git: Vec<std::sync::Arc<factory_protocol::project_sync::MergerGitOperation>>,
    pub(crate) merger_events: Vec<std::sync::Arc<factory_protocol::project_sync::MergerIntegrationEvent>>,
    pub(crate) merger_handoffs: Vec<factory_protocol::project_checks::Handoff>,
    pub(crate) merger_validations: Vec<std::sync::Arc<factory_protocol::project_checks::Run>>,
    pub(crate) merger_integration: Option<factory_protocol::project_sync::MergerIntegrationProgress>,
    pub(crate) merger_tasks: Vec<factory_protocol::project_sync::MergerTask>,
    pub(crate) merger_git_before: Option<u64>,
    pub(crate) merger_tasks_before: Option<u64>,
    pub(crate) merger_tasks_next: Option<u64>,
    pub(crate) merger_cleared_through_ms: Option<u64>,
    pub(crate) merger_git_next: Option<u64>,
    pub intent: Option<TicketId>,
    pub(crate) phase_log: Option<&'static str>,
    // A settled None inside the load means this Factory lacks the Settings route.
    pub(crate) intent_settings: crate::model_settings::Load<Option<factory_protocol::IntentSettings>>,
    pub(crate) intent_history: crate::intent_history_view::State,
    pub(crate) sidebar_visible: bool,
    pub awaiting_session: bool,
    pub(crate) intent_context_placeholder: bool,
    pub(crate) implementation_after: Option<Revision>,
    pub(crate) discussion_after: Option<Revision>,
    pub(crate) phase_commands: BTreeMap<CommandId,RunnerCommand>,
    pub direct_id: Option<CommandId>,
    pub direct_options: crate::directs::Options,
    pub(crate) scroll_to_end: bool,
    pub selected_execution: Option<CommandId>,
    pub initialized: BTreeSet<CommandId>,
    pub message_positions: BTreeMap<String, u64>,
    pub position_observed_at: BTreeMap<String,u64>,
    pub root: CommandId,
    pub project: ProjectId,
    pub title: String,
    intent_caption: Option<String>,
    pub archives: BTreeMap<CommandId, Vec<std::sync::Arc<ArchivedMessage>>>,
    archive_indices: BTreeMap<CommandId, archive_stream::ArchiveIndex>,
    pub(crate) execution_details: BTreeMap<CommandId, RunnerCommand>,
    pub(crate) question_details: BTreeMap<QuestionId, Question>,
    pub(crate) question_details_failed: bool,
    pub(crate) question_details_loading: BTreeSet<QuestionId>,
    execution_details_loading: BTreeSet<CommandId>,
    pub cursors: BTreeMap<CommandId, u64>,
    pub(crate) older_cursors: BTreeMap<CommandId, u64>,
    older_requested: bool,
    pub(crate) history_prepended: bool,
    pub statuses: BTreeMap<CommandId, ArchiveStatus>,
    pub loading: BTreeMap<CommandId, (u64, ArchiveRead)>,
    pub(crate) archive_errors: BTreeMap<CommandId, String>,
    pub follow: bool,
    pub show_versions: bool,
    pub(crate) archive_refresh: BTreeSet<CommandId>,
    pub(crate) archive_retry: Option<Instant>,
}

// The project Integrator can reuse a session across Intents. Ownership
// comes from the Intent's runs, not from a shared OpenCode session root.

pub struct App {
    /// Native project selection is a request to the window manager, not navigation.
    pub(crate) project_window_request: Option<ProjectId>,
    pub(crate) native_project_windows: bool,
    pub(crate) statistics: crate::statistics::State,
    pub(crate) agents: crate::project_agents::View,
    pub(crate) releases: crate::releases::State,
    pub session_prompts: BTreeMap<CommandId, Box<crate::dialogs::TaskDialog>>,
    pub(crate) last_chat: Option<(String, directs::Direct, bool)>,
    pub(crate) chat_creation: Option<(u64, usize, Page)>,
    pub(crate) session_attachment_target: Option<(CommandId, RequestId)>,
    pub(crate) question_attachment_target: Option<(CommandId, QuestionId)>,
    pub(crate) queued_session_prompts: BTreeMap<(CommandId, u64), (Option<TicketId>, Option<CommandId>, crate::conversation::SubmittedPrompt)>,
    reported_session_failures: BTreeSet<CommandId>,
    pub confirmed_session_prompts: BTreeMap<RequestId, Ticket>,
    pub local_runners: Vec<crate::local_runners::LocalRunner>,
    pub(crate) local_startup: Option<crate::local_startup::Progress>,
    pub(crate) sync_details: crate::project_sync_view::Details,
    pub(crate) sync_status: crate::project_sync_view::StatusRead,
    pub(crate) ai_providers: crate::ai_providers::State,
    pub(crate) tab_activity: crate::tab_activity::Read,
    pub(crate) local_copy_status: BTreeMap<ProjectId, factory_protocol::project_sync::TargetReport>,
    local_copy_error_toasts: BTreeMap<ProjectId, RequestId>,
    pub(crate) header_presence: Option<crate::connection_info::HeaderPresence>,
    pub(crate) local_copy_picker: Option<(String, ProjectId)>,
    local_copy_generation: u64,
    pub local_runners_busy: bool,
    pub(crate) restarting_runner: Option<RunnerId>,
    pub(crate) restoring_local_runners: bool,
    pub action_errors: Vec<(u64, String)>,
    pub(crate) restore_local_runners_at: Option<Instant>,
    pub factory_flow: crate::overview::FlowState,
    pub markdown_cache: egui_commonmark::CommonMarkCache,
    pub task_payloads: BTreeMap<TicketId, std::sync::Arc<Ticket>>,
    pub(crate) intent_archive: crate::intent_archive::Archive,
    pub(crate) intent_archive_refs: BTreeSet<TicketId>,
    pub(crate) kept_active_intents: BTreeMap<TicketId, Revision>,
    pub(crate) desktop_view_error: Option<(factory_protocol::desktop_reads::ViewQuery, String)>,
    pub(crate) desktop_window: Option<(factory_protocol::desktop_reads::ViewQuery, Option<factory_protocol::desktop_reads::PageCursor>,
        Option<u64>, Vec<factory_protocol::desktop_reads::IntentCounts>, Option<factory_protocol::desktop_reads::PageCursor>)>,
    pub(crate) desktop_attachments: BTreeMap<TicketId,usize>,
    pub(crate) navigation_counts: Option<desktop_reads::NavigationCounts>,
    pub(crate) project_picker: std::collections::BTreeMap<ProjectId, desktop_reads::ProjectPickerEntry>,
    pub(crate) activity_counts: Option<desktop_reads::ActivityCounts>,
    pub(crate) direct_counts: Option<desktop_reads::ActivityCounts>,
    pub(crate) desktop_cached_pages: usize,
    pub(crate) desktop_pages: Vec<crate::scroll_window::PageView>,
    pub(crate) indexed_contexts: BTreeSet<TicketId>,
    pub(crate) offline_restart_revisions: BTreeMap<TicketId, Revision>,
    pub(crate) intent_context_next: BTreeMap<TicketId,u64>,
    pub(crate) intent_context_pending: BTreeSet<TicketId>,
    pub(crate) intent_integrations: BTreeMap<TicketId, std::sync::Arc<desktop_reads::IntentIntegration>>,
    pub(crate) intent_integration_pending: BTreeSet<TicketId>,
    pub(crate) intent_review_outcomes: BTreeMap<TicketId, BTreeMap<CommandId, desktop_reads::ReviewOutcome>>,
    intent_phase_poll: BTreeMap<TicketId,(Revision,Instant)>,
    pub(crate) intent_context_errors: BTreeMap<TicketId,String>,
    pub(crate) session_context_next: BTreeMap<CommandId,u64>,
    pub(crate) session_context_loading: BTreeSet<CommandId>,
    pub(crate) session_context_errors: BTreeMap<CommandId, String>,
    pub(crate) session_context_loaded: BTreeSet<CommandId>,
    pub(crate) session_workspaces: BTreeMap<CommandId,String>,
    pub(crate) opening_archived_intent: Option<(u64, TicketId, ProjectId, IntentOrigin)>,
    pub task_loading: BTreeMap<TicketId, u64>,
    pub task_errors: BTreeMap<TicketId, (Revision, String)>,
    lists: BTreeMap<String, CachedList>,
    view_states: BTreeMap<(Option<ProjectId>, Page), ViewState>,
    pub backend: Backend,
    pub settings: Settings,
    pub server: String,
    pending_credential: Option<ConnectionCredential>,
    pub(crate) server_peer: Option<std::net::IpAddr>,
    pub(crate) internet_tunnel_endpoint: Option<String>,
    pub snapshot: Option<std::sync::Arc<Snapshot>>,
    pub online: bool,
    pub(crate) connecting: bool,
    pub access: Option<AccessView>,
    pub updated: Option<Instant>,
    pub error: Option<String>,
    pub instances: Vec<OpenCodeInstance>,
    pub clients: Vec<ClientPresence>,
    pub client_error: Option<String>,
    pub instance_error: Option<String>,
    pub notifications: Vec<Notification>,
    pub(crate) unread_notifications: Vec<Notification>,
    pub(crate) unread_notifications_before: Option<u64>,
    pub(crate) unread_notifications_loading: bool,
    pub(crate) show_unread_notifications: bool,
    pub notification_error: Option<String>,
    pub unread: u64,
    pub notification_before: Option<u64>,
    pub notifications_initialized: bool,
    pub latest_notification: u64,
    pub events: crate::log_view::Events,
    pub event_cursor: u64,
    confirmed_intent_deletions: BTreeSet<TicketId>,
    pub events_loading: bool,
    pub event_before: Option<u64>,
    pub next_events_poll: Instant,
    pub tabs: Vec<SessionTab>,
    pub active_tab: usize,
    pub dialog: Option<Dialog>,
    pending_chat_archive_questions: Vec<(String, CommandId)>,
    pub(crate) image_preview: Option<ImagePreview>,
    pub factory_settings: Option<crate::project_settings::ProjectSettings>,
    pub models: crate::model_settings::Models,
    pub skill_settings: BTreeMap<ProjectId, crate::skill_settings::Pane>,
    pub factory_skills: crate::factory_skills::Catalog,
    pub mcp_settings: crate::mcp_settings::Settings,
    pub detail: Option<TicketId>,
    pub query: String,
    pub task_filter: usize,
    pub sessions_closed: bool,
    pub(crate) log_source: Option<crate::views::LogSource>,
    pub(crate) log_severity: crate::diagnostics::Severity,
    pub(crate) log_export_options: Option<bool>,
    pub(crate) log_view: crate::log_view::View,
    pub(crate) gui_log: VecDeque<(u64, Severity, String)>,
    pub(crate) runner_log: VecDeque<(u64, RunnerId, crate::diagnostics::Severity, String)>,
    pub(crate) runner_process_logs: crate::runner_logs::Monitor,
    pub responses: BTreeMap<u64, Result<Value, Failure>>,
    pub(crate) subagents: crate::views::SubagentView,
    pub in_flight: BTreeSet<u64>,
    delivery_actions: BTreeMap<RequestId, delivery_feedback::Action>,
    discussion_implementation_requests: BTreeMap<u64, CommandId>,
    delivery_retry_after: BTreeMap<u64, Instant>,
    pub(crate) notices: Vec<Toast>,
    pub next_request: u64,
    pub settings_dirty: bool,
    pub language_save: Option<(crate::i18n::Language, std::sync::mpsc::Receiver<anyhow::Result<()>>)>,
    pub next_save: Instant,
    next_tick: Option<Instant>,
    pub previews: hashlink::LruCache<String, Option<Result<egui::TextureHandle, String>>>,
    pub(crate) preview_dimensions: hashlink::LruCache<String, Option<egui::Vec2>>,
    pub started: Instant,
    pub screenshot: Option<std::path::PathBuf>,
    pub screenshot_requested: bool,
    pub exit_after_ms: Option<u64>,
}
#[derive(Clone, Default)]
struct ViewState {
    query: String,
    filter: usize,
    sessions_closed: bool,
    detail: Option<TicketId>,
}
enum ConnectionCredential {
    Existing(std::path::PathBuf),
    New(String),
}
pub struct CachedList {
    pub list: egui_virtual_list::VirtualList,
    version: u64,
}
impl App {

    pub(crate) fn receive(&mut self) {
        self.backend.begin_receive();
        for index in 0..128 {
            let Ok(envelope) = self.backend.rx.try_recv() else {
                break;
            };
            if index == 127 { self.backend.continue_receive(); }
            if envelope.generation != self.backend.generation && envelope.generation != u64::MAX {
                continue;
            }
            let raw_event=match envelope.event {
                Event::NotificationRead(epoch,event) if epoch==self.backend.notification_epoch()=>*event,
                Event::NotificationRead(_,_)=>continue,
                event=>event,
            };
            let event=match raw_event {
                Event::DesktopView(query,view,pages)=>{
                    if !self.backend.desktop_query_is_current(&query) {continue;}
                    self.backend.desktop_loaded();
                    self.desktop_view_error = None;
                    self.desktop_cached_pages=pages.len();
                    self.desktop_pages=pages;
                    if let Some(id) = query.intent {
                        if let Some(row) = view.rows.iter().find(|row| row.id == id) {
                            self.observe_archive_membership(row);
                        }
                        self.offline_restart_revisions.remove(&id);
                        if let Some(row) = view.rows.iter().find(|row| row.id == id && view.runner_offline) {
                            self.offline_restart_revisions.insert(id, row.revision);
                        }
                    }
                    self.desktop_window=Some((query,view.next,view.next_sequence,view.counts,view.previous));
                    self.desktop_attachments=view.rows.iter().map(|r|(r.id,r.attachment_count)).collect();
                    self.navigation_counts=view.navigation;
                    self.project_picker=view.project_picker;
                    self.activity_counts=view.activity_counts;
                    self.direct_counts=view.direct_counts;
                    Event::Snapshot(Ok(view.snapshot))
                }
                Event::SnapshotAuthRejected(error) => {
                    if let Some(progress) = self.local_startup.as_mut().filter(|progress|
                        progress.current == crate::local_startup::Step::Connection && progress.connected_at.is_none()) {
                        progress.fail(error.clone());
                    }
                    self.pending_credential = None;
                    self.backend.disconnect();
                    if self.dialog.is_none() {
                        self.dialog = Some(Dialog::connection(self.server.clone()));
                    }
                    if (self.online || self.error.is_none()) && self.settings.pending.iter().any(|r| r.server == self.server) {
                        self.notice_error(crate::tr!("Die Anfrage bleibt gespeichert. Melde dich erneut bei derselben Factory an."));
                    }
                    Event::Snapshot(Err(error))
                }
                event=>event,
            };
            match event {
                Event::DesktopView(..) | Event::SnapshotAuthRejected(_) => continue, // normalized above
                Event::SnapshotPeer(peer) => self.server_peer = peer,
                Event::Snapshot(Ok(s)) => self.receive_snapshot(s),
                Event::Snapshot(Err(e)) => {
                    self.header_presence = None;
                    if self.online {
                        self.intent_archive.invalidate();
                        self.opening_archived_intent = None;
                        self.backend.cancel_intent_archive_read();
                    }
                    self.server_peer = None;
                    // A slow first snapshot must not stop automatic reconnects
                    // or discard credentials awaiting successful confirmation.
                    // Rejected credentials are handled by SnapshotAuthRejected.
                    self.connection_lost(e);
                }
                Event::Presence(presence) => {
                    self.factory_connected();
                    crate::local_runners::reconcile(&mut self.local_runners,&self.server,&presence.runners);
                    crate::tab_activity::presence_changed(self,&presence.runners);
                    if let Some(snapshot) = &mut self.snapshot {
                        let snapshot = std::sync::Arc::make_mut(snapshot);
                        snapshot.server_resources = presence.server_resources;
                        snapshot.runners.clone_from(&presence.runners);
                    }
                    self.header_presence = Some(crate::connection_info::HeaderPresence {
                        connected_desktops: presence.connected_desktops,
                        runners: presence.runners,
                        projects: presence.project_sync,
                        activity: presence.runner_activity,
                        work: presence.runner_work,
                    });
                    self.instances = presence.instances;
                    self.clients = presence.clients;
                    self.instance_error = None;
                    self.client_error = None;
                }
                Event::PresenceFailure(error) => {
                    self.header_presence = None;
                    self.connection_lost(error);
                }
                Event::DesktopViewFailed(query, failure) => {
                    if !self.backend.desktop_query_is_current(&query) { continue; }
                    self.backend.desktop_loaded();
                    if let Some(id) = crate::backend::missing_chat(&query, &failure) {
                        self.desktop_view_error = None;
                        if self.forget_direct(id) {
                            self.notice(crate::tr!("Dieser Chat ist nicht mehr verfügbar."));
                        }
                        continue;
                    }
                    let error = crate::backend::snapshot_error(&failure);
                    if self.desktop_view_error.as_ref().is_none_or(|(q, e)| q != &query || e != &error) {
                        self.notice_error(error.clone());
                    }
                    self.desktop_view_error = Some((query, error));
                }
                Event::Instances(result) => match result {
                    Ok(v) => {
                        self.instances = v;
                        self.instance_error = None;
                    }
                    Err(e) => {
                        self.instances.clear();
                        self.instance_error = Some(e);
                    }
                },
                Event::Clients(result) => match result {
                    Ok(clients) => {
                        self.clients = clients;
                        self.client_error = None;
                    }
                    Err(error) => {
                        self.client_error = Some(error);
                        self.clients.clear();
                    }
                },
                Event::UnreadNotifications(result, append) => {
                    self.unread_notifications_loading = false;
                    match result {
                        Ok(page) => {
                            self.unread = page.unread;
                            if !append { self.unread_notifications.clear(); }
                            for notification in page.entries {
                                if !self.unread_notifications.iter().any(|n| n.id == notification.id) {
                                    self.unread_notifications.push(notification);
                                }
                            }
                            self.unread_notifications.truncate(500);
                            self.unread_notifications_before = page.next_before;
                        }
                        Err(error) => {
                            self.record_gui_log(Severity::Error, error);
                            self.notice_error(crate::tr!("Benachrichtigungen konnten nicht geladen werden."));
                        }
                    }
                }
                Event::Notifications(result, append) => self.receive_notifications(result, append),
                Event::Events(result) => {
                    self.events_loading = false;
                    match result {
                        Ok(p) => {
                            self.event_cursor = p.next_cursor;
                            for event in p.events {
                                self.events.push(event);
                            }
                        }
                        Err(e) => self.notice_error(e),
                    }
                }
                Event::Request(id, result) => self.receive_request(id, result),
                Event::OverviewArchive(root, request, result) => {
                    crate::overview::receive_activity(self, root, request, result);
                }
                Event::SessionQuestions(root,ids,result) => self.receive_session_questions(root, ids, result),
                Event::Archive(id, request, mode, result) => self.receive_archive(id, request, mode, result),
                Event::QuestionImage(server, question, result) if server == self.server => {
                    let pending = self.settings.pending.iter().any(|r| r.server == server
                        && r.path == format!("/v1/questions/{question}/answer"));
                    if !pending && self.snapshot.as_ref().is_some_and(|s| s.questions.iter()
                        .any(|q| q.id == question && crate::model::needs_answer(q))) {
                        match result {
                            Ok(image) => if let Some(draft) = self.settings.question_drafts.iter_mut()
                                .find(|draft| draft.server == server && draft.question == question) {
                                draft.images.push(image);
                                if let Err(error) = validate_images(&draft.images) {
                                    draft.images.pop();
                                    self.notice_error(error);
                                } else { self.settings_dirty = true; }
                            },
                            Err(error) => self.notice_error(error),
                        }
                    }
                }
                Event::QuestionImage(..) => {},
                Event::AttachmentPreparing(target, import, name) => {
                    if let Some(task) = self.attachment_task(target) { task.preparing_attachments.insert(import, name); }
                },
                Event::AttachmentPrepared(target, import, result) => {
                    if let Some(task) = self.attachment_task(target) { task.preparing_attachments.remove(&import); }
                    self.receive_attachment(target, result);
                },
                Event::Attachment(target, result) => self.receive_attachment(target, result),
                Event::ProjectSyncStatus(project, request, view) => {
                    crate::project_sync_view::receive_status(self, project, request, view);
                }
                Event::Statistics(target,request,result) => crate::statistics::receive(self,target,request,result),
                Event::StatisticsChanged(id) => crate::statistics::changed(self,&id),
                Event::SessionDataChanged(event) => {
                    self.mcp_settings.changed(event.as_ref());
                    self.archive_event(event.as_ref());
                    crate::intent_history_view::changed(self,event.as_ref());
                    crate::tab_activity::changed(self,event.as_ref());
                    crate::views::subagents_changed(self,event.as_ref());
                },
                Event::ReleaseChanged(event) => crate::releases::changed(self, &event),
                Event::ModelSettingsChanged(kind,id) => crate::model_settings::changed(self,&kind,&id),
                Event::GlobalModels(boot, data) => crate::model_settings::receive_global(self,boot,*data),
                Event::ProviderUsage(request, rows) => crate::ai_providers::receive(self,request,rows),
                Event::TabStatus(request, statuses) => {
                    crate::tab_activity::receive(self, request, statuses);
                }
                Event::IntegrationPage(project, revision, result) => {
                    crate::project_sync_view::receive_integrations(self, project, revision, result);
                }
                Event::LocalCopyFolder(project, path) => {
                    if self.local_copy_picker.as_ref().is_some_and(|(_, id)| *id == project) {
                        if let (Some((server, _)), Some(path)) = (self.local_copy_picker.take(), path) {
                            self.settings.local_copies.retain(|c| c.server != server || c.project != project);
                            self.settings.local_copies.push(crate::persistence::LocalCopy { import_existing: false, server: server.clone(), project, path });
                            self.backend.persist(self.settings.clone());
                            if self.server == server {
                                if self.local_copy_status.get(&project).is_some_and(|report|
                                    !self.settings.local_copies.iter().any(|copy| copy.project == project
                                        && copy.server == server && copy.path == report.path)) {
                                    self.local_copy_status.remove(&project);
                                }
                                self.clear_local_copy_error(project);
                                self.sync_details.refresh = true;
                                self.project_notice(ToastKind::Success, Some(project), crate::tr!("Lokaler Ordner zugeordnet."));
                            }
                        }
                    }
                }
                Event::Merger(project,result)=>crate::project_merger_view::receive(self,project,result),
                Event::MergerTask(project,id,intent,result)=>crate::project_merger_view::receive_task(self,project,id,intent,result),
                Event::LocalTargets(project, request, result) => {
                    crate::project_sync_view::receive_targets(self, project, request, result);
                }
                Event::LocalTarget(project,report)=>{
                    let failed=report.phase==factory_protocol::project_sync::TargetPhase::Unavailable;
                    let changed=self.local_copy_status.get(&project).is_none_or(|old|old.phase!=report.phase);
                    self.local_copy_status.insert(project,report);
                    if failed && changed && !self.local_copy_error_toasts.contains_key(&project) {
                        let id = self.push_toast(ToastKind::Error, self.toast_logo(Some(project)),
                            crate::tr!("Lokale Kopie konnte nicht synchronisiert werden. Pfad, Dateirechte und Git-Zustand prüfen.").into());
                        self.local_copy_error_toasts.insert(project, id);
                    } else if self.local_copy_status.get(&project).is_some_and(|report|
                        report.phase == factory_protocol::project_sync::TargetPhase::Current) {
                        self.clear_local_copy_error(project);
                    }
                }
                Event::LocalSyncFailure(project,error)=>{
                    self.clear_local_copy_error(project);
                    let id=self.push_toast(ToastKind::Error,self.toast_logo(Some(project)),error.clone());
                    self.local_copy_error_toasts.insert(project,id);
                    let error=format!("Local checkout {project}: {error}");
                    if self.action_errors.last().is_none_or(|(_,old)|old!=&error) {
                        self.action_errors.push((crate::overview::now_ms(),error));
                        if self.action_errors.len()>50 {self.action_errors.remove(0);}
                    }
                }
                Event::TaskHistory(dialog, before, result) => {
                    if let Some(Dialog::Task(task) | Dialog::IntentHistory { task, .. }) = &mut self.dialog {
                        if task.id == dialog {
                            task.receive_history(before, result);
                        }
                    }
                }
                Event::TaskPayload(id, revision, request, result) => self.receive_task_payload(id, revision, request, result),
                Event::IntentContext(id,result) => self.receive_intent_context(id, result),
                Event::IntentDocument(id,result) => match result {
                    Ok(document)=>{
                        let document=*document;
                        self.receive_intent_context(id,Ok(document.context.clone()));
                        crate::intent_history_view::receive_document(self,id,document);
                    }
                    Err(error)=>self.receive_intent_context(id,Err(error)),
                },
                Event::IntentPhaseRefresh(id,result) => self.receive_intent_phase_refresh(id, result),
                Event::NotificationRead(_,_) => continue,
                Event::SessionExecution(root, id, result) => self.receive_session_execution(root, id, result),
                Event::SessionContext(root,before,result) => self.receive_session_context(root, before, result),
                Event::IntentArchivePage(request, result) => {
                    if let Some(error) = self.intent_archive.receive(request, result, &self.confirmed_intent_deletions) {
                         self.record_gui_log(Severity::Error, format!("Intent archive: {error}"));
                        self.notice_error(crate::tr!("Intent-Archiv konnte nicht geladen werden."));
                    }
                }
                Event::OpenArchivedIntent(request, result) => {
                    let Some((_, id, project, origin)) = self.opening_archived_intent.filter(|open| open.0 == request) else { continue; };
                    self.opening_archived_intent = None;
                    if self.confirmed_intent_deletions.contains(&id) { continue; }
                    match result {
                        Ok(ticket) if ticket.id == id && ticket.project_id == project => {
                            self.remember_task_payload(ticket);
                            if origin.active(self, project) {
                                self.view_intent(id);
                            }
                        }
                        result => {
                             if let Err(error) = result { self.record_gui_log(Severity::Error, format!("Archived intent {id}: {error}")); }
                            self.notice_error(crate::tr!("Archivierter Intent konnte nicht geöffnet werden."));
                        }
                    }
                }
                Event::Preview(key, result, elapsed) => {
                    crate::render_profile::worker_timing("image.decode_worker", elapsed);
                    self.receive_preview(key, result);
                }
                Event::Saved(result) => match result {
                    Ok(v) => self.notice_success(crate::tr!("Gespeichert: {v}", v = v)),
                    Err(e) => self.notice_error(e),
                },
                Event::LocalRunners(report) => self.receive_local_runners(report),
                Event::RunnerStartupError(id,attempt,message)=>{
                    if let Some(crate::local_runners::Startup::Waiting {since,error,..})=self.local_runners
                        .iter_mut().find(|r|r.id==id).and_then(|r|r.startup.as_mut()) {
                        if *since==attempt {*error=Some(message);}
                    }
                }
                Event::LocalProgress(step) => {
                    if let Some(progress) = &mut self.local_startup { progress.advance(step); }
                },
                Event::Local(result) => self.receive_local(result),
                Event::Access(result) => {
                    self.access = result.ok();
                }
                Event::History(result) => {
                    self.events_loading = false;
                    match result {
                        Ok(p) => {
                            self.events.initialized = true;
                            self.event_before = p.next_before;
                            for event in p.events {
                                self.event_cursor = self.event_cursor.max(event.sequence);
                                self.events.push(event);
                            }
                        }
                        Err(e) => self.notice_error(e),
                    }
                }
            }
        }
        if !cfg!(test) && self.take_due_local_runner_restore(Instant::now()) {
            self.manage_local_runners(crate::local_runners::Action::Restore);
        }
        crate::project_settings::advance_background(self);
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/app/support/impl_App.rs"));


#[cfg(test)]
#[path = "../tests/unit/app/toast_tests.rs"]
mod toast_tests;

#[cfg(test)]
#[path = "../tests/unit/app/remembered_connection_tests.rs"]
mod remembered_connection_tests;

#[path = "app/session_tabs.rs"]
mod session_tabs;
#[path = "app/connection.rs"]
mod connection;
#[path = "app/navigation.rs"]
mod navigation;
mod workspace;
#[path = "app/writes.rs"]
mod writes;
mod delivery_feedback;
#[path = "app/notices.rs"]
mod notices;
#[path = "app/intents.rs"]
mod intents;
pub(crate) use intents::IntentOrigin;
#[path = "app/content.rs"]
mod content;
#[path = "app/archive_poll.rs"]
mod archive_poll;
mod archive_stream;
#[path = "app/window.rs"]
mod window;
pub(crate) use window::configure_style;
pub use window::badge;
pub use window::status_badge;
pub use window::card;

#[path = "app/intent_events.rs"]
mod intent_events;

#[path = "app/request_receipts.rs"]
mod request_receipts;
mod session_model_receipts;

#[path = "app/resource_events.rs"]
mod resource_events;

#[path = "app/session_events.rs"]
mod session_events;

#[path = "app/snapshots.rs"]
mod snapshots;

#[path = "app/draft_receipts.rs"]
mod draft_receipts;
