use crate::*;
use anyhow::{ensure, Context, Result};
use reqwest::{header, Client, StatusCode, Url};
use std::{fmt, time::Duration};
mod live;
mod report_stream;
mod snapshot_upload;
mod native_git;
mod command_changes;
mod queue_observation;
pub use queue_observation::QueueObservation;
pub use live::EventFeed;

async fn changed_sync_cursor<F, W>(after: RequestId, mut read: F) -> Result<RequestId, ClientError>
where F: FnMut() -> W, W: std::future::Future<Output=Result<RequestId, ClientError>> {
    loop {
        let cursor = read().await?;
        if cursor != after { return Ok(cursor); }
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/client/support/sync_event_keepalives_do_not_return_work_and_transport_errors_do_not_retry.rs"));

fn management_timeout(method:&str,path:&str)->Option<Duration> {
    let seconds=if method=="POST" && path.starts_with("/v1/model-settings/accesses/")
        && path.ends_with("/openai/oauth/complete") {310}
    else if method=="PUT" && path.starts_with("/v1/projects/") && path.ends_with("/mirror") {25}
    else if method=="POST" && path.starts_with("/v1/projects/") && path.ends_with("/merger/open") {30}
    else if method=="POST" && path.starts_with("/v1/projects/") && path.ends_with("/releases") {20}
    else {return None;};
    Some(Duration::from_secs(seconds))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/client/support/slow_merger_reads_do_not_change_runner_or_write_timeouts.rs"));

#[derive(Clone)]
pub struct FactoryClient {
    queue_wait_seconds:u8,
    http: Client,
    streams: Client,
    bundles: Client,
    base: String,
    ping_ms: std::sync::Arc<std::sync::atomic::AtomicU64>,
    gzip_reports: std::sync::Arc<std::sync::atomic::AtomicBool>,
    reports: std::sync::Arc<report_stream::Streams>,
    snapshot_uploads: snapshot_upload::Uploads,
    git_headers: std::sync::Arc<Vec<String>>,
    command_changes:command_changes::Changes,
    intent_documents:moka::sync::Cache<TicketId,(header::HeaderValue,
        std::sync::Arc<crate::desktop_reads::IntentDocument>,u32)>,
    queue_observer:Option<std::sync::Arc<dyn Fn(QueueObservation)+Send+Sync>>,
}

#[derive(Debug)]
pub enum ClientError {
    Transport(String),
    RequestTimeout,
    DesktopSnapshotTimeout,
    DesktopReadTooLarge,
    UnsupportedIntentState,
    Http {
        status: StatusCode,
        code: Option<ErrorCode>,
        current_revision: Option<Revision>,
        detail: Option<String>,
    },
    InvalidResponse,
}
impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(detail) => write!(f, "Factory transport failed: {detail}"),
            Self::RequestTimeout => write!(f, "Factory request timed out"),
            Self::DesktopSnapshotTimeout => write!(f, "Desktop snapshot timed out (15 s)"),
            Self::DesktopReadTooLarge => write!(f,"Scoped desktop response exceeds 200,000 bytes"),
            Self::UnsupportedIntentState => write!(f,
                "Factory und Client für eindeutige Intent-Zustände gemeinsam aktualisieren"),
            Self::Http {
                status,
                code,
                current_revision,
                detail,
            } => {
                write!(f, "Factory HTTP {status} ({code:?}); aktuelle Revision: {current_revision:?}")?;
                if let Some(detail) = detail { write!(f, "; {detail}")?; }
                Ok(())
            },
            Self::InvalidResponse => write!(f, "Ungueltige Factory-Antwort"),
        }
    }
}
impl std::error::Error for ClientError {}

impl ClientError {
    pub fn transient(&self) -> bool {
        match self {
            Self::Transport(_) | Self::RequestTimeout | Self::DesktopSnapshotTimeout=>true,
            Self::Http {status,..}=>status.is_server_error() || status.as_u16()==429,
            _=>false,
        }
    }

