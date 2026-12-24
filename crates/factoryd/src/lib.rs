#[macro_use]
mod process_logging;
pub mod database;
pub mod orchestration;
mod sync_work;
mod read_diagnostics;
mod desktop_observations;
#[cfg(test)]
#[path = "../postgres/bundle_target.rs"]
mod bundle_target_tests;
use axum::{
    extract::{rejection::JsonRejection, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post},
    Json, Router,
};
use factory_core::*;
use factory_protocol::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tokio::sync::RwLock;
pub mod push;
pub mod store;
use store::{Store, StoreError};
mod access;
mod archive_routes;
mod statistics_routes;
mod file_preview;
mod checkpoint_routes;
mod compaction_routes;
mod direct_routes;
mod desktop;
mod knowledge_routes;
mod project_knowledge_tool;
mod runner_diagnostics;
mod runner_background;
#[cfg(test)]
mod runner_registry_tests;
mod chat_tools;
mod settings_values;
mod live;
mod mcp_probe;
mod mcp_routes;
pub mod model_gateway;
mod model_routes;
pub mod remote_mcp;
mod review_routes;
mod releases;
mod scheduler_routes;
mod skill_routes;
mod supervisor_routes;
mod termination_routes;
mod input_purge_routes;
mod work_routes;
mod json_encoding;
#[cfg(test)]
mod question_answer_encoding_tests;
mod project_sync_routes;
mod git_tag_routes;
pub mod background;
#[doc(hidden)]
pub mod git_http;
mod main_delivery_routes;
mod snapshot_work;
use access::*;
use live::*;
use work_routes::*;

struct Entry {
    claude_usage: Option<factory_protocol::provider_usage::ProviderUsage>,
    issues: Vec<RunnerIssue>,
    resources: Option<factory_core::resources::ResourceUsage>,
    ip: Option<std::net::IpAddr>,
    ping_ms: Option<u64>,
    input: RegisterRunner,
    registration: RegistrationId,
    seen: Instant,
    /// The instance announced its shutdown; a replacement need not wait for the lease to expire.
    departed: bool,
    unix_ms: u64,
    registered_unix_ms: u64,
    sync_activity: std::sync::Mutex<BTreeMap<(ProjectId, RequestId), (Instant, String)>>,
    checkout_verification: std::sync::Mutex<Option<project_sync_routes::PendingCheckoutVerification>>,
    sync_storage: std::sync::Mutex<Option<project_sync::RunnerStorage>>,
}
const SYNC_ACTIVITY_LEASE: std::time::Duration = std::time::Duration::from_secs(30);

impl Entry {
    fn connection(&self) -> ConnectionState {
        runner_connection(self.departed, self.seen.elapsed())
    }

    fn view(&self, id: RunnerId, overview: Option<&store::project_sync::Overview>) -> RunnerView {
        let connection = self.connection();
        let project_sync = overview.map(|overview| {
            let activity = self.sync_activity.lock().unwrap();
            overview.status(id, self.registered_unix_ms, |project, head|
                connection == ConnectionState::Online && activity.iter().any(|(&(id, _), (seen, oid))|
                    id == project && oid == head && seen.elapsed() < SYNC_ACTIVITY_LEASE))
        });
        RunnerView {
            issues: self.issues.clone(),
            release_running: false,
            resources: self.resources.as_ref().filter(|usage|
                connection == ConnectionState::Online && unix_ms().saturating_sub(usage.captured_unix_ms) < 30_000).cloned(),
            project_sync_status: overview.map(|overview| {
                let activity = self.sync_activity.lock().unwrap();
                overview.projects(id, self.registered_unix_ms, |project, head|
                    connection == ConnectionState::Online && activity.iter().any(|(&(id, _), (seen, oid))|
                        id == project && oid == head && seen.elapsed() < SYNC_ACTIVITY_LEASE))
            }).unwrap_or_default(),
            project_sync,
            ping_ms: self.ping_ms,
            ip: self.ip,
            capabilities: self.input.capabilities.clone(),
            id,
            name: self.input.name.clone(),
            location: self.input.location,
            version: self.input.version.clone(),
            connection,
            last_seen_unix_ms: self.unix_ms,
            opencode: self.input.opencode.clone(),
        }
    }
}
fn runner_connection(departed: bool, age: std::time::Duration) -> ConnectionState {
    if departed { ConnectionState::Unreachable } else { ConnectionState::from_age(age) }
}

#[test]
fn stateless_departed_runner_is_offline_even_with_a_fresh_heartbeat() {
    for age in [std::time::Duration::ZERO, SUSPECT_AFTER, UNREACHABLE_AFTER] {
        assert_eq!(runner_connection(true, age), ConnectionState::Unreachable);
        assert_eq!(runner_connection(false, age), ConnectionState::from_age(age));
    }
}

#[derive(Default)]
struct Registry {
    clients: BTreeMap<String, ClientPresence>,
    instances: BTreeMap<RunnerId, Vec<OpenCodeInstance>>,
    entries: BTreeMap<RunnerId, Entry>,
    revision: Revision,
}
#[derive(Clone)]
struct App {
    registry: Arc<RwLock<Registry>>,
    runner_background: runner_background::Queue,
    runner_catalog_background: runner_background::Queue,
    token_hash: Option<[u8; 32]>,
    boot_id: BootId,
    store: Store,
    stopping: Arc<std::sync::atomic::AtomicBool>,
    mcp_probes: Arc<tokio::sync::Mutex<mcp_probe::Probes>>,
    releases: Arc<tokio::sync::Mutex<releases::Runners>>,
    snapshot_work: snapshot_work::Gate,
    // Admission happens before collecting a large binary body, not after it has
    // already consumed memory while waiting for a database writer.
    bundle_uploads: Arc<tokio::sync::Semaphore>,
    file_previews: Arc<file_preview::Broker>,
    runner_diagnostics: Arc<runner_diagnostics::Broker>,
}

mod work_wakeup;
mod runner_queue;

