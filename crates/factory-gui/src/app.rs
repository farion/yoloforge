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
#[path = "../tests/unit/app/image_render_stability.rs"]
mod image_render_stability;
#[cfg(test)]
#[path = "../tests/unit/app/indexed_context_tests.rs"]
mod indexed_context_tests;
#[cfg(test)]
#[path = "../tests/unit/app/intent_deletion_tests.rs"]
mod intent_deletion_tests;
#[cfg(test)]
#[path = "../tests/unit/app/intent_loading_tests.rs"]
mod intent_loading_tests;

fn session_prompt_target(request: &PendingWrite) -> Option<(CommandId, bool)> {
    if request.method != "POST" {
        return None;
    }
    let (path, direct) = if let Some(path) = request.path.strip_prefix("/v1/commands/") {
        (path, false)
    } else {
        (request.path.strip_prefix("/v1/directs/")?, true)
    };
    let (id, action) = path.split_once('/')?;
    if !(if direct {
        matches!(action, "prompt" | "idle/prompt")
    } else {
        matches!(
            action,
            "prompt" | "queued-prompt" | "manual-prompt" | "idle/manual-prompt"
        )
    }) {
        return None;
    }
    Some((id.parse().ok()?, direct))
}

fn completed_prompt_target(request: &PendingWrite) -> Option<(TicketId, bool)> {
    let (id, action) = request.path.strip_prefix("/v1/tasks/")?.split_once('/')?;
    let implementation = match action {
        "implementation-prompt" => true,
        "discussion-prompt" => false,
        _ => return None,
    };
    Some((id.parse().ok()?, implementation))
}

fn prompt_targets_root(request: &PendingWrite, tab: &SessionTab, root: CommandId) -> bool {
    session_prompt_target(request).is_some_and(|(target, direct)| {
        if direct {
            tab.direct_id == Some(target)
        } else {
            root == target
        }
    }) || completed_prompt_target(request).is_some_and(|(id, _)| tab.intent == Some(id))
        || request.method == "POST"
            && tab
                .intent
                .is_some_and(|id| request.path == format!("/v1/tasks/{id}/inputs"))
}
pub const AMBER: Color32 = Color32::from_rgb(244, 190, 84);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToastKind {
    Info,
    Success,
    Warning,
    Action,
    Error,
}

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
pub(crate) struct Toast(
    pub String,
    pub Instant,
    pub ToastKind,
    pub Option<(Option<ProjectLogo>, String)>,
    RequestId,
    Option<ProjectId>,
);