    fn request(error: reqwest::Error) -> Self {
        if error.is_timeout() { return Self::RequestTimeout; }
        // Never retain URL credentials, query strings or request headers.
        // Keep the entire underlying TLS/TCP/HTTP chain, not just reqwest's
        // generic "error sending request" or "error decoding response body".
        let error=error.without_url();
        let mut detail=error.to_string();
        let mut source=std::error::Error::source(&error);
        while let Some(cause)=source {
            detail.push_str(": ");
            detail.push_str(&cause.to_string());
            source=cause.source();
        }
        Self::Transport(crate::runner_diagnostics::redact(&detail))
    }

    /// A prepared deletion is an irreversible import fence, not temporary
    /// capacity contention. Retiring imports never acknowledges local deletion.
    pub fn session_purging(&self) -> bool {
        matches!(self, Self::Http { status: StatusCode::CONFLICT,
            code: Some(ErrorCode::SessionPurging), .. })
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/client/support/session_deletion_is_a_typed_import_fence_not_a_generic_conflict.rs"));

fn http_failure_detail(path: &str, error: Option<&ApiError>) -> String {
    // Never log a URL's query, userinfo, request body or authorization headers.
    // Keep diagnostics within a RunnerIssue even for a malformed peer reply.
    let detail = match error {
        Some(error) => format!("{path}: {}", error.message),
        None => format!("{path}: HTTP response contains no structured Factory error"),
    };
    if detail.len() <= 3072 { return detail; }
    let mut end = 3069;
    while !detail.is_char_boundary(end) { end -= 1; }
    format!("{}…", &detail[..end])
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/client/support/http_rejection_preserves_the_operation_and_server_reason_without_request_secrets.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/client/support/management_timeout_is_not_reported_as_an_unreachable_factory.rs"));

#[cfg(test)]
#[path = "../tests/unit/client/error_tests.rs"]
mod error_tests;

#[derive(Debug)]
pub struct RequestFailure {
    pub error: ClientError,
    pub message: Option<String>,
}
impl From<ClientError> for RequestFailure {
    fn from(error: ClientError) -> Self {
        Self {
            error,
            message: None,
        }
    }
}

mod requests_sync;
mod requests_desktop;
mod requests_execution;
mod requests_sessions;
mod requests_commands;
mod runner_presence;
pub use runner_presence::{RunnerPresence,PresenceError};

impl FactoryClient {
    /// Dedicated background queue consumers may wait; interactive reads stay immediate.
    pub fn waiting_for_work(&self,seconds:u8)->Self {
        let mut client=self.clone();
        client.queue_wait_seconds=seconds.min(20);
        client
    }

    async fn queue<T:serde::de::DeserializeOwned>(
        &self,path:String,registration:RegistrationId,
    )->Result<T,ClientError> {
        let http=if self.queue_wait_seconds>0 {&self.streams} else {&self.http};
        self.queue_request(http.get(format!("{}{path}",self.base)),registration).await
    }

    async fn queue_post<T:serde::de::DeserializeOwned>(
        &self,path:String,registration:RegistrationId,
    )->Result<T,ClientError> {
        let http=if self.queue_wait_seconds>0 {&self.streams} else {&self.http};
        self.queue_request(http.post(format!("{}{path}",self.base)),registration).await
    }

    async fn queue_request<T:serde::de::DeserializeOwned>(
        &self,request:reqwest::RequestBuilder,registration:RegistrationId,
    )->Result<T,ClientError> {
        let streaming=self.queue_wait_seconds>0;
        let request=if streaming {request.header(reqwest::header::ACCEPT,"text/event-stream")} else {request};
        let response=request
            .header(RUNNER_HEADER,registration.to_string())
            .query(&[("wait_seconds",self.queue_wait_seconds)])
            .timeout(Duration::from_secs(if streaming {3605} else {5})).send().await;
        if response.as_ref().is_ok_and(|r|r.status().is_success()
            && r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v|v.to_str().ok())
                .is_some_and(|v|v.split(';').next()==Some("text/event-stream"))) {
            self.observe_queue(QueueObservation::Connected);
            let value=live::queue_value(response.map_err(ClientError::request)?).await?;
            self.observe_queue(QueueObservation::Received);
            return Ok(value);
        }
        if streaming && response.as_ref().is_ok_and(|response| response.status().is_success()) {
            return Err(ClientError::InvalidResponse);
        }
        let value=Self::decode(response).await?;
        self.observe_queue(QueueObservation::Connected);
        self.observe_queue(QueueObservation::Received);
        Ok(value)
    }

    fn with_ping(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let ping = self.ping_ms.load(std::sync::atomic::Ordering::Relaxed);
        if ping == u64::MAX { request } else { request.header("x-factory-ping-ms", ping) }
    }

    fn record_ping(&self, started: std::time::Instant) {
        // HTTP request/response round trip, not ICMP or time since last contact.
        let elapsed = started.elapsed().as_millis().clamp(1, 60_000) as u64;
        self.ping_ms.store(elapsed, std::sync::atomic::Ordering::Relaxed);
    }

    async fn read_desktop_snapshot(&self, paged_intents: bool) -> Result<(Snapshot, Option<std::net::IpAddr>), ClientError> {
        let request = self.http.get(format!("{}/v1/desktop/snapshot", self.base));
        let request = if paged_intents { request.query(&[("paged_intents", true)]) } else { request };
        let response = request.timeout(Duration::from_secs(15)).send().await;
        if response.as_ref().is_err_and(reqwest::Error::is_timeout) {
            return Err(ClientError::DesktopSnapshotTimeout);
        }
        let peer = response.as_ref().ok()
            .and_then(reqwest::Response::remote_addr)
            .map(|addr| addr.ip());
        let snapshot = match response {
            Ok(response) if response.status().is_success() => response.json().await.map_err(|error| {
                if error.is_timeout() {
                    ClientError::DesktopSnapshotTimeout
                } else if error.is_body() {
                    ClientError::request(error)
                } else {
                    ClientError::InvalidResponse
                }
            })?,
            other => Self::decode(other).await?,
        };
        Ok((snapshot, peer))
    }

    async fn archive_view(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
        conversation: bool,
    ) -> Result<ArchiveWindow, ClientError> {
        let mut request = self
            .http
            .get(format!("{}/v1/commands/{id}/archive/window", self.base));
        if conversation {
            request = request.query(&[("conversation", true)]);
        }
        if let Some(after) = after {
            request = request.query(&[("after", after)]);
        }
        if let Some(before) = before {
            request = request.query(&[("before", before)]);
        }
        Self::decode(request.send().await).await
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    pub fn from_env(url: &str) -> Result<Self> {
        let token = match (std::env::var("FACTORY_TOKEN"), std::env::var_os("FACTORY_TOKEN_FILE")) {
            (Ok(_), Some(_)) => anyhow::bail!("Set only FACTORY_TOKEN or FACTORY_TOKEN_FILE"),
            (Ok(token), None) => token,
            (Err(_), Some(path)) => std::fs::read_to_string(path)
                .context("Cannot read FACTORY_TOKEN_FILE")?
                .trim_end_matches(['\n', '\r'])
                .to_string(),
            _ => anyhow::bail!("FACTORY_TOKEN or FACTORY_TOKEN_FILE required"),
        };
        Self::new(url, &token)
    }

    pub fn new(url: &str, token: &str) -> Result<Self> {
        Self::new_with_desktop_id(url, token, None)
    }

    /// Reuse an installation identity across Desktop restarts and reconnects.
    /// The server still scopes this claim to the authenticated principal.
    pub fn new_desktop(url: &str, token: &str, desktop_id: RequestId) -> Result<Self> {
        Self::new_with_desktop_id(url, token, Some(desktop_id))
    }

    fn new_with_desktop_id(url: &str, token: &str, desktop_id: Option<RequestId>) -> Result<Self> {
        let parsed = Url::parse(url)?;
        ensure!(
            parsed.username().is_empty()
                && parsed.password().is_none()
                && parsed.query().is_none()
                && parsed.fragment().is_none()
                && parsed.path() == "/",
            "Factory URL must be an origin without credentials"
        );
        ensure!(
            parsed.scheme() == "https"
                || (parsed.scheme() == "http"
                    && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))),
            "HTTP requires loopback (use an SSH tunnel)"
        );
        ensure!(
            token.len() >= 32,
            "FACTORY_TOKEN must contain at least 32 bytes"
        );
        let mut headers = header::HeaderMap::new();
        let mut auth = header::HeaderValue::from_str(&format!("Bearer {token}"))?;
        auth.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, auth);
        headers.insert(VERSION_HEADER, header::HeaderValue::from_str(&PROTOCOL_VERSION.to_string())?);
        headers.insert(
            "x-factory-client-id",
            header::HeaderValue::from_str(&desktop_id.unwrap_or_default().to_string())?,
        );
        let executable = std::env::current_exe().ok();
        let name = executable
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("");
        let kind = if desktop_id.is_some() {
            "desktop"
        } else {
            match name {
                "yoloforge-gui" => "desktop",
                "factory" | "yoloforge" => "cli",
                "factory-runner" => "runner",
                _ => "api",
            }
        };
        headers.insert(
            "x-factory-client-kind",
            header::HeaderValue::from_static(kind),
        );
        if matches!(kind, "desktop" | "cli" | "runner") {
            headers.insert("x-factory-client-os",
                header::HeaderValue::from_static(client_operating_system()));
            headers.insert("x-factory-client-version",
                header::HeaderValue::from_static(env!("CARGO_PKG_VERSION")));
        }
        let builder = || Client::builder()
                .default_headers(headers.clone())
                .no_proxy()
                // Stream requests override the total deadline, not the limit
                // for DNS/TCP/TLS establishment.
                .connect_timeout(Duration::from_secs(5))
                .redirect(reqwest::redirect::Policy::none());
        Ok(Self {
            queue_wait_seconds:0,
            command_changes:Default::default(),
            intent_documents:moka::sync::Cache::builder().max_capacity(32*1024*1024)
                .weigher(|_,entry:&(header::HeaderValue,std::sync::Arc<desktop_reads::IntentDocument>,u32)|entry.2)
                .build(),
            queue_observer:None,
            http: builder().timeout(Duration::from_secs(5)).build()?,
            // Presence sends keepalives every 30 s, queues every 10 s.
            // A silent stream must reconnect instead of waiting for its
            // one-hour/day total deadline; each successful read resets this.
            // Keep this separate from long-running non-streaming management.
            streams: builder().timeout(Duration::from_secs(5))
                .read_timeout(Duration::from_secs(75)).build()?,
            // No whole-request deadline: creating or uploading a full pack can take a while.
            bundles: builder().build()?,
            base: url.trim_end_matches('/').to_owned(),
            ping_ms: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            gzip_reports: Default::default(),
            reports: std::sync::Arc::new(report_stream::Streams::new(builder().http1_only().build()?)),
            snapshot_uploads: Default::default(),
            git_headers: std::sync::Arc::new(headers.iter().map(|(key,value)|
                format!("{}: {}",key.as_str(),value.to_str().expect("validated HTTP header"))).collect()),
        })
    }