pub fn router(token: &str, store: Store) -> Router {
    router_with_shutdown(
        token,
        store,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
}
pub fn router_with_shutdown(
    token: &str,
    store: Store,
    stopping: Arc<std::sync::atomic::AtomicBool>,
) -> Router {
    let state = App {
        runner_background: Default::default(),
        runner_catalog_background: Default::default(),
        registry: Arc::default(),
        token_hash: (!token.is_empty()).then(|| Sha256::digest(token.as_bytes()).into()),
        boot_id: BootId::new(),
        store,
        stopping,
        mcp_probes: Default::default(),
        releases: Default::default(),
        snapshot_work: Default::default(),
        bundle_uploads: Arc::new(tokio::sync::Semaphore::new(1)),
        file_previews: Default::default(),
        runner_diagnostics: Default::default(),
    };
    desktop_observations::start(state.clone());
    Router::new()
        .route("/v1/desktop/projects/{id}/intents", get(indexed_intents))
        .route("/v1/desktop/projects/{id}/intent-counts", get(indexed_intent_counts))
        .route("/v1/desktop/intents/{id}/context", get(indexed_intent_context))
        .route("/v1/desktop/view", get(indexed_desktop_view).post(indexed_desktop_view_json))
        .route("/v1/desktop/activity-count", get(activity_count))
        .route("/v1/desktop/projects/{id}/detail", get(indexed_project_detail))
        .route("/v1/desktop/sessions/{id}/context", get(indexed_session_context))
        .route("/v1/desktop/tab-activity", post(tab_activity))
        .route("/v1/desktop/tab-status", post(tab_status))
        .route("/v1/instances", get(desktop::instances))
        .route("/v1/me", get(desktop::me))
        .route("/v1/desktop/snapshot", get(desktop_snapshot))
        .route("/v1/desktop/runners/{id}/work-status", get(desktop::runner_work_status))
        .route("/v1/desktop/runners/{id}", get(desktop::runner_details)
            .put(desktop::rename_runner).delete(desktop::remove_runner))
        .route("/v1/desktop/runners/{id}/enroll", post(desktop::enroll_runner))
        .route("/v1/desktop/projects/{id}/intent-archive", get(desktop::intent_archive))
        .route("/v1/desktop/presence", get(desktop::presence))
        .route("/v1/desktop/clients", get(desktop::clients))
        .route("/v1/desktop/events", get(desktop::desktop_events))
        .route("/v1/desktop/events/stream", get(live::desktop_event_stream))
        .route("/v1/events/{id}", get(desktop::event_payload))
        .route("/v1/tasks/{id}", get(desktop::task_payload).delete(desktop::delete_failed_task))
        .route("/v1/tasks/{id}/settings", get(desktop::intent_settings))
        .route("/v1/tasks/{id}/inactive", axum::routing::delete(desktop::delete_inactive_task))
        .route("/v1/tasks/{id}/intent", axum::routing::delete(desktop::delete_task))
        .route("/v1/tasks/{id}/history", get(desktop::task_history))
        .route("/v1/tasks/{id}/agent-log/{role}", get(desktop::intent_agent_log))
        .route("/v1/projects/{id}/agents", get(desktop::project_agents))
        .route("/v1/projects/{id}/agents/{role}/cleanup", post(desktop::delete_project_agent_sessions))
        .route("/v1/tasks/{id}/models", get(model_routes::task))
        .route(
            "/v1/model-settings",
            get(model_routes::factory).put(model_routes::set_factory),
        )
        .route("/v1/model-settings/setup", get(model_routes::setup))
        .route("/v1/models/usage", get(model_routes::usage))
        .route(
            "/v1/model-settings/accesses/{access}",
            axum::routing::delete(model_gateway::remove_access).put(model_gateway::key_provider::update),
        )
        .route(
            "/v1/model-settings/accesses/{access}/status",
            get(model_gateway::status),
        )
        .route(
            "/v1/model-settings/accesses/{access}/key",
            post(model_gateway::key_provider::connect),
        )
        .route(
            "/v1/model-settings/accesses/{access}/cloud-usage",
            get(model_gateway::google_usage::settings).post(model_gateway::google_usage::save),
        )
        .route(
            "/v1/model-settings/opencode-free",
            post(model_gateway::opencode_free::connect),
        )
        .route(
            "/v1/model-settings/claude-agent",
            get(model_gateway::claude_agent::runners).post(model_gateway::claude_agent::save),
        )
        .route(
            "/v1/model-settings/accesses/{access}/{provider}/oauth",
            post(model_gateway::begin).get(model_gateway::active_attempt),
        )
        .route(
            "/v1/model-settings/accesses/{access}/{provider}/oauth/start",
            post(model_gateway::begin_named),
        )
        .route(
            "/v1/model-settings/accesses/{access}/{provider}/oauth/complete",
            post(model_gateway::finish),
        )
        .route("/v1/model-settings/accesses/{access}/{provider}/oauth/complete/{attempt}", get(model_gateway::completion_status))
        .route(
            "/v1/model-settings/accesses/{access}/{provider}/oauth/cancel",
            post(model_gateway::cancel),
        )
        .route("/v1/runners/{id}/project-sync", get(project_sync_routes::list))
        .route("/v1/projects/{project}/git/{*path}", get(git_http::desktop).post(git_http::desktop))
        .route("/v1/runners/{runner}/git/{project}/{*path}", get(git_http::runner).post(git_http::runner))
        .route("/v1/runners/{id}/sync-events", get(project_sync_routes::runner_sync_events))
        .route("/v1/sync-events", get(project_sync_routes::sync_events))
        .route("/v1/runners/{id}/checkout-verification", get(project_sync_routes::checkout_verification).post(project_sync_routes::finish_checkout_verification))
        .route("/v1/runners/{id}/sync-storage", post(project_sync_routes::report_sync_storage))
        .route("/v1/runners/{id}/project-sync/{project}", axum::routing::get(project_sync_routes::download)
            .put(project_sync_routes::offer).post(project_sync_routes::ack))
        .route("/v1/runners/{id}/project-sync/{project}/activity", post(project_sync_routes::activity))
        .route("/v1/projects/{id}/sync-resolution", post(project_sync_routes::resolve))
        .route("/v1/projects/{id}/integrations", get(project_sync_routes::integrations).put(project_sync_routes::personal_submission))
        .route("/v1/projects/{id}/merger/adopt-empty", post(project_sync_routes::adopt_empty_merger))
        .route("/v1/projects/{id}/main-target", get(main_delivery_routes::target).put(main_delivery_routes::set_target))
        .route("/v1/runners/{id}/main-delivery", get(main_delivery_routes::next))
        .route("/v1/runners/{id}/main-delivery/{request}", post(main_delivery_routes::receipt))
        .route("/v1/runners/{id}/main-delivery/{request}/offer", axum::routing::put(main_delivery_routes::offer))
        .route("/v1/projects/{id}/local-targets", get(project_sync_routes::local_targets)
            .put(project_sync_routes::report_local_target).delete(project_sync_routes::remove_local_target))
        .route("/v1/projects/{id}/local-targets/{desktop}", delete(project_sync_routes::remove_registered_local_target))
        .route("/v1/projects/{project}/runner-checkouts/{runner}/integrate", post(project_sync_routes::request_runner_checkout))
        .route("/v1/runners/{runner}/checkouts", get(project_sync_routes::runner_checkouts))
        .route("/v1/runners/{runner}/sync/{project}/checkout", axum::routing::put(project_sync_routes::runner_checkout_report))
        .route("/v1/runners/{runner}/sync/{project}/checkout/{request}", post(project_sync_routes::complete_runner_checkout))
        .route("/v1/runners/{runner}/sync/{project}/checkout/integrate", axum::routing::put(project_sync_routes::runner_checkout_submission))
        .route("/v1/projects/{id}/git-tags", get(git_tag_routes::list).put(git_tag_routes::upload).post(git_tag_routes::download).patch(git_tag_routes::publish))
        .route("/v1/runners/{runner}/sync/{project}/git-tags", get(git_tag_routes::runner_list).put(git_tag_routes::runner_upload).post(git_tag_routes::runner_download).patch(git_tag_routes::runner_publish))
        .route("/v1/projects/{id}/local-sync", get(project_sync_routes::local_sync_state))
        .route("/v1/projects/{id}/local-sync/bundle", get(project_sync_routes::local_bundle))
        .route("/v1/projects/{id}/merger/open", post(project_sync_routes::open_merger))
        .route("/v1/projects/{id}/merger/git/{sequence}", get(project_sync_routes::merger_git_log))
        .route("/v1/projects/{id}/merger/prompt", post(project_sync_routes::merger_prompt))
        .route("/v1/projects/{id}/merger/retry", post(project_sync_routes::retry_merger_workspace))
        .route("/v1/projects/{id}/integrations/{sequence}/approve", post(project_sync_routes::approve_resolution))
        .route("/v1/projects/{id}/integrations/{sequence}/retry", post(project_sync_routes::retry_personal_merger))
        .route("/v1/runners/{runner}/sync/{project}/integrate", axum::routing::put(project_sync_routes::intent_submission))
        .route("/v1/projects/{id}/sync-repair", post(project_sync_routes::repair))
        .route("/v1/projects/{id}/sync-status", get(project_sync_routes::status))
        .route("/v1/runners/{runner}/sync/{project}/repair", post(project_sync_routes::repair_receipt))
        .route(
            "/v1/projects/{id}/models",
            get(model_routes::project).put(model_routes::set_project),
        )
        .route(
            "/v1/projects/{id}/skills",
            get(skill_routes::read).put(skill_routes::save),
        )
        .route(
            "/v1/skills",
            get(skill_routes::catalog).post(skill_routes::import),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/skills/{id}/{version}",
            get(skill_routes::bundle),
        )
        .route(
            "/v1/mcp/local",
            get(mcp_routes::catalog).put(mcp_routes::save_catalog),
        )
        .route("/v1/mcp/local/choices", get(mcp_routes::choices))
        .route("/v1/mcp/local/{id}/test", post(mcp_probe::start))
        .route("/v1/mcp/local-tests/{id}", get(mcp_probe::status))
        .route("/v1/runners/{runner}/mcp-tests/take", post(mcp_probe::take))
        .route("/v1/runners/{runner}/mcp-tests", post(mcp_probe::finish))
        .route("/v1/mcp/remote", get(remote_mcp::list))
        .route(
            "/v1/mcp/remote/discover",
            post(remote_mcp::discovery::discover),
        )
        .route(
            "/mcp-oauth/client.json",
            get(remote_mcp::discovery::client_metadata),
        )
        .route(
            "/v1/mcp/remote/{id}",
            axum::routing::put(remote_mcp::save).delete(remote_mcp::remove),
        )
        .route(
            "/v1/mcp/remote/{id}/test",
            post(remote_mcp::test_connection),
        )
        .route(
            "/v1/mcp/remote/{id}/oauth/start",
            post(remote_mcp::oauth::start),
        )
        .route(
            "/v1/mcp/remote/{id}/oauth/prepare",
            post(remote_mcp::oauth::prepare),
        )
        .route(
            "/v1/mcp/remote/{id}/oauth/commit",
            post(remote_mcp::oauth::commit),
        )
        .route("/v1/mcp/remote/{id}/verify", post(remote_mcp::verify_draft))
        .route(
            "/v1/mcp/remote/{id}/oauth/status",
            post(remote_mcp::oauth::status),
        )
        .route(
            "/v1/mcp/remote/{id}/oauth/complete",
            post(remote_mcp::oauth::complete_loopback),
        )
        .route("/mcp-oauth/callback", get(remote_mcp::oauth::callback))
        .route(
            "/v1/runners/{runner}/commands/{command}/mcp/{id}",
            get(remote_mcp::lease),
        )
        .route(
            "/mcp-runtime/{runner}/{command}/{id}",
            get(remote_mcp::relay)
                .post(remote_mcp::relay)
                .delete(remote_mcp::relay),
        )
        .route(
            "/v1/projects/{id}/mcp/local",
            get(mcp_routes::project).put(mcp_routes::save_project),
        )
        .route("/v1/tasks/{id}/edit", post(desktop::begin_task_edit))
        .route("/v1/tasks/{id}/restart-offline", post(desktop::restart_offline_intent))
        .route("/v1/tasks/{id}/retry", post(desktop::retry_task))
        .route("/v1/tasks/{id}/skip-blocked-mcp", post(desktop::skip_blocked_mcp))
        .route("/v1/tasks/{id}/action", post(desktop::run_intent_action))
        .route("/v1/tasks/{id}/accept-solution", post(desktop::accept_intent_solution))
        .route("/v1/tasks/{id}/return-to-draft", post(desktop::return_intent_to_draft))
        .route("/v1/commands/{id}", get(desktop::command_payload))
        .route("/v1/events/history", get(desktop::event_history))
        .route(
            "/v1/commands/{id}/archive/window",
            get(desktop::archive_window),
        )
        .route(
            "/v1/commands/{id}/runtime-binding",
            get(desktop::runtime_binding),
        )
        .route(
            "/v1/runners/{runner}/instances",
            axum::routing::put(desktop::report_instances),
        )
        .route("/v1/projects/{id}/directs", get(direct_routes::list))
        .route("/v1/projects/{id}/releases", get(releases::overview).post(releases::start))
        .route("/v1/projects/{id}/validations", get(releases::validation_runs))
        .route("/v1/runners/{runner}/commands/{command}/validations", get(releases::runner_validation_runs))
        .route("/v1/runners/{id}/validations/next", post(releases::next_validation))
        .route("/v1/runners/{id}/validations/{run}", post(releases::validation_update))
        .route("/v1/projects/{project}/releases/{id}", get(releases::detail).delete(releases::cancel))
        .route("/v1/runners/{runner}/releases/checkouts", get(releases::checkouts))
        .route("/v1/runners/{runner}/releases/listen", post(releases::listen))
        .route("/v1/runners/{runner}/releases/returns", get(releases::pending_returns))
        .route("/v1/runners/{runner}/releases/{id}/return", axum::routing::put(releases::return_result)
            .post(releases::return_failure))
        .route("/v1/runners/{runner}/releases/{id}", post(releases::update))
        .route("/v1/directs", post(direct_routes::create)
            .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)))
        .route("/v1/directs/{id}/prompt", post(direct_routes::prompt)
            .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)))
        .route("/v1/commands/{id}/manual", post(review_routes::set_session_manual))
        .route("/v1/tasks/{id}/discussion", post(review_routes::set_discussion))
        .route("/v1/tasks/{id}/inputs", get(review_routes::intent_inputs).post(review_routes::submit_intent_input)
            .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)))
        .route("/v1/tasks/{id}/discussion-prompt", post(review_routes::reopen_discussion_with_prompt)
            .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)))
        .route("/v1/tasks/{id}/implementation-prompt", post(review_routes::restart_implementation_with_prompt)
            .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)))
        .route("/v1/commands/{id}/queued-prompt", post(review_routes::queue_session_prompt)
            .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)))
        .route("/v1/commands/{id}/steer-prompt", post(review_routes::steer_session_prompt))
        .route("/v1/commands/{id}/interrupt", post(review_routes::interrupt_session))
        .route("/v1/commands/{id}/prompt-delivery", post(review_routes::change_prompt_delivery))
        .route("/v1/commands/{id}/idle/manual-prompt", post(review_routes::idle_manual_session_prompt))
        .route("/v1/directs/{id}/idle/prompt", post(direct_routes::idle_prompt))
        .route("/v1/commands/{id}/manual-prompt", post(review_routes::manual_prompt)
            .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)))
        .route("/v1/directs/{id}/archive", post(direct_routes::archive))
        .route("/v1/directs/{id}", delete(direct_routes::delete))
        .route("/v1/commands/{id}/session-options", get(direct_routes::session_options).put(direct_routes::set_session_options))
        .route("/v1/directs/{id}/finish", get(direct_routes::preview).post(direct_routes::finish))
        .route("/v1/directs/{id}/finish/intent/{source}/{mode}", post(direct_routes::convert).layer(axum::extract::DefaultBodyLimit::max(32 * 1024 * 1024)))
        .route("/v1/directs/{id}/result-intent", get(direct_routes::result_intent))
        .route(
            "/v1/projects/{id}/supervisor",
            get(supervisor_routes::read).put(supervisor_routes::configure),
        )
        .route(
            "/v1/projects/{id}/supervisor/evaluations",
            get(supervisor_routes::evaluations),
        )
        .route(
            "/v1/commands/{id}/closure",
            get(compaction_routes::closure).post(compaction_routes::close_session),
        )
        .route(
            "/v1/streams/{id}/continue",
            post(compaction_routes::continue_agent),
        )
        .route(
            "/v1/commands/{id}/compaction",
            get(compaction_routes::read).post(compaction_routes::create),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/compaction",
            get(compaction_routes::runner_read).put(compaction_routes::report),
        )
        .route("/v1/commands/{id}/archive", get(archive_routes::read))
        .route("/v1/commands/{id}/file-preview", post(file_preview::read))
        .route("/v1/runners/{runner}/file-preview", get(file_preview::poll))
        .route("/v1/runners/{runner}/diagnostics", get(runner_diagnostics::poll))
        .route("/v1/runners/{runner}/diagnostics/{id}", post(runner_diagnostics::report))
        .route("/runner-diagnostics-runtime/{runner}/{command}", post(runner_diagnostics::agent))
        .route("/v1/runners/{runner}/file-preview/{id}", post(file_preview::report)
            .layer(axum::extract::DefaultBodyLimit::max(factory_protocol::file_preview::LIMIT * 2 + 4096)))
        .route("/v1/commands/{id}/subagents", get(archive_routes::subagents))
        .route("/v1/commands/{id}/subagents/{child}", get(archive_routes::subagent_window))
        .route("/v1/runners/{runner}/archive-order",get(archive_routes::pending_order))
        .route("/v1/runners/{runner}/commands/{id}/archive-order",post(archive_routes::report_order))
        .route("/v1/commands/{id}/subagent-assets/{hash}/{offset}", get(archive_routes::subagent_asset_chunk))
        .route("/v1/runners/{runner}/commands/{id}/statistics-source", axum::routing::put(archive_routes::statistics_source)
            .get(archive_routes::statistics_paths)
            .layer(axum::extract::DefaultBodyLimit::max(factory_protocol::statistics::IMPORT_BYTES)))
        .route("/v1/runners/{runner}/commands/{id}/subagent-scan", axum::routing::put(archive_routes::scan_subagent)
            .layer(axum::extract::DefaultBodyLimit::max(9 * 1024 * 1024)))
        .route("/v1/runners/{runner}/commands/{id}/subagent-assets", axum::routing::put(archive_routes::write_subagent_asset)
            .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024)))
        .route("/v1/runners/{runner}/commands/{id}/subagents", axum::routing::put(archive_routes::write_subagent)
            .layer(axum::extract::DefaultBodyLimit::max(9 * 1024 * 1024)))
        .route("/v1/commands/{id}/files", get(archive_routes::files))
        .route(
            "/v1/commands/{id}/files/{hash}/{offset}",
            get(archive_routes::file_chunk),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/files",
            axum::routing::put(archive_routes::write_file)
                .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/archive",
            axum::routing::put(archive_routes::write)
                .get(archive_routes::runner_read)
                .layer(axum::extract::DefaultBodyLimit::max(9 * 1024 * 1024)),
        )
        .route("/v1/knowledge", post(knowledge_routes::create))
        .route("/v1/knowledge/{id}", get(knowledge_routes::read))
        .route("/v1/knowledge/{id}/retire", post(knowledge_routes::retire))
        .route("/v1/projects/{id}/knowledge", get(knowledge_routes::list))
        .route("/v1/projects/{id}/usage", get(knowledge_routes::usage))
        .route("/v1/tickets/{id}/statistics", get(statistics_routes::intent))
        .route("/v1/directs/{id}/statistics", get(statistics_routes::chat))
        .route(
            "/v1/projects/{id}/token-budget",
            get(knowledge_routes::budget).put(knowledge_routes::set_budget),
        )
        .route("/v1/projects/{id}/context", get(knowledge_routes::context))
        .route("/healthz", get(health))
        .route("/v1/health", get(health))
        .route(
            "/v1/devices",
            post(issue_device)
                .layer(axum::extract::DefaultBodyLimit::max(4096))
                .get(list_devices),
        )
        .route("/v1/devices/{id}/revoke", post(revoke))
        .route("/v1/snapshot", get(snapshot))
        .route("/v1/projects", get(scoped_projects).post(create_project))
        .route("/v1/projects/{project}/chat-admin/{root}", get(chat_tools::admin_grant).put(chat_tools::set_admin_grant))
        .route("/v1/tickets/{id}/cancel", post(desktop::cancel_intent))
        .route("/v1/commands", get(scoped_commands))
        .route("/v1/commands/{id}/execution-context", get(scoped_command_execution_context))
        .route("/v1/projects/{project}/hosting-candidates/{runner}", get(scoped_hosting_candidates))
        .route("/v1/questions", get(scoped_questions))
        .route("/v1/commands/{id}/excerpt", get(command_excerpt))
        .route(
            "/v1/runners/{runner}/commands/{command}/excerpt",
            axum::routing::put(report_excerpt),
        )
        .route(
            "/v1/projects/{id}",
            get(indexed_project_detail).patch(update_project).delete(review_routes::delete_project),
        )
        .route("/v1/projects/{id}/mirror", axum::routing::put(set_project_mirror))
        .route("/v1/questions/{id}/answer", post(answer_question)
            .layer(axum::extract::DefaultBodyLimit::max(9 * 1024 * 1024)))
        .route("/v1/questions/{id}", get(scoped_question_detail))
        .route("/v1/questions/{id}/retry", post(retry_form_answer))
        .route("/v1/questions/details", post(scoped_question_details))
        .route(
            "/v1/runners/{runner}/commands/{command}/questions",
            post(sync_questions),
        )
        .route(
            "/v1/runners/{runner}/questions/{id}/delivery",
            post(answer_delivery),
        )
        .route("/v1/projects/{id}/profile", patch(update_profile))
        .route("/v1/commands/{id}/hosting", post(review_routes::hosted))
        .route("/v1/tickets", get(scoped_tickets).post(create_ticket))
        .route("/v1/tickets/{id}", patch(update_ticket))
        .route("/v1/tickets/{id}/reconcile-publication", post(reconcile_publication))
        .route("/v1/streams", get(scoped_streams).post(create_stream))
        .route("/v1/streams/{id}/control", post(set_control))
        .route("/v1/projects/setup", post(review_routes::setup))
        .route(
            "/v1/projects/{id}/session-limit",
            post(review_routes::session_limit),
        )
        .route(
            "/v1/projects/{id}/pause",
            post(review_routes::pause_project),
        )
        .route(
            "/v1/tasks",
            post(review_routes::task).layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/tasks/submit",
            post(review_routes::submit_task)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/tasks/submit-with-model",
            post(model_routes::submit)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/projects/{id}/scheduler",
            get(scheduler_routes::read).post(scheduler_routes::configure),
        )
        .route(
            "/v1/tickets/{id}/dependencies",
            post(scheduler_routes::dependencies),
        )
        .route(
            "/v1/runners/{runner}/runtime-cleanups",
            get(termination_routes::pending),
        )
        .route("/v1/runners/{runner}/commands/{id}/input-cleanup", get(termination_routes::input_cleanup))
        .route("/v1/runners/{runner}/worktree-cleanups/check", post(termination_routes::worktree_cleanup))
        .route("/v1/tasks/{id}/input-purge", get(input_purge_routes::status))
        .route("/v1/tasks/{id}/input-purge/scope", axum::routing::put(input_purge_routes::scope))
        .route("/v1/runners/{runner}/input-purges", get(input_purge_routes::pending))
        .route("/v1/runners/{runner}/agent-session-deletions", get(input_purge_routes::agent_sessions))
        .route("/v1/runners/{runner}/agent-session-deletions/{root}", axum::routing::put(input_purge_routes::agent_session_report))
        .route("/v1/runners/{runner}/input-purges/{request}", axum::routing::put(input_purge_routes::report))
        .route("/v1/runners/{runner}/direct-discard", get(direct_routes::pending_discard))
        .route("/v1/runners/{runner}/direct-discard/{request}", post(direct_routes::confirm_discard))
        .route("/v1/streams/{id}/handoff", post(checkpoint_routes::handoff))
        .route(
            "/v1/runners/{runner}/commands/{command}/checkpoint-bundle",
            get(checkpoint_routes::download)
                .post(checkpoint_routes::upload)
                .layer(axum::extract::DefaultBodyLimit::max(
                    CHECKPOINT_BUNDLE_LIMIT,
                )),
        )
        .route("/v1/commands/{id}/checkpoint", get(checkpoint_routes::read))
        .route("/v1/runners/{runner}/commands/{command}/checkpoint-bundle/receipt",
            get(checkpoint_routes::receipt))
        .route(
            "/v1/runners/{runner}/commands/{command}/checkpoint",
            get(checkpoint_routes::runner_read),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/runtime-binding",
            post(termination_routes::bind),
        )
        .route(
            "/v1/commands/{id}/termination",
            get(termination_routes::read).post(termination_routes::create),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/termination",
            get(termination_routes::runner_read).post(termination_routes::report),
        )
        .route("/v1/streams/{id}/control/retry", post(retry_control))
        .route(
            "/v1/runners/{runner}/commands/{command}/control",
            get(runner_control).post(report_control),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/observe",
            post(observe_agent),
        )
        .route("/v1/streams/{id}/commands", post(enqueue))
        .route("/v1/runners/{runner}/commands/{id}/prompt-queue", post(work_routes::poll_session_prompt_queue))
        .route("/v1/runners/{runner}/commands/{id}/waiting-turn", post(work_routes::settle_waiting_turn))
        .route("/v1/runners/{runner}/commands/{id}/prompt-steering", post(work_routes::poll_session_prompt_steering))
        .route("/v1/runners/{runner}/commands/{id}/interrupt", post(work_routes::poll_session_interrupt))
        .route("/v1/runners/{runner}/session-interrupts", get(work_routes::pending_session_interrupts))
        .route("/v1/runners/{runner}/commands/{id}/prompt-delivery", post(work_routes::poll_prompt_delivery))
        .route("/v1/runners/{runner}/commands/{command}/project-knowledge-grant", post(project_knowledge_tool::issue))
        .route("/project-knowledge-runtime/{runner}/{command}", post(project_knowledge_tool::lookup)
            .layer(axum::extract::DefaultBodyLimit::max(4096)))
        .route("/v1/runners/{id}/commands", get(pending_commands))
        .route("/v1/runners/{id}/draft-reset", get(work_routes::pending_draft_reset))
        .route("/v1/runners/{runner}/draft-reset/{request}", post(work_routes::confirm_draft_reset))
        .route(
            "/v1/runners/{runner}/commands/{command}/ack",
            post(ack_command),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/result",
            post(command_result),
        )
        .route(
            "/v1/runners/{runner}/publication-recovery",
            get(work_routes::pending_publication_recoveries),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/publication-recovery",
            axum::routing::put(work_routes::publication_recovery)
                .post(work_routes::report_recovered_publication)
                .delete(work_routes::release_publication_recovery),
        )
        .route(
            "/v1/runners/{runner}/review-snapshot-recovery",
            get(work_routes::pending_review_snapshot_recoveries),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/review-snapshot-recovery",
            axum::routing::put(work_routes::claim_review_snapshot_recovery)
                .post(work_routes::report_recovered_review_snapshot),
        )
        .route("/v1/events", get(events))
        .route("/v1/events/stream", get(event_stream))
        .route("/v1/runners/register", post(register))
        .route("/v1/runners/{id}/heartbeat", post(heartbeat))
        .route("/v1/runners/{id}/registrations/{registration}", axum::routing::delete(depart))
        .route("/v1/runners/{id}/snapshot", get(runner_snapshot))
        .route("/v1/runners/{id}/presence-candidates", get(runner_presence_candidates))
        .route(
            "/v1/commands/{root}/prompt",
            post(review_routes::prompt_session)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .fallback(|| async {
            error(
                StatusCode::NOT_FOUND,
                ErrorCode::NotFound,
                "Route not found",
            )
        })
        .route("/v1/factory/values", get(settings_values::factory_list).post(settings_values::factory_create))
        .route("/v1/factory/values/{key}", axum::routing::put(settings_values::factory_edit).delete(settings_values::factory_delete))
        .route("/v1/projects/{id}/values", get(settings_values::project_list).post(settings_values::project_create))
        .route("/v1/projects/{id}/values/{key}", axum::routing::put(settings_values::project_edit).delete(settings_values::project_delete))
        .route("/v1/runners/{runner}/commands/{command}/values-grant", post(settings_values::issue))
        .route("/chat-runtime/{runner}/{command}", post(chat_tools::agent))
        .route("/values-runtime/{runner}/{command}", post(settings_values::agent)
            .layer(axum::extract::DefaultBodyLimit::max(4096)))
        .layer(middleware::from_fn_with_state(state.clone(), authenticate))
        .layer(middleware::map_response(json_encoding::response))
        .with_state(state)
}

