mod http_router;
pub use http_router::{router, router_with_model_gateway, router_with_shutdown};
mod runner_presence;
mod runner_registration;
mod runner_reports;
use runner_registration::*;
#[macro_use]
mod process_logging;
#[cfg(test)]
#[path = "../tests/unit/bundle_target.rs"]
mod bundle_target_tests;
pub mod database;
mod desktop_observations;
pub mod orchestration;
mod read_diagnostics;
pub mod sync_background;
mod sync_work;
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
pub mod background;
mod chat_tools;
mod checkpoint_routes;
mod compaction_routes;
mod desktop;
mod device_auth_cache;
mod direct_routes;
mod file_preview;
#[doc(hidden)]
pub mod git_http;
mod git_tag_routes;
mod input_purge_routes;
mod json_encoding;
mod knowledge_routes;
mod live;
mod main_delivery_routes;
mod mcp_probe;
mod mcp_routes;
pub mod model_gateway;
mod model_routes;
mod project_knowledge_tool;
mod project_sync_routes;
#[cfg(test)]
#[path = "../tests/unit/question_answer_encoding_tests.rs"]
mod question_answer_encoding_tests;
mod releases;
pub mod remote_mcp;
mod review_routes;
mod runner_background;
mod runner_diagnostics;
#[cfg(test)]
#[path = "../tests/unit/runner_registry_tests.rs"]
mod runner_registry_tests;
mod scheduler_routes;
mod settings_values;
mod skill_routes;
mod snapshot_work;
mod statistics_routes;
mod supervisor_routes;
mod sync_cli;
mod termination_routes;
mod work_routes;
use access::*;
use live::*;
use work_routes::*;

struct Entry {
    presence: runner_presence::Transport,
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
    checkout_verification:
        std::sync::Mutex<Option<project_sync_routes::PendingCheckoutVerification>>,
    sync_storage: std::sync::Mutex<Option<project_sync::RunnerStorage>>,
}
const SYNC_ACTIVITY_LEASE: std::time::Duration = factory_core::UNREACHABLE_AFTER;

impl Entry {
    fn connection(&self) -> ConnectionState {
        runner_connection(self.departed, self.seen.elapsed())
    }

    fn view(&self, id: RunnerId, overview: Option<&store::project_sync::Overview>) -> RunnerView {
        let connection = self.connection();
        let project_sync = overview
            .filter(|_| connection == ConnectionState::Online)
            .map(|overview| {
                let activity = self.sync_activity.lock().unwrap();
                overview.status(id, self.registered_unix_ms, |project, head| {
                    connection == ConnectionState::Online
                        && activity.iter().any(|(&(id, _), (seen, oid))| {
                            id == project && oid == head && seen.elapsed() < SYNC_ACTIVITY_LEASE
                        })
                })
            });
        RunnerView {
            instance_id: Some(self.input.instance_id),
            starting: self.presence.starting(),
            startup_error: self.presence.startup_error(),
            issues: self.issues.clone(),
            release_running: false,
            resources: self
                .resources
                .as_ref()
                .filter(|usage| {
                    connection == ConnectionState::Online
                        && unix_ms().saturating_sub(usage.captured_unix_ms) < RUNNER_LEASE_MS
                })
                .cloned(),
            project_sync_status: overview
                .map(|overview| {
                    let activity = self.sync_activity.lock().unwrap();
                    overview.projects(id, self.registered_unix_ms, |project, head| {
                        connection == ConnectionState::Online
                            && activity.iter().any(|(&(id, _), (seen, oid))| {
                                id == project && oid == head && seen.elapsed() < SYNC_ACTIVITY_LEASE
                            })
                    })
                })
                .unwrap_or_default(),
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
    if departed {
        ConnectionState::Unreachable
    } else {
        ConnectionState::from_age(age)
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/stateless_departed_runner_is_offline_even_with_a_fresh_heartbeat.rs"
));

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
    sync_cli: Arc<sync_cli::Hub>,
}

mod runner_queue;
mod work_wakeup;

fn invalid_request(message: &str) -> Response {
    error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, message)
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

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/stateless_runtime_routes_use_endpoint_authentication_not_device_credentials.rs"));

fn current_factory_protocol(headers: &HeaderMap) -> bool {
    let expected = PROTOCOL_VERSION.to_string();
    headers
        .get(VERSION_HEADER)
        .and_then(|value| value.to_str().ok())
        == Some(expected.as_str())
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
            &format!(
                "Factory protocol {PROTOCOL_VERSION} required; upgrade all components together"
            ),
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
    desktop::observe_client(
        &app,
        &principal,
        request.headers(),
        addresses.observed_client,
    )
    .await;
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
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/lib/support/enrolled_desktop_can_supply_a_project_checkpoint_over_https.rs"
));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/lib/support/stateless_runner_registration_accepts_full_feature_set_without_downgrade.rs"));

mod desktop_read_routes;
use desktop_read_routes::*;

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
        StoreError::DatabaseBug { code, .. } => {
            value_error = format!("Factory bug detected (PostgreSQL {code}); a software fix is required");
            (StatusCode::INTERNAL_SERVER_ERROR, ErrorCode::Internal, value_error.as_str(), None)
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
/// Read a value for further processing instead of immediately encoding a JSON response.
async fn db_read<T: Send + 'static>(
    read: impl FnOnce() -> Result<T, StoreError> + Send + 'static,
) -> Result<T, Response> {
    tokio::task::spawn_blocking(read)
        .await
        .unwrap_or(Err(StoreError::Internal))
        .map_err(|error| db_error(error, RequestId::new()))
}

async fn db_call<T, F>(request: RequestId, change: F) -> Response
where
    T: serde::Serialize + Send + 'static,
    F: FnOnce() -> Result<T, StoreError> + Send + 'static,
{
    let started = std::time::Instant::now();
    match tokio::task::spawn_blocking(move || {
        let _diagnostics = read_diagnostics::Request::new(std::any::type_name::<F>(), started);
        let value = change()?;
        let body = {
            let _serialization = read_diagnostics::span(read_diagnostics::Phase::Serialization);
            serde_json::to_vec(&value).map_err(|_| StoreError::Internal)?
        };
        read_diagnostics::response(body.len(), false);
        Ok::<_, StoreError>(body)
    })
    .await
    {
        Ok(Ok(body)) => (
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            body,
        )
            .into_response(),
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
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "New projects must be Factory-managed",
        );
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
        return error(
            StatusCode::FORBIDDEN,
            ErrorCode::Unauthorized,
            "Admin attestation required",
        );
    }
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid publication attestation",
        );
    };
    db_call(body.request_id, move || {
        app.store.reconcile_publication(id, body)
    })
    .await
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