    async fn decode<T: serde::de::DeserializeOwned>(
        response: Result<reqwest::Response, reqwest::Error>,
    ) -> Result<T, ClientError> {
        Self::decode_sized(response).await.map(|(value,_)|value)
    }

    async fn decode_sized<T: serde::de::DeserializeOwned>(
        response: Result<reqwest::Response, reqwest::Error>,
    ) -> Result<(T,usize), ClientError> {
        let response = response.map_err(ClientError::request)?;
        let status = response.status();
        if !status.is_success() {
            if status == reqwest::StatusCode::FORBIDDEN {
                // Paths identify the denied operation without exposing credentials or payloads.
                eprintln!("Factory access denied: {} (HTTP 403)", response.url().path());
            }
            let path = response.url().path().to_owned();
            let error = response.json::<ApiError>().await.ok();
            let current_revision = error.as_ref().and_then(|e| e.current_revision);
            let detail = Some(http_failure_detail(&path, error.as_ref()));
            let code = error.map(|e| e.code);
            return Err(ClientError::Http {
                status,
                code,
                current_revision,
                detail,
            });
        }
        // A lost response body is still a transport failure, even after the
        // server committed the request. Receipt-backed release reports must be
        // able to retry it. Only a fully received, invalid payload is permanent.
        let body = response.bytes().await.map_err(ClientError::request)?;
        serde_json::from_slice(&body).map(|value|(value,body.len())).map_err(|_| ClientError::InvalidResponse)
    }