pub fn router_with_model_gateway(
    token: &str,
    store: Store,
    stopping: Arc<std::sync::atomic::AtomicBool>,
    gateway: Option<model_gateway::Gateway>,
) -> Router {
    let router = router_with_shutdown(token, store.clone(), stopping.clone());
    match gateway {
        Some(gateway) => {
            gateway.start_usage_refresh(store.clone(), stopping.clone());
            model_gateway::start_credential_cleanup(gateway.clone(), store.clone(), stopping);
            router
            .layer(axum::Extension(gateway.clone()))
            .merge(model_gateway::routes(gateway, store))
        }
        None => router,
    }
}

fn error(status: StatusCode, code: ErrorCode, message: &str) -> Response {
    (
        status,
        Json(ApiError {
            code,
            message: message.into(),
            request_id: RequestId::new(),
            current_revision: None,
        }),
    )
        .into_response()
}
fn uses_endpoint_authentication(path: &str) -> bool {
    matches!(
        path,
        "/healthz" | "/mcp-oauth/callback" | "/mcp-oauth/client.json"
    ) || path.starts_with("/mcp-runtime/")
        || path.starts_with("/project-knowledge-runtime/")
        || path.starts_with("/values-runtime/")
        || path.starts_with("/runner-diagnostics-runtime/")
        || path.starts_with("/chat-runtime/")
}