impl Toast {
    fn new(
        message: String,
        kind: ToastKind,
        logo: Option<(Option<ProjectLogo>, String)>,
        project: Option<ProjectId>,
    ) -> Self {
        Self(
            message,
            Instant::now(),
            kind,
            logo,
            RequestId::new(),
            project,
        )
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
    pub(crate) merger_events:
        Vec<std::sync::Arc<factory_protocol::project_sync::MergerIntegrationEvent>>,
    pub(crate) merger_handoffs: Vec<factory_protocol::project_checks::Handoff>,
    pub(crate) merger_validations: Vec<std::sync::Arc<factory_protocol::project_checks::Run>>,
    pub(crate) merger_integration:
        Option<factory_protocol::project_sync::MergerIntegrationProgress>,
    pub(crate) merger_tasks: Vec<factory_protocol::project_sync::MergerTask>,
    pub(crate) merger_git_before: Option<u64>,
    pub(crate) merger_tasks_before: Option<u64>,
    pub(crate) merger_tasks_next: Option<u64>,
    pub(crate) merger_cleared_through_ms: Option<u64>,
    pub(crate) merger_git_next: Option<u64>,
    pub intent: Option<TicketId>,
    pub(crate) phase_log: Option<&'static str>,
    // A settled None inside the load means this Factory lacks the Settings route.
    pub(crate) intent_settings:
        crate::model_settings::Load<Option<factory_protocol::IntentSettings>>,
    pub(crate) intent_history: crate::intent_history_view::State,
    pub(crate) sidebar_visible: bool,
    pub awaiting_session: bool,
    pub(crate) intent_context_placeholder: bool,
    pub(crate) implementation_after: Option<Revision>,
    pub(crate) discussion_after: Option<Revision>,
    pub(crate) phase_commands: BTreeMap<CommandId, RunnerCommand>,
    pub direct_id: Option<CommandId>,
    pub direct_options: crate::directs::Options,
    pub(crate) scroll_to_end: bool,
    pub selected_execution: Option<CommandId>,
    pub initialized: BTreeSet<CommandId>,
    pub message_positions: BTreeMap<String, u64>,
    pub position_observed_at: BTreeMap<String, u64>,
    pub root: CommandId,
    pub project: ProjectId,
    pub title: String,
    intent_caption: Option<String>,
    pub archives: BTreeMap<CommandId, Vec<std::sync::Arc<ArchivedMessage>>>,
    archive_indices: BTreeMap<CommandId, archive_stream::ArchiveIndex>,
    pub(crate) execution_details: BTreeMap<CommandId, std::sync::Arc<RunnerCommand>>,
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
    pub(crate) queued_session_prompts: BTreeMap<
        (CommandId, u64),
        (
            Option<TicketId>,
            Option<CommandId>,
            crate::conversation::SubmittedPrompt,
        ),
    >,
    reported_session_failures: BTreeSet<CommandId>,
    pub confirmed_session_prompts: BTreeMap<RequestId, Ticket>,
    pub local_runners: Vec<crate::local_runners::LocalRunner>,
    pub(crate) local_startup: Option<crate::local_startup::Progress>,
    pub(crate) sync_details: crate::project_sync_view::Details,
    pub(crate) sync_cli: crate::project_sync_view::cli::State,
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
    pub(crate) desktop_window: Option<(
        factory_protocol::desktop_reads::ViewQuery,
        Option<factory_protocol::desktop_reads::PageCursor>,
        Option<u64>,
        Vec<factory_protocol::desktop_reads::IntentCounts>,
        Option<factory_protocol::desktop_reads::PageCursor>,
    )>,
    pub(crate) desktop_attachments: BTreeMap<TicketId, usize>,
    pub(crate) navigation_counts: Option<desktop_reads::NavigationCounts>,
    pub(crate) project_picker:
        std::collections::BTreeMap<ProjectId, desktop_reads::ProjectPickerEntry>,
    pub(crate) activity_counts: Option<desktop_reads::ActivityCounts>,
    pub(crate) direct_counts: Option<desktop_reads::ActivityCounts>,
    pub(crate) desktop_cached_pages: usize,
    pub(crate) desktop_pages: Vec<crate::scroll_window::PageView>,
    pub(crate) indexed_contexts: BTreeSet<TicketId>,
    pub(crate) offline_restart_revisions: BTreeMap<TicketId, Revision>,
    pub(crate) intent_context_next: BTreeMap<TicketId, u64>,
    pub(crate) intent_context_pending: BTreeSet<TicketId>,
    pub(crate) intent_integrations:
        BTreeMap<TicketId, std::sync::Arc<desktop_reads::IntentIntegration>>,
    pub(crate) intent_integration_pending: BTreeSet<TicketId>,
    pub(crate) intent_review_outcomes:
        BTreeMap<TicketId, BTreeMap<CommandId, desktop_reads::ReviewOutcome>>,
    intent_phase_poll: BTreeMap<TicketId, (Revision, Instant)>,
    pub(crate) intent_context_errors: BTreeMap<TicketId, String>,
    pub(crate) session_context_next: BTreeMap<CommandId, u64>,
    pub(crate) session_context_loading: BTreeSet<CommandId>,
    pub(crate) session_context_errors: BTreeMap<CommandId, String>,
    pub(crate) session_context_loaded: BTreeSet<CommandId>,
    pub(crate) session_workspaces: BTreeMap<CommandId, String>,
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
    pub language_save: Option<(
        crate::i18n::Language,
        std::sync::mpsc::Receiver<anyhow::Result<()>>,
    )>,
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
mod event_dispatch;

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/app/support/impl_App.rs"
));

#[cfg(test)]
#[path = "../tests/unit/app/toast_tests.rs"]
mod toast_tests;

#[cfg(test)]
#[path = "../tests/unit/app/remembered_connection_tests.rs"]
mod remembered_connection_tests;

#[path = "app/connection.rs"]
mod connection;
mod delivery_feedback;
mod intent_origin;
#[path = "app/intents.rs"]
mod intents;
#[path = "app/navigation.rs"]
mod navigation;
#[path = "app/notices.rs"]
mod notices;
#[path = "app/session_tabs.rs"]
mod session_tabs;
mod workspace;
#[path = "app/writes.rs"]
mod writes;
pub(crate) use intent_origin::IntentOrigin;
#[path = "app/archive_poll.rs"]
mod archive_poll;
mod archive_stream;
#[path = "app/content.rs"]
mod content;
#[path = "app/window.rs"]
mod window;
pub use window::badge;
pub use window::card;
pub(crate) use window::configure_style;
pub use window::status_badge;

#[path = "app/intent_events.rs"]
mod intent_events;

#[path = "app/request_receipts.rs"]
mod request_receipts;
mod session_model_receipts;
mod session_prompt_receipts;
mod task_action_receipts;

#[path = "app/resource_events.rs"]
mod resource_events;

#[path = "app/session_events.rs"]
mod session_events;

#[path = "app/snapshots.rs"]
mod snapshots;

#[path = "app/draft_receipts.rs"]
mod draft_receipts;