    pub async fn snapshot(&self) -> Result<Snapshot, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/snapshot", self.base))
                .send()
                .await,
        )
        .await
    }
    /// Read-only runtime context scoped to a runner credential.
    pub async fn runner_snapshot(&self, runner: RunnerId) -> Result<Snapshot, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/snapshot", self.base)).send().await).await
    }
    /// Bounded presence candidates scoped to a runner credential.
    pub async fn runner_presence_candidates(&self, runner: RunnerId) -> Result<Vec<RunnerCommand>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/presence-candidates", self.base)).send().await).await
    }
    pub async fn command_execution_context(&self, id: CommandId) -> Result<CommandExecutionContext, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/commands/{id}/execution-context", self.base)).send().await).await
    }
    pub async fn hosting_candidates(&self, project: ProjectId, runner: RunnerId) -> Result<Vec<CommandId>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/projects/{project}/hosting-candidates/{runner}", self.base)).send().await).await
    }
    pub async fn list_projects(&self, before: Option<&str>) -> Result<desktop_reads::ResourceListPage, ClientError> {
        let mut req=self.http.get(format!("{}/v1/projects", self.base));
        if let Some(id)=before {req=req.query(&[("before",id)]);}
        Self::decode(req.send().await).await
    }
    pub async fn list_streams(&self, project: Option<ProjectId>, before: Option<&str>) -> Result<desktop_reads::ResourceListPage, ClientError> {
        let mut req = self.http.get(format!("{}/v1/streams", self.base));
        if let Some(p) = project { req = req.query(&[("project", p.to_string())]); }
        if let Some(id)=before {req=req.query(&[("before",id)]);}
        Self::decode(req.send().await).await
    }
    pub async fn list_commands(&self, stream: Option<StreamId>, before: Option<&str>) -> Result<desktop_reads::ResourceListPage, ClientError> {
        let mut req = self.http.get(format!("{}/v1/commands", self.base));
        if let Some(s) = stream { req = req.query(&[("stream", s.to_string())]); }
        if let Some(id)=before {req=req.query(&[("before",id)]);}
        Self::decode(req.send().await).await
    }
    pub async fn list_questions(&self, command: Option<CommandId>, before: Option<&str>) -> Result<desktop_reads::ResourceListPage, ClientError> {
        let mut req = self.http.get(format!("{}/v1/questions", self.base));
        if let Some(c) = command { req = req.query(&[("command", c.to_string())]); }
        if let Some(id)=before {req=req.query(&[("before",id)]);}
        Self::decode(req.send().await).await
    }
    pub async fn list_tickets(&self, project: Option<ProjectId>, before: Option<&str>) -> Result<desktop_reads::ResourceListPage, ClientError> {
        let mut req = self.http.get(format!("{}/v1/tickets", self.base));
        if let Some(p) = project { req = req.query(&[("project", p.to_string())]); }
        if let Some(id)=before {req=req.query(&[("before",id)]);}
        Self::decode(req.send().await).await
    }
    pub async fn create_project(&self, body: &CreateProject) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn create_ticket(&self, body: &CreateTicket) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/tickets", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn update_ticket(
        &self,
        id: TicketId,
        body: &UpdateTicket,
    ) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .patch(format!("{}/v1/tickets/{id}", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn events(&self, after: u64) -> Result<EventPage, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/events", self.base))
                .query(&[("after", after)])
                .send()
                .await,
        )
        .await
    }
    pub async fn register(&self, body: &RegisterRunner) -> Result<Registration, ClientError> {
        self.register_with_native_boot(body, None).await
    }
    pub async fn register_with_native_boot(
        &self, body: &RegisterRunner, native_boot: Option<&NativeRunnerBoot>,
    ) -> Result<Registration, ClientError> {
        self.register_with_workspace(body, native_boot, None).await
    }

    pub async fn enroll_runner(&self, runner: RunnerId, name: &str) -> Result<DeviceCredential, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/desktop/runners/{runner}/enroll", self.base))
            .json(&RunnerName { name: name.to_owned() }).send().await).await
    }

    pub async fn remove_runner(&self, runner: RunnerId) -> Result<(), ClientError> {
        Self::decode(self.http.delete(format!("{}/v1/desktop/runners/{runner}", self.base)).send().await).await
    }

    pub async fn register_with_workspace(
        &self, body: &RegisterRunner, native_boot: Option<&NativeRunnerBoot>, workspace: Option<&std::path::Path>,
    ) -> Result<Registration, ClientError> {
        self.register_successor(body,native_boot,workspace,None).await
    }
    pub async fn register_successor(
        &self, body:&RegisterRunner,native_boot:Option<&NativeRunnerBoot>,workspace:Option<&std::path::Path>,
        previous:Option<RegistrationId>,
    )->Result<Registration,ClientError> {
        let mut request = self.http.post(format!("{}/v1/runners/register", self.base)).json(body);
        if let Some(previous)=previous {request=request.header(RUNNER_HEADER,previous.to_string());}
        if let Some(boot) = native_boot {
            request = request.header(NATIVE_RUNNER_BOOT_HEADER, format!("{}:{}", boot.machine, boot.boot));
        }
        // Quote the workspace path to escape control bytes in the header.
        if let Some(path) = workspace.and_then(|path| path.to_str()).filter(|path| path.len() <= 2048) {
            if let Ok(value) = serde_json::to_string(path) {
                request = request.header(RUNNER_WORKSPACE_HEADER, value);
            }
        }
        let response=request.send().await.map_err(ClientError::request)?;
        let gzip=response.headers().get(header::ACCEPT_ENCODING).is_some_and(|v|v=="gzip");
        let reports=response.headers().get(REPORT_STREAM_HEADER).is_some_and(|v|v=="1");
        let registration=Self::decode(Ok(response)).await?;
        self.reports.enable(reports);
        self.gzip_reports.store(gzip,std::sync::atomic::Ordering::Relaxed);
        Ok(registration)
    }
    /// Releases this instance's registration on shutdown.
    pub async fn depart(&self, id: RunnerId, registration: RegistrationId) -> Result<(), ClientError> {
        let response = self.http.delete(format!("{}/v1/runners/{id}/registrations/{registration}", self.base))
            .timeout(Duration::from_secs(2)).send().await.map_err(ClientError::request)?;
        let status = response.status();
        if status.is_success() { Ok(()) } else { Err(ClientError::Http { status, code: None, current_revision: None, detail: None }) }
    }
    pub async fn heartbeat(
        &self,
        id: RunnerId,
        body: &Heartbeat,
    ) -> Result<Registration, ClientError> {
        let started = std::time::Instant::now();
        let result = Self::decode(
            self.with_ping(self.http
                .post(format!("{}/v1/runners/{id}/heartbeat", self.base))
                .timeout(Duration::from_secs(15))
                .json(body))
                .send()
                .await,
        )
        .await;
        if result.is_ok() { self.record_ping(started); }
        result
    }
}