#[test]
fn stateless_runtime_routes_use_endpoint_authentication_not_device_credentials() {
    for prefix in ["mcp-runtime", "project-knowledge-runtime", "values-runtime",
        "runner-diagnostics-runtime", "chat-runtime"] {
        assert!(uses_endpoint_authentication(&format!("/{prefix}/runner/command")),
            "{prefix} must reach its scoped grant authentication");
        assert!(!uses_endpoint_authentication(&format!("/{prefix}-other/runner/command")));
    }
    for path in ["/v1/projects", "/v1/runners", "/v1/projects/project/releases",
        "/v1/projects/project/project-engineer", "/engineer-runtime"] {
        assert!(!uses_endpoint_authentication(path),
            "{path} must retain device authentication");
    }
}

async fn authenticate(State(app): State<App>, mut request: Request, next: Next) -> Response {
    // Runtime endpoints authenticate scoped session grants themselves. Those
    // grants are deliberately not Factory device/admin credentials.
    if uses_endpoint_authentication(request.uri().path()) {
        return next.run(request).await;
    }
    let token = request
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    let hash: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    let principal = if app
        .token_hash
        .as_ref()
        .is_some_and(|expected| bool::from(hash.ct_eq(expected)))
    {
        Principal {
            role: DeviceRole::Admin,
            runner_id: None,
            device_id: None,
        }
    } else {
        if token.len() > 100 {
            return error(
                StatusCode::UNAUTHORIZED,
                ErrorCode::Unauthorized,
                "Factory credential required",
            );
        }
        let store = app.store.clone();
        let token = token.to_string();
        match tokio::task::spawn_blocking(move || store.authenticate_device(&token)).await {
            Ok(Ok(Some(device))) => Principal {
                role: device.role,
                runner_id: device.runner_id,
                device_id: Some(device.id),
            },
            Ok(Ok(None)) => {
                return error(
                    StatusCode::UNAUTHORIZED,
                    ErrorCode::Unauthorized,
                    "Factory credential required",
                )
            }
            _ => {
                return error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    ErrorCode::Internal,
                    "Credential store unavailable",
                )
            }
        }
    };
    if request
        .headers()
        .get(VERSION_HEADER)
        .and_then(|v| v.to_str().ok())
        != Some("1")
    {
        return error(
            StatusCode::UPGRADE_REQUIRED,
            ErrorCode::ProtocolMismatch,
            "Factory protocol 1 required",
        );
    }
    if !principal.allows(request.uri().path()) {
        return error(
            StatusCode::FORBIDDEN,
            ErrorCode::Unauthorized,
            "Device role does not permit this route",
        );
    }
    let addresses = ObservedAddresses::from_request(&request);
    desktop::observe_client(&app, &principal, request.headers(), addresses.observed_client).await;
    request.extensions_mut().insert(addresses);
    request.extensions_mut().insert(principal);
    next.run(request).await
}
fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn registration(app: &App, id: RegistrationId) -> Json<Registration> {
    Json(Registration {
        claude_usage: true,
        runner_health_retrying: true,
        runner_health: true,
        resource_telemetry: true,
        claude_catalog: true,
        registration_id: id,
        boot_id: app.boot_id,
        heartbeat_seconds: HEARTBEAT_INTERVAL.as_secs(),
    })
}
fn valid_text(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
/// The exact socket peer allowed to supply an overwritten `X-Real-IP` header.
#[derive(Clone, Copy)]
pub struct TrustedClientProxy(pub IpAddr);

#[derive(Clone, Copy)]
struct ObservedAddresses {
    peer: Option<IpAddr>,
    observed_client: Option<IpAddr>,
}

impl ObservedAddresses {
    fn from_request(request: &Request) -> Self {
        let peer = request
            .extensions()
            .get::<axum::extract::ConnectInfo<SocketAddr>>()
            .map(|peer| peer.0.ip().to_canonical());
        let trusted_proxy = request.extensions().get::<TrustedClientProxy>();
        let client = if trusted_proxy.is_some_and(|proxy| peer == Some(proxy.0.to_canonical())) {
            // The proxy must overwrite this header. Accept exactly one IP, not a chain.
            let mut values = request.headers().get_all("x-real-ip").iter();
            let value = values.next().and_then(|value| value.to_str().ok());
            if values.next().is_none() {
                value
                    .and_then(|value| value.parse::<IpAddr>().ok())
                    .map(|ip| ip.to_canonical())
            } else {
                None
            }
        } else {
            peer
        };
        Self {
            peer,
            observed_client: client.or(peer),
        }
    }

    fn for_runner(self, location: RunnerLocation) -> Option<IpAddr> {
        match location {
            RunnerLocation::Local => self.observed_client,
            RunnerLocation::Server => self.peer,
        }
    }
}

fn reported_ping(headers: &axum::http::HeaderMap) -> Option<u64> {
    headers.get("x-factory-ping-ms").and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok()).filter(|value| *value <= 60_000)
}

