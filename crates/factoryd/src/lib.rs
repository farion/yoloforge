mod http_router;
pub use http_router::{router,router_with_shutdown,router_with_model_gateway};
mod runner_registration;
mod runner_presence;
mod runner_reports;
use runner_registration::*;
#[macro_use]
mod process_logging;
pub mod database;
pub mod orchestration;
mod sync_work;
pub mod sync_background;
mod read_diagnostics;
mod desktop_observations;
#[cfg(test)]
#[path = "../tests/unit/bundle_target.rs"]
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
mod device_auth_cache;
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
#[path = "../tests/unit/runner_registry_tests.rs"]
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
#[path = "../tests/unit/question_answer_encoding_tests.rs"]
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
    presence:runner_presence::Transport,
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
const SYNC_ACTIVITY_LEASE: std::time::Duration = factory_core::UNREACHABLE_AFTER;

impl Entry {
    fn connection(&self) -> ConnectionState {
        runner_connection(self.departed, self.seen.elapsed())
    }

    fn view(&self, id: RunnerId, overview: Option<&store::project_sync::Overview>) -> RunnerView {
        let connection = self.connection();
        let project_sync = overview.filter(|_|connection==ConnectionState::Online).map(|overview| {
            let activity = self.sync_activity.lock().unwrap();
            overview.status(id, self.registered_unix_ms, |project, head|
                connection == ConnectionState::Online && activity.iter().any(|(&(id, _), (seen, oid))|
                    id == project && oid == head && seen.elapsed() < SYNC_ACTIVITY_LEASE))
        });
        RunnerView {
            instance_id: Some(self.input.instance_id),
            starting: self.presence.starting(),
            startup_error: self.presence.startup_error(),
            issues: self.issues.clone(),
            release_running: false,
            resources: self.resources.as_ref().filter(|usage|
                connection == ConnectionState::Online && unix_ms().saturating_sub(usage.captured_unix_ms) < RUNNER_LEASE_MS).cloned(),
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

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/stateless_departed_runner_is_offline_even_with_a_fresh_heartbeat.rs"));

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
    // Serialize identity changes, never heartbeat/authentication reads.
    runner_mutations: Arc<tokio::sync::Mutex<()>>,
    token_hash: Option<[u8; 32]>,
    boot_id: BootId,
    store: Store,
    stopping: Arc<std::sync::atomic::AtomicBool>,
    mcp_probes: Arc<tokio::sync::Mutex<mcp_probe::Probes>>,
    releases: Arc<tokio::sync::Mutex<releases::Runners>>,
    snapshot_work: snapshot_work::Gate,
    live_pages: live::Pages,
    // Admission happens before collecting a large binary body, not after it has
    // already consumed memory while waiting for a database writer.
    bundle_uploads: Arc<tokio::sync::Semaphore>,
    file_previews: Arc<file_preview::Broker>,
    runner_diagnostics: Arc<runner_diagnostics::Broker>,
}

mod work_wakeup;
mod runner_queue;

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

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/stateless_runtime_routes_use_endpoint_authentication_not_device_credentials.rs"));

fn current_factory_protocol(headers: &HeaderMap) -> bool {
    let expected = PROTOCOL_VERSION.to_string();
    headers.get(VERSION_HEADER).and_then(|value| value.to_str().ok()) == Some(expected.as_str())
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
    if !current_factory_protocol(request.headers()) {
        return error(
            StatusCode::UPGRADE_REQUIRED,
            ErrorCode::ProtocolMismatch,
            &format!("Factory protocol {PROTOCOL_VERSION} required; upgrade all components together"),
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

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/enrolled_desktop_can_supply_a_project_checkpoint_over_https.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/stateless_runner_registration_accepts_full_feature_set_without_downgrade.rs"));

/// Only the instance that holds the registration ID can release it, so a live
/// instance can never be displaced by a second one.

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
struct ContextQuery { before: Option<u64>, #[serde(default)] complete:bool }
async fn indexed_intent_context(
    State(app): State<App>, Path(ticket): Path<TicketId>, Query(query): Query<ContextQuery>,
    headers:HeaderMap,
) -> Response {
    if query.complete {
        if query.before.is_some() {return error(StatusCode::BAD_REQUEST,ErrorCode::InvalidRequest,"Complete Intent reads do not accept a cursor");}
        http_router::complete_intent(app.store,ticket,headers).await
    } else {
        db_call(RequestId::new(), move || app.store.intent_context(ticket,query.before)).await
    }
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
        let read = match app.store.desktop_view(&query) {
            Ok(value) => value, Err(error) => return db_error(error,RequestId::new()),
        };
        let mut snapshot = snapshot_value(&app,read.snapshot,true);
        snapshot.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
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
            factory_protocol::desktop_reads::encode_view_response(&response,&query.view)
        };
        match encoded {
            Ok(body) => {
                read_diagnostics::response(body.len(),false);
                return ([(axum::http::header::CONTENT_TYPE,"application/json")],body).into_response();
            },
            Err(factory_protocol::desktop_reads::ResponseEncodingError::TooLarge(bytes)) => {
                read_diagnostics::response(bytes,false);
                if !matches!(query.view.as_str(),""|"tasks")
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
        Err(snapshot_work::Error::Busy) => error(StatusCode::SERVICE_UNAVAILABLE,ErrorCode::Internal,"Desktop read capacity busy"),
        Err(snapshot_work::Error::Worker) => error(StatusCode::INTERNAL_SERVER_ERROR,ErrorCode::Internal,"Desktop read worker failed"),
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
        intent_line_counts: durable.intent_line_counts,
        session_activity_unix_ms: durable.session_activity_unix_ms,
        command_failed_unix_ms: durable.command_failed_unix_ms,
        editable_tasks: durable.editable_tasks,
        session_titles: durable.session_titles,
        intent_session_activity: durable.intent_session_activity,
        payloads_deferred: compact,
        session_closures: durable.session_closures,
        session_models: durable.session_models,
        execution_workspaces: durable.execution_workspaces,
        session_reasoning: durable.session_reasoning,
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
    snapshot.server_capabilities.push(INTENT_RUNNER_CAPABILITY.into());
    snapshot.server_capabilities.push(UNARCHIVE_CAPABILITY.into());
    snapshot.server_capabilities.push(INTENT_GRILL_ME_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::subagents::CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::FOLLOW_UP_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::DELETE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::EMPTY_DELETE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::ARCHIVE_CAPABILITY.into());
    snapshot.server_capabilities.push(factory_protocol::directs::DEFER_RELEASE_CAPABILITY.into());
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