/// Check compatibility before deserializing newer required row fields. An old
/// server must produce an upgrade instruction, not a misleading JSON failure.
pub(crate) fn validate_intent_state_envelope(body:&[u8])->Result<(),ClientError> {
    #[derive(serde::Deserialize)]
    struct StateHeader {
        status:String,
        state_changed_unix_ms:Option<u64>,
    }
    #[derive(serde::Deserialize)]
    struct SnapshotHeader {
        #[serde(default)]
        server_capabilities:Vec<String>,
        #[serde(default)]
        tickets:Vec<StateHeader>,
        #[serde(default)]
        intent_archive_context:Vec<StateHeader>,
    }
    #[derive(serde::Deserialize)]
    struct Envelope {
        snapshot:SnapshotHeader,
        #[serde(default)]
        rows:Vec<StateHeader>,
    }
    let envelope:Envelope=serde_json::from_slice(body).map_err(|_|ClientError::InvalidResponse)?;
    if !envelope.snapshot.server_capabilities.iter().any(|c|c==INTENT_STATE_CAPABILITY)
        || envelope.rows.iter().chain(&envelope.snapshot.tickets)
            .chain(&envelope.snapshot.intent_archive_context)
            .any(|row|TicketState::parse(&row.status).is_none() || row.state_changed_unix_ms.is_none()) {
        return Err(ClientError::UnsupportedIntentState);
    }
    Ok(())
}
mod checkout_sync;