fn local_project_source(
    principal: &Principal, runner: RunnerId, location: RunnerLocation,
    capable: bool, peer: Option<IpAddr>,
) -> bool {
    // Native desktop sources are reached over HTTPS too. A device
    // credential bound to this runner is stronger than proxy topology.
    capable && location == RunnerLocation::Local
        && ((principal.role == DeviceRole::Runner && principal.runner_id == Some(runner))
            || peer.is_some_and(|ip| ip.is_loopback()))
}

#[cfg(test)]
#[test]
fn enrolled_desktop_can_supply_a_project_checkpoint_over_https() {
    let runner = RunnerId::new();
    let principal = Principal { role: DeviceRole::Runner, runner_id: Some(runner), device_id: None };
    let remote = Some("192.0.2.10".parse().unwrap());
    assert!(local_project_source(&principal, runner, RunnerLocation::Local, true, remote));
    assert!(!local_project_source(&principal, RunnerId::new(), RunnerLocation::Local, true, remote));
    assert!(!local_project_source(&principal, runner, RunnerLocation::Server, true, remote));
    assert!(!local_project_source(&principal, runner, RunnerLocation::Local, false, remote));
}

fn valid_runner_registration(body: &RegisterRunner) -> bool {
    valid_text(&body.name, 80)
        && valid_text(&body.version, 80)
        && body.capabilities.len() <= MAX_RUNNER_CAPABILITIES
        && body.capabilities.iter().all(|c| valid_text(c, 80))
}

#[test]
fn stateless_runner_registration_accepts_full_feature_set_without_downgrade() {
    let mut body = RegisterRunner {
        id: RunnerId::new(),
        instance_id: InstanceId::new(),
        name: "Laptop".into(),
        location: RunnerLocation::Local,
        version: "0.2.72".into(),
        opencode: OpenCodeStatus::NotConfigured,
        capabilities: (0..38).map(|i| format!("feature-{i}")).collect(),
    };
    body.capabilities.push(REVIEWED_PUBLICATION_CAPABILITY.into());
    assert!(valid_runner_registration(&body),
        "Current runners must not fall back and lose reviewed publication");
    body.capabilities.resize(MAX_RUNNER_CAPABILITIES, "feature".into());
    assert!(valid_runner_registration(&body));
    body.capabilities.push("overflow".into());
    assert!(!valid_runner_registration(&body));
    body.capabilities = vec!["x".repeat(81)];
    assert!(!valid_runner_registration(&body));
    body.capabilities = vec![String::new()];
    assert!(!valid_runner_registration(&body));
}

async fn register(
    State(app): State<App>,
    axum::Extension(principal): axum::Extension<Principal>,
    axum::Extension(addresses): axum::Extension<ObservedAddresses>,
    headers: HeaderMap,
    body: Result<Json<RegisterRunner>, JsonRejection>,
) -> Response {
    let Ok(Json(mut body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid registration JSON",
        );
    };
    if principal.runner_id.is_some_and(|id| id != body.id) {
        return error(
            StatusCode::FORBIDDEN,
            ErrorCode::Unauthorized,
            "Runner identity does not match device",
        );
    }
    if !valid_runner_registration(&body) {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid runner name, version or capabilities",
        );
    }
    let mut registry = app.registry.write().await;
    let now = Instant::now();
    let mut id = RegistrationId::new();
    if let Some(existing) = registry.entries.get(&body.id) {
        if existing.input.instance_id == body.instance_id {
            id = existing.registration;
        } else if !existing.departed
            && ConnectionState::from_age(now.duration_since(existing.seen)) != ConnectionState::Unreachable
        {
            return error(
                StatusCode::CONFLICT,
                ErrorCode::RunnerConflict,
                "Runner ID already used by another live instance",
            );
        }
    }
    let workspace = headers.get(RUNNER_WORKSPACE_HEADER)
        .filter(|value| value.as_bytes().len() <= 4096)
        .and_then(|value| serde_json::from_slice::<String>(value.as_bytes()).ok())
        .filter(|value| !value.is_empty() && value.len() <= 2048 && !value.contains('\0'));
    let (store, runner, preferred) = (app.store.clone(), body.id, body.name.clone());
    let no_intents=body.capabilities.iter().any(|c|c==NO_INTENTS_CAPABILITY);
    body.name = match tokio::task::spawn_blocking(move || {
        let name=store.identify_runner(runner, &preferred, workspace)?;
        store.set_runner_intent_policy(runner,no_intents)?;
        Ok::<_,StoreError>(name)
    }).await {
        Ok(Ok(name)) => name,
        Ok(Err(StoreError::NotFound)) => return error(StatusCode::FORBIDDEN, ErrorCode::Unauthorized, "Runner was removed"),
        Ok(Err(err)) => return db_error(err, RequestId::new()),
        Err(_) => return db_error(StoreError::Internal, RequestId::new()),
    };
    let sync_store = app.store.clone();
    let sync_runner = body.id;
    if !matches!(tokio::task::spawn_blocking(move ||sync_store.invalidate_runner_sync(sync_runner)).await, Ok(Ok(()))) {
        return db_error(StoreError::Internal, RequestId::new());
    }
    if body
        .capabilities
        .iter()
        .any(|c| c == TASK_IMAGES_CAPABILITY)
    {
        let store = app.store.clone();
        let runner = body.id;
        let local = body
            .capabilities
            .iter()
            .any(|c| c == LOCAL_PROJECT_CAPABILITY);
        let remote = body
            .capabilities
            .iter()
            .any(|c| c == mcp::REMOTE_MCP_CAPABILITY);
        let mcp_ready = (remote
            || body
                .capabilities
                .iter()
                .any(|c| c == mcp::LOCAL_MCP_CAPABILITY))
            && matches!(body.opencode, OpenCodeStatus::Ready { .. });
        let ready = matches!(body.opencode, OpenCodeStatus::Ready { .. })
            && !body.capabilities.iter().any(|c|c==WORKSPACE_HEALTH_CAPABILITY)
            && body.capabilities.iter().any(|c|factory_core::supports_intent_state_capability(c));
        let local_source =
            local_project_source(&principal, runner, body.location, local, addresses.peer);
        let checkpoint = body.capabilities.iter().any(|c| c == AUTOMATIC_CHECKPOINT_CAPABILITY);
        let server_runner = body.location == RunnerLocation::Server;
        let merger_worker=body.capabilities.iter().any(|c|c==project_sync::MERGER_WORKER_CAPABILITY);
        let native_boot = (checkpoint && body.location == RunnerLocation::Local
            && principal.role == DeviceRole::Runner && principal.runner_id == Some(runner))
            .then(|| headers.get(NATIVE_RUNNER_BOOT_HEADER)?.to_str().ok().and_then(NativeRunnerBoot::from_header))
            .flatten();
        if !matches!(
            tokio::task::spawn_blocking(move || {
                if !merger_worker && !no_intents {store.autostart_runner_at(runner, server_runner)?;}
                store.observe_native_runner_boot(runner, native_boot)?;
                store.observe_mcp_runner(runner, mcp_ready, remote)?;
                store.observe_merger_worker(runner,merger_worker && ready)?;
                store.observe_runner_hardware(runner, ready && !merger_worker, local_source, checkpoint, server_runner, None)?;
                if local {
                    store.recover_local_projects(runner)?;
                }
                Ok::<_, StoreError>(())
            })
            .await,
            Ok(Ok(()))
        ) {
            return db_error(StoreError::Internal, RequestId::new());
        }
    }
    let registered_unix_ms = unix_ms();
    registry.entries.insert(
        body.id,
        Entry {
            issues: Vec::new(),
            ip: addresses.for_runner(body.location),
            ping_ms: None,
            input: body,
            registration: id,
            seen: now,
            departed: false,
            unix_ms: registered_unix_ms,
            registered_unix_ms,
            sync_activity: Default::default(),
            checkout_verification: Default::default(),
            sync_storage: Default::default(),
            resources: None,
            claude_usage: None,
        },
    );
    registry.revision.0 += 1;
    app.store.signal_sync_event();
    registration(&app, id).into_response()
}
/// Only the instance that holds the registration ID can release it, so a live
/// instance can never be displaced by a second one.
async fn depart(
    State(app): State<App>,
    Path((id, registration)): Path<(String, String)>,
) -> Response {
    let (Ok(id), Ok(registration)) = (id.parse::<RunnerId>(), registration.parse::<RegistrationId>()) else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid runner registration");
    };
    let mut registry = app.registry.write().await;
    if let Some(entry) = registry.entries.get_mut(&id)
        .filter(|entry| entry.registration == registration)
    {
        entry.departed = true;
        registry.revision.0 += 1;
        let store=app.store.clone();
        app.runner_background.submit(id,move || {
            store.observe_runner_hardware(id,false,false,false,false,None)?;
            store.observe_mcp_runner(id,false,false)?;
            store.observe_merger_worker(id,false)
        });
    }
    StatusCode::NO_CONTENT.into_response()
}
async fn heartbeat(
    State(app): State<App>,
    axum::Extension(principal): axum::Extension<Principal>,
    axum::Extension(addresses): axum::Extension<ObservedAddresses>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    body: Result<Json<Heartbeat>, JsonRejection>,
) -> Response {
    let Ok(id) = id.parse::<RunnerId>() else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid runner ID",
        );
    };
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid heartbeat JSON",
        );
    };
    if body.issues.as_ref().is_some_and(|issues| issues.len() > 64 || issues.iter().any(|issue| !issue.valid())) {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid runner health report");
    }
    let mut registry = app.registry.write().await;
    let Some(entry) = registry.entries.get_mut(&id) else {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::RegistrationExpired,
            "Runner must register",
        );
    };
    if entry.departed || entry.registration != body.registration_id {
        return error(
            StatusCode::CONFLICT,
            ErrorCode::RegistrationExpired,
            "Runner registration no longer current",
        );
    }
    entry.seen = Instant::now();
    entry.unix_ms = unix_ms();
    entry.ip = addresses.for_runner(entry.input.location);
    entry.ping_ms = reported_ping(&headers);
    entry.input.opencode = body.opencode;
    if let Some(issues) = body.issues { entry.issues = issues; }
    if entry.input.location == RunnerLocation::Local {
        entry.claude_usage = body.claude_usage.filter(|sample| sample.valid());
    }
    if let Some(mut resources) = body.resources.filter(|usage| usage.valid()) {
        // Use the server clock: runner clocks do not define telemetry freshness.
        resources.captured_unix_ms = entry.unix_ms;
        entry.resources = Some(resources);
    }
    let workspace_ready = entry.resources.as_ref().map_or_else(
        || !entry.input.capabilities.iter().any(|c|c==WORKSPACE_HEALTH_CAPABILITY),
        |usage| usage.workspace_error.is_none() && unix_ms().saturating_sub(usage.captured_unix_ms) < 30_000);
    let input = entry.input.clone();
    let resources = entry.resources.clone();
    registry.revision.0 += 1;
    // Presence must stay available while database/recovery work is queued.
    drop(registry);
    if input
        .capabilities
        .iter()
        .any(|c| c == TASK_IMAGES_CAPABILITY)
    {
        let store = app.store.clone();
        let local = input
            .capabilities
            .iter()
            .any(|c| c == LOCAL_PROJECT_CAPABILITY);
        let remote = input
            .capabilities
            .iter()
            .any(|c| c == mcp::REMOTE_MCP_CAPABILITY);
        let mcp_ready = (remote
            || input
                .capabilities
                .iter()
                .any(|c| c == mcp::LOCAL_MCP_CAPABILITY))
            && matches!(input.opencode, OpenCodeStatus::Ready { .. });
        let ready = workspace_ready && matches!(input.opencode, OpenCodeStatus::Ready { .. })
            && input.capabilities.iter().any(|c|factory_core::supports_intent_state_capability(c));
        let local_source =
            local_project_source(&principal, id, input.location, local, addresses.peer);
        let checkpoint = input.capabilities.iter().any(|c| c == AUTOMATIC_CHECKPOINT_CAPABILITY);
        let server_runner = input.location == RunnerLocation::Server;
        let merger_worker=input.capabilities.iter().any(|c|c==project_sync::MERGER_WORKER_CAPABILITY);
        let no_intents=input.capabilities.iter().any(|c|c==NO_INTENTS_CAPABILITY);
        let local_runner=input.location==RunnerLocation::Local;
        let recovery_store=store.clone();
        let registry=app.registry.clone();
        let expected_registration=body.registration_id;
        if local_runner && !merger_worker {
            if let Some(catalog)=body.claude_catalog {
                let catalog_store=store.clone();
                let catalog_registry=registry.clone();
                // None means no new catalog observation. A subsequent recovery
                // heartbeat must not discard this pending, explicit catalog.
                app.runner_catalog_background.submit(id,move || {
                    let current=catalog_registry.blocking_read().entries.get(&id).is_some_and(|entry|
                        !entry.departed && entry.registration==expected_registration);
                    if !current {return Ok(());}
                    catalog_store.observe_claude_catalog(id,catalog)
                });
            }
        }
        app.runner_background.submit(id,move || {
            // Replaced registrations must not replay old catalog/recovery work.
            let current=registry.blocking_read().entries.get(&id).is_some_and(|entry|
                !entry.departed && entry.registration==expected_registration);
            if !current {return Ok(());}
            if !merger_worker && !no_intents {
                recovery_store.autostart_runner_at(id,server_runner)?;
            }
            if local {recovery_store.recover_local_projects(id)?;}
            Ok(())
        });
        if !matches!(
            tokio::task::spawn_blocking(move || {
                store.observe_mcp_runner(id, mcp_ready, remote)?;
                store.observe_merger_worker(id,merger_worker && ready)?;
                store.observe_runner_hardware(id, ready && !merger_worker, local_source, checkpoint, server_runner, resources.as_ref())?;
                Ok::<_, StoreError>(())
            })
            .await,
            Ok(Ok(()))
        ) {
            return db_error(StoreError::Internal, RequestId::new());
        }
    }
    registration(&app, body.registration_id).into_response()
}
async fn snapshot() -> Response {
    retired_snapshot()
}
fn retired_snapshot() -> Response {
    error(StatusCode::GONE, ErrorCode::InvalidRequest,
        "Full snapshots were retired. Update the client and use /v1/desktop/view or scoped paginated resource endpoints.")
}
async fn runner_snapshot() -> Response {
    retired_snapshot()
}
async fn runner_presence_candidates(State(app): State<App>, Path(id): Path<RunnerId>) -> Response {
    db_call(RequestId::new(), move || app.store.runner_presence_candidates(id)).await
}
async fn activity_count(State(app): State<App>) -> Response {
    let online=app.registry.read().await.entries.iter()
        .filter(|(_,entry)|entry.connection()==ConnectionState::Online)
        .map(|(id,_)|id.to_string()).collect::<Vec<_>>();
    db_call(RequestId::new(),move ||app.store.running_agent_count(online)
        .map(|count|serde_json::json!({"running":count}))).await
}
#[derive(serde::Deserialize, Default)]
struct ScopedProjectFilter {
    project: Option<ProjectId>,
    before: Option<String>,
}
#[derive(serde::Deserialize, Default)]
struct ScopedStreamFilter {
    stream: Option<StreamId>,
    before: Option<String>,
}
#[derive(serde::Deserialize, Default)]
struct ScopedCommandFilter {
    command: Option<CommandId>,
    before: Option<String>,
}
async fn scoped_projects(State(app): State<App>, Query(q): Query<ScopedProjectFilter>) -> Response {
    db_call(RequestId::new(), move || app.store.resource_page("projects",None,q.before)).await
}
async fn scoped_streams(State(app): State<App>, Query(q): Query<ScopedProjectFilter>) -> Response {
    db_call(RequestId::new(), move || app.store.resource_page("streams",q.project.map(|id|id.to_string()),q.before)).await
}
async fn scoped_commands(State(app): State<App>, Query(q): Query<ScopedStreamFilter>) -> Response {
    db_call(RequestId::new(), move || app.store.resource_page("commands",q.stream.map(|id|id.to_string()),q.before)).await
}
async fn scoped_questions(State(app): State<App>, Query(q): Query<ScopedCommandFilter>) -> Response {
    db_call(RequestId::new(), move || app.store.resource_page("questions",q.command.map(|id|id.to_string()),q.before)).await
}
async fn scoped_question_detail(State(app): State<App>, Path(id): Path<QuestionId>) -> Response {
    db_call(RequestId::new(), move || app.store.question_payload(id)).await
}
async fn scoped_question_details(State(app): State<App>, Json(body): Json<factory_protocol::desktop_reads::QuestionDetailQuery>) -> Response {
    db_call(RequestId::new(),move ||app.store.question_payloads(&body.ids)).await
}
async fn scoped_tickets(State(app): State<App>, Query(q): Query<ScopedProjectFilter>) -> Response {
    db_call(RequestId::new(), move || app.store.resource_page("tickets",q.project.map(|id|id.to_string()),q.before)).await
}
async fn scoped_command_execution_context(State(app): State<App>, Path(id): Path<CommandId>,
    axum::Extension(principal): axum::Extension<Principal>) -> Response {
    if principal.role==DeviceRole::Runner {
        let registry=app.registry.read().await;
        let compatible=principal.runner_id.and_then(|runner|registry.entries.get(&runner))
            .is_some_and(|entry|entry.input.capabilities.iter().any(|c|factory_core::supports_intent_state_capability(c)));
        if !compatible {
            return error(StatusCode::CONFLICT,ErrorCode::WorkConflict,
                "Runner aktualisieren: Der Ausführungskontext benötigt typisierte Intent-Zustände mit Abnahme; kein Auftrag wurde erneut gestartet.");
        }
    }
    db_call(RequestId::new(), move || app.store.command_execution_context(id)).await
}
async fn scoped_hosting_candidates(
    State(app): State<App>,
    Path((project, runner)): Path<(ProjectId, RunnerId)>,
) -> Response {
    db_call(RequestId::new(), move || app.store.hosting_candidates(project, runner)).await
}
async fn indexed_intents(
    State(app): State<App>, Path(project): Path<ProjectId>,
    Query(query): Query<factory_protocol::desktop_reads::IntentQuery>,
) -> Response {
    db_call(RequestId::new(), move || app.store.intent_list(project, query)).await
}
async fn indexed_intent_counts(State(app): State<App>, Path(project): Path<ProjectId>) -> Response {
    db_call(RequestId::new(), move || app.store.intent_list_counts(project)).await
}
async fn indexed_project_detail(State(app): State<App>,Path(project): Path<ProjectId>) -> Response {
    db_call(RequestId::new(),move ||app.store.desktop_project_detail(project)).await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextQuery { before: Option<u64> }
async fn indexed_intent_context(
    State(app): State<App>, Path(ticket): Path<TicketId>, Query(query): Query<ContextQuery>,
) -> Response {
    db_call(RequestId::new(), move || app.store.intent_context(ticket,query.before)).await
}
async fn indexed_session_context(
    State(app): State<App>,Path(root): Path<CommandId>,Query(query): Query<ContextQuery>,
) -> Response {
    db_call(RequestId::new(),move ||app.store.session_context(root,query.before)).await
}
async fn tab_activity(State(app): State<App>, Json(query): Json<factory_protocol::desktop_reads::TabActivityQuery>) -> Response {
    let online = app.registry.read().await.entries.iter()
        .filter(|(_, entry)| entry.connection() == ConnectionState::Online)
        .map(|(id, _)| id.to_string()).collect::<Vec<_>>();
    db_call(RequestId::new(), move || app.store.tab_activity(&query.roots, &online)).await
}
async fn tab_status(State(app): State<App>, Json(query): Json<factory_protocol::desktop_reads::TabStatusQuery>) -> Response {
    let online = app.registry.read().await.entries.iter()
        .filter(|(_, entry)| entry.connection() == ConnectionState::Online)
        .map(|(id, _)| id.to_string()).collect::<Vec<_>>();
    db_call(RequestId::new(), move || app.store.tab_status(&query.tabs, &online)).await
}
async fn indexed_desktop_view(
    State(app): State<App>, Query(query): Query<factory_protocol::desktop_reads::ViewQuery>,
) -> Response {
    indexed_desktop_response(app,query).await
}
async fn indexed_desktop_view_json(
    State(app): State<App>,Json(query): Json<factory_protocol::desktop_reads::ViewQuery>,
) -> Response {
    indexed_desktop_response(app,query).await
}
async fn indexed_desktop_response(app: App,mut query: factory_protocol::desktop_reads::ViewQuery) -> Response {
    if query.shared_boot!=Some(app.boot_id) {query.shared_since=None;}
    let started=std::time::Instant::now();
    let gate = app.snapshot_work.clone();
    match gate.run(move || {
        let _diagnostics=read_diagnostics::Request::new("desktop_view",started).view(&query.view);
        let online = app.registry.blocking_read().entries.iter()
            .filter(|(_, entry)| entry.connection() == ConnectionState::Online)
            .map(|(id, _)| id.to_string()).collect::<Vec<_>>();
        let read = match app.store.desktop_view_with_online(&query, &online) {
            Ok(value) => value, Err(error) => return db_error(error,RequestId::new()),
        };
        let mut snapshot = snapshot_value(&app,read.snapshot,true);
        // Existing desktop/Android clients still consume snapshot.project_sync.
        // Advertising the new endpoint cannot silently retire their read path.
        if !query.independent_sync_status && !query.overview_page_only {
            if let Some(project) = query.navigation_project.or(query.project)
                .or_else(|| snapshot.projects.first().map(|project| project.id)) {
                let observed=app.store.observed_desktop();
                if let Some(state) = observed.as_ref().and_then(|value|value.overview.state(project)) {
                    snapshot.project_sync.insert(project, state.clone());
                }
                snapshot.runners = app.registry.blocking_read().entries.iter()
                    .map(|(id, entry)| entry.view(*id, observed.as_ref().map(|value|&value.overview))).collect();
            }
        }
        snapshot.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
        snapshot.server_capabilities.push(factory_protocol::desktop_reads::PAGE_CONTEXT_CAPABILITY.into());
        snapshot.server_capabilities.push(factory_protocol::desktop_reads::SHARED_METADATA_CAPABILITY.into());
        if read.shared_unchanged {
            snapshot.server_capabilities.push(factory_protocol::desktop_reads::SHARED_UNCHANGED.into());
        }
        snapshot.server_capabilities.push(factory_protocol::desktop_reads::SCROLL_CAPABILITY.into());
        snapshot.server_capabilities.push(factory_protocol::desktop_reads::TAB_ACTIVITY_CAPABILITY.into());
        snapshot.server_capabilities.push(factory_protocol::project_sync::INTEGRATION_CAPABILITY.into());
        snapshot.server_capabilities.push(factory_protocol::project_sync::TARGETS_CAPABILITY.into());
        snapshot.server_capabilities.push(factory_protocol::project_sync::REMOVE_TARGET_CAPABILITY.into());
        snapshot.server_capabilities.push(factory_protocol::project_sync::STATUS_CAPABILITY.into());
        let mut response = factory_protocol::desktop_reads::ViewResponse { overview_counts:read.overview_counts,activity_counts:read.activity_counts,direct_counts:read.direct_counts,navigation:read.navigation,snapshot,rows:read.rows,next:read.next,
            previous:read.previous,next_sequence:read.next_sequence,counts:read.counts,runner_offline:read.runner_offline,project_picker:read.project_picker };
        loop {
        let encoded={
            let _serialization=read_diagnostics::span(read_diagnostics::Phase::Serialization);
            factory_protocol::desktop_reads::encode_view_response(&response)
        };
        match encoded {
            Ok(body) => {
                read_diagnostics::response(body.len(),false);
                return ([(axum::http::header::CONTENT_TYPE,"application/json")],body).into_response();
            },
            Err(factory_protocol::desktop_reads::ResponseEncodingError::TooLarge(bytes)) => {
                read_diagnostics::response(bytes,false);
                if !matches!(query.view.as_str(),""|"overview"|"tasks")
                    || !factory_protocol::desktop_reads::shrink_intent_page(&mut response,query.reverse) {
                    return error(StatusCode::INTERNAL_SERVER_ERROR,ErrorCode::Internal,
                        "Desktop metadata exceeds its byte budget; no detail payload was returned");
                }
                // Only serialize a smaller in-memory projection. Shared facts,
                // SQL and token totals are never recomputed for the byte budget.
                read_diagnostics::response(bytes,true);
                continue;
            }
            Err(_) => return db_error(StoreError::Internal,RequestId::new()),
        }
        }
    }).await {
        Ok(response) => response,
        Err(_) => error(StatusCode::SERVICE_UNAVAILABLE,ErrorCode::Internal,"Desktop read capacity busy"),
    }
}
async fn desktop_snapshot() -> Response {
    retired_snapshot()
}

fn snapshot_value(app: &App, durable: store::DurableSnapshot, compact: bool) -> Snapshot {
    // Keep the registry lock only for the small transient projection, never
    // while serializing the historical command list.
    let (revision, runners) = {
        let registry = app.registry.blocking_read();
        (registry.revision, registry.entries.iter()
            .map(|(id, e)| e.view(*id, None)).collect())
    };
    let mut snapshot=Snapshot {
        runner_names: durable.runner_names,
        project_capacity: app.store.observed_capacity(),
        session_states: Default::default(),
        server_resources: factory_platform::resources::latest(),
        intent_archive: durable.intent_archive,
        intent_archive_context: durable.intent_archive_context,
        project_sync: durable.project_sync,
        release_failures: durable.release_failures,
        intent_routing_commands: durable.intent_routing_commands,
        intent_integration_activity: durable.intent_integration_activity,
        manual_sessions: durable.manual_sessions,
        prompt_deliveries: durable.prompt_deliveries,
        deferred_manual_turns: durable.deferred_manual_turns,
        draft_resets: durable.draft_resets,
        intent_problems: durable.intent_problems,
        directs: durable.directs,
         server_capabilities: vec![SESSION_INTERRUPT_CAPABILITY.into(), QUESTION_ANSWER_IMAGES_CAPABILITY.into(), DESKTOP_PRESENCE_CAPABILITY.into(), RUNNER_MANAGEMENT_CAPABILITY.into(), DISCUSSION_CAPABILITY.into(), DISCUSSION_PROMPT_CAPABILITY.into(), IMPLEMENTATION_PROMPT_CAPABILITY.into(), MANUAL_SESSION_CAPABILITY.into(), SESSION_CHAT_CAPABILITY.into(), SESSION_PROMPT_QUEUE_CAPABILITY.into(), SESSION_PROMPT_CONTINUATION_CAPABILITY.into(), SESSION_PROMPT_STEERING_CAPABILITY.into(), TARGET_GIT_CAPABILITY.into(), factory_protocol::directs::CAPABILITY.into(), DELETE_FAILED_TASK_CAPABILITY.into(), DELETE_INACTIVE_TASK_CAPABILITY.into(), DELETE_TASK_CAPABILITY.into(), DRAFT_RESET_CAPABILITY.into(), MERGER_DRAFT_RESET_CAPABILITY.into(), CANCEL_INTENT_CAPABILITY.into(), factory_protocol::releases::CAPABILITY.into(), factory_protocol::project_checks::CAPABILITY.into(), INTENT_ACTION_CAPABILITY.into(), factory_protocol::project_sync::REPAIR_CAPABILITY.into()],
        token_totals: durable.token_totals,
        session_activity_unix_ms: durable.session_activity_unix_ms,
        command_failed_unix_ms: durable.command_failed_unix_ms,
        editable_tasks: durable.editable_tasks,
        session_titles: durable.session_titles,
        intent_session_activity: durable.intent_session_activity,
        payloads_deferred: compact,
        session_closures: durable.session_closures,
        compactions: durable.compactions,
        runtime_terminations: durable.runtime_terminations,
        scheduler_policies: durable.scheduler_policies,
        token_budgets: durable.token_budgets,
        protocol_version: PROTOCOL_VERSION,
        server_version: env!("CARGO_PKG_VERSION").into(),
        boot_id: app.boot_id,
        revision,
        runners,
        projects: durable.projects,
        tickets: durable.tickets,
        event_cursor: durable.cursor,
        streams: durable.streams,
        commands: durable.commands,
        questions: durable.questions,
        controls: durable.controls,
    };
    snapshot.server_capabilities.push(factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY.into());
    snapshot.server_capabilities.push(SESSION_PROMPT_DELIVERY_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::intent_history::CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::project_sync::MERGER_TIMELINE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::project_sync::RUNNER_CHECKOUT_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_core::INTENT_STATE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_core::PREVIOUS_INTENT_STATE_CAPABILITY.into());
    snapshot.server_capabilities.push(INTENT_RUNNER_CAPABILITY.into());
    snapshot.server_capabilities.push(INTENT_GRILL_ME_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::subagents::CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::FOLLOW_UP_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::DELETE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::EMPTY_DELETE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::ARCHIVE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::SESSION_OPTIONS_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::PROMPT_QUEUE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::desktop_reads::TAB_STATUS_CAPABILITY.into());
    snapshot.session_states=factory_protocol::interactive::project(&snapshot);
    snapshot
}

fn db_error(error: StoreError, request_id: RequestId) -> Response {
    let value_error;
    let (status, code, message, revision) = match error {
        StoreError::Forbidden(message) => (StatusCode::FORBIDDEN, ErrorCode::Unauthorized, message, None),
        StoreError::UsageEvaluation(message) => {
            value_error = message;
            (StatusCode::INTERNAL_SERVER_ERROR, ErrorCode::Internal, value_error.as_str(), None)
        }
        StoreError::ValueInput(message) => {
            value_error = message;
            (StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, value_error.as_str(), None)
        }
        StoreError::Invalid(message) => (
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            message,
            None,
        ),
        StoreError::NotFound => (
            StatusCode::NOT_FOUND,
            ErrorCode::NotFound,
            "Requested aggregate not found",
            None,
        ),
        StoreError::RequestConflict => (
            StatusCode::CONFLICT,
            ErrorCode::RequestConflict,
            "Request ID already used with different input",
            None,
        ),
        StoreError::RevisionConflict(rev) => (
            StatusCode::CONFLICT,
            ErrorCode::RevisionConflict,
            "Aggregate changed; reload before editing",
            Some(rev),
        ),
        StoreError::Internal => (
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::Internal,
            "Database operation failed",
            None,
        ),
        StoreError::WorkConflict => (
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            "Stream assignment or command state conflict",
            None,
        ),
        StoreError::WorkState(reason) => (
            StatusCode::CONFLICT,
            ErrorCode::WorkTransitionRejected,
            reason,
            None,
        ),
        StoreError::WorkBusy(reason) => (StatusCode::CONFLICT,ErrorCode::WorkBusy,reason,None),
        StoreError::WorkOwnership(reason) => (StatusCode::CONFLICT,ErrorCode::WorkOwnershipChanged,reason,None),
        StoreError::SessionPurging => (StatusCode::CONFLICT,ErrorCode::SessionPurging,
            "Session deletion is prepared; stop historical imports and continue the input-purge protocol",None),
        StoreError::ReadProjectionPending => (StatusCode::SERVICE_UNAVAILABLE,ErrorCode::Internal,
            "Desktop aggregate refresh is running; retry after the background update",None),
    };
    (
        status,
        Json(ApiError {
            code,
            message: message.into(),
            request_id,
            current_revision: revision,
        }),
    )
        .into_response()
}
async fn db_call<T, F>(request: RequestId, change: F) -> Response
where
    T: serde::Serialize + Send + 'static,
    F: FnOnce() -> Result<T, StoreError> + Send + 'static,
{
    let started=std::time::Instant::now();
    match tokio::task::spawn_blocking(move || {
        let _diagnostics=read_diagnostics::Request::new(std::any::type_name::<F>(),started);
        let value=change()?;
        let body={
            let _serialization=read_diagnostics::span(read_diagnostics::Phase::Serialization);
            serde_json::to_vec(&value).map_err(|_|StoreError::Internal)?
        };
        read_diagnostics::response(body.len(),false);
        Ok::<_,StoreError>(body)
    }).await {
        Ok(Ok(body)) => ([(axum::http::header::CONTENT_TYPE,"application/json")],body).into_response(),
        Ok(Err(err)) => db_error(err, request),
        Err(_) => db_error(StoreError::Internal, request),
    }
}
async fn update_project(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<UpdateProject>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid project update JSON",
        );
    };
    db_call(body.request_id, move || app.store.update_project(id, body)).await
}

async fn create_project(
    State(app): State<App>,
    body: Result<Json<CreateProject>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid project JSON",
        );
    };
    if body.repository != "factory:managed" {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "New projects must be Factory-managed");
    }
    db_call(body.request_id, move || app.store.create_project(body)).await
}
async fn set_project_mirror(
    State(app): State<App>,
    Path(id): Path<ProjectId>,
    body: Result<Json<SetProjectMirror>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid project mirror JSON",
        );
    };
    project_sync_routes::set_verified_mirror(app, id, body).await
}
async fn create_ticket(
    State(app): State<App>,
    body: Result<Json<CreateTicket>, JsonRejection>,
) -> Response {
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid ticket JSON",
        );
    };
    db_call(body.request_id, move || app.store.create_ticket(body)).await
}
async fn update_ticket(
    State(app): State<App>,
    Path(id): Path<String>,
    body: Result<Json<UpdateTicket>, JsonRejection>,
) -> Response {
    let Ok(id) = id.parse::<TicketId>() else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid ticket ID",
        );
    };
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid ticket JSON",
        );
    };
    db_call(body.request_id, move || app.store.update_ticket(id, body)).await
}

async fn reconcile_publication(
    State(app): State<App>,
    axum::Extension(principal): axum::Extension<Principal>,
    Path(id): Path<TicketId>,
    body: Result<Json<ReconcilePublication>, JsonRejection>,
) -> Response {
    if principal.role != DeviceRole::Admin {
        return error(StatusCode::FORBIDDEN, ErrorCode::Unauthorized, "Admin attestation required");
    }
    let Ok(Json(body)) = body else {
        return error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid publication attestation");
    };
    db_call(body.request_id, move || app.store.reconcile_publication(id, body)).await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EventQuery {
    #[serde(default)]
    after: u64,
    #[serde(default = "event_limit")]
    limit: u32,
}
fn event_limit() -> u32 {
    100
}
async fn events(
    State(app): State<App>,
    query: Result<Query<EventQuery>, axum::extract::rejection::QueryRejection>,
) -> Response {
    let Ok(Query(query)) = query else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid event query",
        );
    };
    db_call(RequestId::new(), move || {
        app.store.events(query.after, query.limit)
    })
    .await
}
