use crate::*;
use anyhow::{ensure, Context, Result};
use reqwest::{header, Client, StatusCode, Url};
use std::{env, fmt, time::Duration};
mod live;
mod snapshot_upload;
pub use live::EventFeed;

async fn changed_sync_cursor<F, W>(after: RequestId, mut read: F) -> Result<RequestId, ClientError>
where F: FnMut() -> W, W: std::future::Future<Output=Result<RequestId, ClientError>> {
    loop {
        let cursor = read().await?;
        if cursor != after { return Ok(cursor); }
    }
}

#[tokio::test]
async fn sync_event_keepalives_do_not_return_work_and_transport_errors_do_not_retry() {
    let before=RequestId::new();
    let changed=RequestId::new();
    let mut replies=std::collections::VecDeque::from([Ok(before),Ok(before),Ok(changed)]);
    assert_eq!(changed_sync_cursor(before, || std::future::ready(replies.pop_front().unwrap())).await.unwrap(),changed);
    assert!(replies.is_empty());
    let mut calls=0;
    assert!(matches!(changed_sync_cursor(before, || {
        calls+=1;
        std::future::ready(Err(ClientError::Transport))
    }).await,Err(ClientError::Transport)));
    assert_eq!(calls,1);
}

fn management_timeout(method:&str,path:&str)->Option<Duration> {
    let seconds=if method=="POST" && path.starts_with("/v1/model-settings/accesses/")
        && path.ends_with("/openai/oauth/complete") {310}
    else if method=="PUT" && path.starts_with("/v1/projects/") && path.ends_with("/mirror") {25}
    else if method=="POST" && path.starts_with("/v1/projects/") && path.ends_with("/merger/open") {30}
    else if method=="POST" && path.starts_with("/v1/projects/") && path.ends_with("/releases") {20}
    else {return None;};
    Some(Duration::from_secs(seconds))
}

#[test]
fn slow_merger_reads_do_not_change_runner_or_write_timeouts() {
    assert_eq!(management_timeout("POST","/v1/projects/p/merger/open"),Some(Duration::from_secs(30)));
    assert_eq!(management_timeout("POST","/v1/projects/p/merger/prompt"),None);
    assert_eq!(management_timeout("POST","/v1/runners/r/heartbeat"),None);
    assert_eq!(management_timeout("POST","/v1/projects/p/releases"),Some(Duration::from_secs(20)));
    assert_eq!(management_timeout("GET","/v1/projects/p/releases"),None);
    assert_eq!(management_timeout("PUT","/v1/projects/p/mirror"),Some(Duration::from_secs(25)));
    assert_eq!(management_timeout("POST","/v1/model-settings/accesses/a/openai/oauth/complete"),Some(Duration::from_secs(310)));
}

#[derive(Clone)]
pub struct FactoryClient {
    http: Client,
    bundles: Client,
    base: String,
    ping_ms: std::sync::Arc<std::sync::atomic::AtomicU64>,
    snapshot_uploads: snapshot_upload::Uploads,
}

#[derive(Debug)]
pub enum ClientError {
    Transport,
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
            Self::Transport => write!(f, "Factory nicht erreichbar"),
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
    /// A prepared deletion is an irreversible import fence, not temporary
    /// capacity contention. Retiring imports never acknowledges local deletion.
    pub fn session_purging(&self) -> bool {
        matches!(self, Self::Http { status: StatusCode::CONFLICT,
            code: Some(ErrorCode::SessionPurging), .. })
    }
}

#[test]
fn session_deletion_is_a_typed_import_fence_not_a_generic_conflict() {
    for code in [ErrorCode::SessionPurging,ErrorCode::WorkBusy,ErrorCode::WorkConflict,
        ErrorCode::WorkOwnershipChanged,ErrorCode::WorkTransitionRejected,ErrorCode::RegistrationExpired] {
        let expected=code==ErrorCode::SessionPurging;
        let error=ClientError::Http {status:StatusCode::CONFLICT,code:Some(code),
            current_revision:None,detail:None};
        assert_eq!(error.session_purging(),expected);
    }
    let response:ApiError=serde_json::from_value(serde_json::json!({
        "code":"session_purging","message":"Session deletion is prepared",
        "request_id":factory_core::RequestId::new()
    })).unwrap();
    assert_eq!(response.code,ErrorCode::SessionPurging);
    assert!(!ClientError::RequestTimeout.session_purging());
}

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

#[tokio::test]
async fn http_rejection_preserves_the_operation_and_server_reason_without_request_secrets() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/runners/runner/commands/command/observe?private=not-for-logs",
        listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut request = [0; 4096];
        stream.read(&mut request).unwrap();
        let body = serde_json::to_string(&ApiError {
            code: ErrorCode::WorkConflict,
            message: "Command is already succeeded; reconcile current command state".into(),
            request_id: RequestId::new(), current_revision: None,
        }).unwrap();
        write!(stream, "HTTP/1.1 409 Conflict\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    });
    let response = reqwest::Client::new().post(url).bearer_auth("private-token")
        .body("private-request-body").send().await;
    let error = FactoryClient::decode::<serde_json::Value>(response).await.unwrap_err();
    assert!(matches!(error, ClientError::Http { code: Some(ErrorCode::WorkConflict), .. }));
    let text = error.to_string();
    assert!(text.contains("/commands/command/observe"));
    assert!(text.contains("Command is already succeeded"));
    for secret in ["not-for-logs", "private-token", "private-request-body", "?private="] {
        assert!(!text.contains(secret));
    }
    let large = ApiError { code: ErrorCode::WorkConflict, message: "界".repeat(4096),
        request_id: RequestId::new(), current_revision: None };
    let bounded = http_failure_detail("/operation", Some(&large));
    assert!(bounded.len() <= 3072);
    assert!(bounded.ends_with('…'));
    server.join().unwrap();
}

fn runner_error_code(path: &str, error: ApiError) -> ErrorCode {
    // Older factories used the resource-not-found code for an absent runner
    // lease. Preserve that wire compatibility without treating missing commands
    // or routes as registration loss.
    if path.starts_with("/v1/runners/") && error.code == ErrorCode::NotFound
        && error.message == "Runner must register" {
        ErrorCode::RegistrationExpired
    } else {
        error.code
    }
}

#[test]
fn missing_runner_lease_is_distinct_from_missing_commands_and_routes() {
    let path = "/v1/runners/runner/commands/command/result";
    let error = |message: &str| ApiError {
        code: ErrorCode::NotFound, message: message.into(),
        request_id: RequestId::new(), current_revision: None,
    };
    assert_eq!(runner_error_code(path, error("Runner must register")), ErrorCode::RegistrationExpired);
    for message in ["Command not found", "Route not found"] {
        assert_eq!(runner_error_code(path, error(message)), ErrorCode::NotFound);
    }
    assert_eq!(runner_error_code("/v1/projects/project", error("Runner must register")), ErrorCode::NotFound);
}

#[tokio::test]
async fn management_timeout_is_not_reported_as_an_unreachable_factory() {
    // Keep an HTTP connection open without answering; no Factory service or DB.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let client = FactoryClient {
        http: Client::builder().no_proxy().timeout(Duration::from_millis(30)).build().unwrap(),
        bundles: Client::new(),
        base: format!("http://{}", listener.local_addr().unwrap()),
        ping_ms: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
        snapshot_uploads: Default::default(),
    };
    let failure = client.management_request_detailed(
        "GET", "/v1/tasks/test/agent-log/orchestrator", &serde_json::Value::Null,
    ).await.unwrap_err();
    assert!(matches!(failure.error, ClientError::RequestTimeout), "{failure:?}");
    assert!(!failure.error.to_string().contains("nicht erreichbar"));
}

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

impl FactoryClient {
    pub async fn poll_runner_diagnostics(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<runner_diagnostics::Job>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/diagnostics", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(25)).send().await).await
    }

    pub async fn report_runner_diagnostics(&self, runner: RunnerId, registration: RegistrationId, id: RequestId, page: &runner_diagnostics::Page) -> Result<bool, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/diagnostics/{id}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(page).send().await).await
    }

    pub async fn file_preview(&self, command: CommandId, request: &file_preview::Request) -> Result<file_preview::Preview, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/commands/{command}/file-preview", self.base))
            .timeout(Duration::from_secs(12)).json(request).send().await).await
    }

    pub async fn poll_file_preview(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<file_preview::Job>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/file-preview", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(25)).send().await).await
    }

    pub async fn report_file_preview(&self, runner: RunnerId, registration: RegistrationId, id: RequestId, preview: &file_preview::Preview) -> Result<bool, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/file-preview/{id}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(preview).send().await).await
    }
    pub async fn pending_direct_discard(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<crate::directs::DirectWorktreeDiscard>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/direct-discard",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }
    pub async fn report_direct_discard(&self, runner: RunnerId, registration: RegistrationId, request: RequestId, complete: bool) -> Result<bool, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/direct-discard/{request}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(&complete).send().await).await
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

    pub async fn desktop_presence(&self) -> Result<DesktopPresence, ClientError> {
        let started = std::time::Instant::now();
        let result = Self::decode(self.with_ping(
            self.http.get(format!("{}/v1/desktop/presence", self.base)))
            .send().await).await;
        if result.is_ok() { self.record_ping(started); }
        result
    }

    pub async fn runner_work_status(&self, runner: RunnerId) -> Result<RunnerWorkStatus, ClientError> {
        let status:RunnerWorkStatus=Self::decode(self.http.get(format!("{}/v1/desktop/runners/{runner}/work-status",self.base))
            .send().await).await?;
        if status.runner_id!=runner { return Err(ClientError::InvalidResponse); }
        Ok(status)
    }

    pub async fn sync_projects(&self, runner: RunnerId, reg: RegistrationId) -> Result<Vec<project_sync::Project>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/project-sync", self.base))
            .header(RUNNER_HEADER, reg.to_string()).send().await).await
    }

    /// Transport keepalives return the same cursor. They never represent work.
    pub async fn sync_event(&self, after: Option<RequestId>,
        runner: Option<(RunnerId, RegistrationId)>) -> Result<RequestId, ClientError> {
        let path = runner.map_or_else(||"/v1/sync-events".to_owned(),
            |(id, _)|format!("/v1/runners/{id}/sync-events"));
        let mut request = self.http.get(format!("{}{path}",self.base)).timeout(Duration::from_secs(25));
        if let Some(after) = after { request = request.query(&[("after",after.to_string())]); }
        if let Some((_, registration)) = runner { request = request.header(RUNNER_HEADER, registration.to_string()); }
        Self::decode(request.send().await).await
    }

    pub async fn wait_sync_event(&self, after: RequestId,
        runner: Option<(RunnerId, RegistrationId)>) -> Result<RequestId, ClientError> {
        changed_sync_cursor(after, ||self.sync_event(Some(after),runner)).await
    }
    pub async fn main_delivery(&self, runner: RunnerId, reg: RegistrationId) -> Result<Option<project_sync::MainDelivery>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/main-delivery",self.base))
            .header(RUNNER_HEADER,reg.to_string()).send().await).await
    }
    pub async fn main_delivery_receipt(&self,runner: RunnerId,reg: RegistrationId,request: RequestId,
        receipt: &project_sync::MainDeliveryReceipt) -> Result<(),ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/main-delivery/{request}",self.base))
            .header(RUNNER_HEADER,reg.to_string()).json(receipt).send().await).await
    }
    pub async fn checkout_verification(&self, runner: RunnerId, reg: RegistrationId) -> Result<Option<project_sync::CheckoutVerification>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/checkout-verification", self.base))
            .header(RUNNER_HEADER, reg.to_string()).send().await).await
    }
    pub async fn report_sync_storage(&self, runner: RunnerId, reg: RegistrationId, storage: &project_sync::RunnerStorage) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/sync-storage", self.base))
            .header(RUNNER_HEADER, reg.to_string()).json(storage).send().await).await
    }
    pub async fn finish_checkout_verification(&self, runner: RunnerId, reg: RegistrationId, result: &project_sync::CheckoutVerificationResult) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/checkout-verification", self.base))
            .header(RUNNER_HEADER, reg.to_string()).json(result).send().await).await
    }
    pub async fn submit_integration<T: Serialize + ?Sized>(&self, path: &str, registration: Option<RegistrationId>,
        input: &T, bundle: &std::path::Path) -> Result<project_sync::Integration, ClientError> {
        let file = tokio::fs::File::open(bundle).await.map_err(|_| ClientError::InvalidResponse)?;
        let len = file.metadata().await.map_err(|_| ClientError::InvalidResponse)?.len();
        let mut request = self.bundles.put(format!("{}{path}", self.base)).query(input);
        if let Some(registration) = registration { request = request.header(RUNNER_HEADER, registration.to_string()); }
        Self::decode(request.header(header::CONTENT_LENGTH, len).body(file).send().await).await
    }
    pub async fn sync_offer(&self, runner: RunnerId, id: ProjectId, input: &project_sync::Input, path: Option<&std::path::Path>) -> Result<project_sync::State> {
        let request = self.bundles.put(format!("{}/v1/runners/{runner}/project-sync/{id}", self.base))
            .header(RUNNER_HEADER, input.registration.to_string()).query(input);
        let request = if let Some(path) = path {
            let file = tokio::fs::File::open(path).await?;
            request.header(header::CONTENT_LENGTH, file.metadata().await?.len()).body(file)
        } else {
            request.body("")
        };
        Ok(Self::decode(request.send().await).await?)
    }
    pub async fn sync_bundle(&self, runner: RunnerId, reg: RegistrationId, id: ProjectId, input: &project_sync::Download, path: &std::path::Path) -> Result<()> {
        use tokio::io::AsyncWriteExt;

        let mut response = self.bundles.get(format!("{}/v1/runners/{runner}/project-sync/{id}", self.base))
            .header(RUNNER_HEADER, reg.to_string()).query(input).send().await?.error_for_status()?;
        let mut file = tokio::fs::File::create_new(path).await?;
        while let Some(chunk) = tokio::time::timeout(Duration::from_secs(60), response.chunk()).await?? {
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(())
    }
    pub async fn local_sync_bundle(&self, project: ProjectId, input: &project_sync::Download, path: &std::path::Path) -> Result<()> {
        use tokio::io::AsyncWriteExt;
        let mut response=self.bundles.get(format!("{}/v1/projects/{project}/local-sync/bundle",self.base))
            .query(input).send().await?.error_for_status()?;
        let mut file=tokio::fs::File::create_new(path).await?;
        let mut size=0u64;
        while let Some(chunk)=tokio::time::timeout(Duration::from_secs(60),response.chunk()).await?? {
            size+=chunk.len() as u64;
            ensure!(size<=512*1024*1024,"Factory bundle exceeds 512 MiB");
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(())
    }
    pub async fn sync_ack(&self, runner: RunnerId, id: ProjectId, input: &project_sync::Input) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/project-sync/{id}", self.base))
            .header(RUNNER_HEADER, input.registration.to_string()).json(input).send().await).await
    }

    pub async fn complete_sync_repair(&self, runner: RunnerId, reg: RegistrationId, id: ProjectId,
        input: &project_sync::RepairReceipt,
    ) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/sync/{id}/repair", self.base))
            .header(RUNNER_HEADER, reg.to_string()).json(input).send().await).await
    }

    pub async fn request_sync_repair(&self, id: ProjectId, input: &project_sync::Repair) -> Result<project_sync::State, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/projects/{id}/sync-repair", self.base))
            .json(input).send().await).await
    }
    pub async fn sync_activity(&self, runner: RunnerId, reg: RegistrationId, id: ProjectId, input: &project_sync::Activity) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/project-sync/{id}/activity", self.base))
            .header(RUNNER_HEADER, reg.to_string()).timeout(Duration::from_secs(1))
            .json(input).send().await).await
    }
    pub async fn release_checkouts(&self, runner: RunnerId, registration: RegistrationId) -> Result<Vec<releases::Checkout>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/releases/checkouts", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(4)).send().await).await
    }

    pub async fn next_project_check(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<crate::project_checks::Job>,ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/validations/next",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn project_check_runs(&self,project:ProjectId) -> Result<Vec<crate::project_checks::Run>,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/projects/{project}/validations",self.base)).send().await).await
    }

    pub async fn runner_project_check_runs(&self,runner:RunnerId,registration:RegistrationId,command:CommandId)
        -> Result<Vec<crate::project_checks::Run>,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/commands/{command}/validations",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn update_project_check(&self, runner: RunnerId, registration: RegistrationId,id: RequestId,
        input: &crate::project_checks::Update) -> Result<bool,ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/validations/{id}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).timeout(Duration::from_secs(5)).json(input).send().await).await
    }

    pub async fn engineer_publication(&self, runner: RunnerId, registration: RegistrationId,project: ProjectId) -> Result<Option<CommandId>,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/project-engineer/{project}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn publish_engineer(&self,runner:RunnerId,registration:RegistrationId,project:ProjectId,
        input:&crate::project_checks::Publish,bundle:&std::path::Path) -> Result<(),ClientError> {
        let file=tokio::fs::File::open(bundle).await.map_err(|_|ClientError::InvalidResponse)?;
        let len=file.metadata().await.map_err(|_|ClientError::InvalidResponse)?.len();
        Self::decode(self.bundles.put(format!("{}/v1/runners/{runner}/project-engineer/{project}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).query(input)
            .header(header::CONTENT_LENGTH,len).body(file).send().await).await
    }

    pub async fn engineer_publication_for_checkout(&self, runner: RunnerId, registration: RegistrationId,
        checkout:&releases::Checkout) -> Result<Option<CommandId>,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/project-engineer/{}",self.base,checkout.project))
            .header(RUNNER_HEADER,registration.to_string())
            .query(&crate::project_checks::PublicationSource {path:Some(checkout.path.clone()),branch:Some(checkout.branch.clone())})
            .send().await).await
    }

    pub async fn engineer_publication_error(&self,runner:RunnerId,registration:RegistrationId,project:ProjectId,
        input:&crate::project_checks::PublicationError) -> Result<(),ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/project-engineer/{project}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(input).send().await).await
    }

    pub async fn listen_for_release(&self, runner: RunnerId, registration: RegistrationId, observations: &[releases::Observation]) -> Result<Option<releases::Job>, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/releases/listen", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(5)).json(observations).send().await).await
    }

    pub async fn update_release(&self, runner: RunnerId, registration: RegistrationId, id: RequestId, update: &releases::Update) -> Result<releases::Directive, ClientError> {
        // Progress reports share the runner's 30-second bounded retry window.
        // Allow a busy build host time to respond without losing the lease.
        let timeout = if update.finish == Some(releases::Status::Succeeded) { 25 } else { 8 };
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/releases/{id}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(timeout)).json(update).send().await).await
    }

    /// Bidirectional, event-driven tag sync, including tag-only changes at an
    /// unchanged main. Never fetch an external remote or modify working files.
    pub async fn sync_git_tags(&self, project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>, repo: &std::path::Path,
        git: factory_platform::git_tags::Git) -> Result<project_sync::TagSync> {
        use factory_platform::git_tags as tags;
        use tokio::io::AsyncWriteExt;
        let endpoint=match runner {
            Some((runner,_))=>format!("{}/v1/runners/{runner}/sync/{project}/git-tags",self.base),
            None=>format!("{}/v1/projects/{project}/git-tags",self.base),
        };
        let request=|method| {
            let request=self.bundles.request(method,&endpoint);
            match runner {Some((_,reg))=>request.header(RUNNER_HEADER,reg.to_string()),None=>request}
        };
        let mut remote:project_sync::TagState=match Self::decode(request(reqwest::Method::GET).send().await).await {
            Ok(state)=>state,
            Err(ClientError::Http {status:StatusCode::NOT_FOUND,code:None|Some(ErrorCode::NotFound),..})=>
                return Ok(project_sync::TagSync::Unsupported),
            Err(error)=>return Err(error.into()),
        };
        let path=repo.to_path_buf();
        let local=tokio::task::spawn_blocking(move ||tags::list(&path,git)).await??;
        let outgoing=tags::additions(&local,&remote.tags)?;
        // Check both directions before writing any tags.
        tags::additions(&remote.tags,&local)?;
        if !outgoing.is_empty() {
            let missing:tags::Tags=Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await).await?;
            if !missing.is_empty() {
                let path=repo.to_path_buf();
                let base=remote.head.clone();
                let (_directory,bundle)=tokio::task::spawn_blocking(move ||tags::bundle(&path,&missing,Some(&base),git)).await??;
                let file=tokio::fs::File::open(&bundle).await?;
                remote=Self::decode(request(reqwest::Method::PUT)
                    .header(header::CONTENT_LENGTH,file.metadata().await?.len()).body(file).send().await).await?;
            }
        }
        let incoming=tags::additions(&remote.tags,&local)?;
        let path=repo.to_path_buf();
        let wanted=incoming.clone();
        let known=tokio::task::spawn_blocking(move || -> Result<tags::Tags> {
            let available=tags::available(&path,&wanted,git);
            tags::publish(&path,&available,git)?;
            Ok(available)
        }).await??;
        let incoming=tags::additions(&incoming,&known)?;
        if !incoming.is_empty() {
            let directory=tempfile::tempdir()?;
            let bundle=directory.path().join("tags.bundle");
            let path=repo.to_path_buf();
            let base=remote.head.clone();
            let from=tokio::task::spawn_blocking(move ||git(&path,&["cat-file","-e",&base]).ok().map(|_|base)).await?;
            let selected=project_sync::TagDownload {tags:incoming.clone(),from};
            let mut response=request(reqwest::Method::POST).json(&selected).send().await?.error_for_status()?;
            let mut file=tokio::fs::File::create_new(&bundle).await?;
            let mut size=0u64;
            while let Some(chunk)=tokio::time::timeout(Duration::from_secs(60),response.chunk()).await?? {
                size+=chunk.len() as u64;
                ensure!(size<=512*1024*1024,"Factory tag bundle exceeds 512 MiB");
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
            drop(file);
            let path=repo.to_path_buf();
            tokio::task::spawn_blocking(move || -> Result<()> {
                let _directory=directory;
                let tags=tags::ingest(&path,&bundle,Some(&incoming),git)?;
                tags::publish(&path,&tags,git)
            }).await??;
        }
        Ok(project_sync::TagSync::Complete)
    }

    /// One-way release-result transport. A retained release checkout must never
    /// import newer project tags or return unrelated inherited/partial tags.
    pub async fn return_git_tags(&self,project:ProjectId,runner:RunnerId,registration:RegistrationId,
        repo:&std::path::Path,selected:factory_platform::git_tags::Tags,
        git:factory_platform::git_tags::Git)->Result<project_sync::TagSync> {
        use factory_platform::git_tags as tags;
        if selected.is_empty() {return Ok(project_sync::TagSync::Complete);}
        let endpoint=format!("{}/v1/runners/{runner}/sync/{project}/git-tags",self.base);
        let request=|method|self.bundles.request(method,&endpoint).header(RUNNER_HEADER,registration.to_string());
        let remote:project_sync::TagState=match Self::decode(request(reqwest::Method::GET).send().await).await {
            Ok(state)=>state,
            Err(ClientError::Http {status:StatusCode::NOT_FOUND,code:None|Some(ErrorCode::NotFound),..})=>
                return Ok(project_sync::TagSync::Unsupported),
            Err(error)=>return Err(error.into()),
        };
        let outgoing=tags::additions(&selected,&remote.tags)?;
        if !outgoing.is_empty() {
            let missing:tags::Tags=Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await).await?;
            ensure!(missing.iter().all(|(name,oid)|outgoing.get(name)==Some(oid)),
                "Factory requested tags outside the release result");
            if !missing.is_empty() {
                let path=repo.to_path_buf();
                let (_directory,bundle)=tokio::task::spawn_blocking(move ||
                    tags::bundle(&path,&missing,Some(&remote.head),git)).await??;
                let file=tokio::fs::File::open(&bundle).await?;
                let receipt:project_sync::TagState=Self::decode(request(reqwest::Method::PUT)
                    .header(header::CONTENT_LENGTH,file.metadata().await?.len()).body(file).send().await).await?;
                ensure!(selected.iter().all(|(name,oid)|receipt.tags.get(name)==Some(oid)),
                    "Factory release tag receipt missing");
            }
        }
        Ok(project_sync::TagSync::Complete)
    }

    pub async fn pending_release_returns(&self, runner: RunnerId, registration: RegistrationId)
        -> Result<Vec<releases::ReturnJob>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/releases/returns",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn return_release(&self, runner: RunnerId, registration: RegistrationId, release: RequestId,
        input: &releases::ReturnCommit, bundle: Option<&std::path::Path>) -> Result<releases::ReturnReceipt, ClientError> {
        let request=self.bundles.put(format!("{}/v1/runners/{runner}/releases/{release}/return",self.base))
            .header(RUNNER_HEADER,registration.to_string()).query(input);
        let request=if let Some(bundle)=bundle {
            let file=tokio::fs::File::open(bundle).await.map_err(|_|ClientError::InvalidResponse)?;
            let len=file.metadata().await.map_err(|_|ClientError::InvalidResponse)?.len();
            request.header(header::CONTENT_LENGTH,len).body(file)
        } else {request.body("")};
        Self::decode(request.send().await).await
    }

    pub async fn release_return_failure(&self, runner: RunnerId, registration: RegistrationId, release: RequestId,
        input: &releases::ReturnFailure) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/releases/{release}/return",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(input).send().await).await
    }
    pub async fn factory_skill_bundle(
        &self, runner: RunnerId, registration: RegistrationId, command: CommandId, skill: &FactorySkillRef,
    ) -> Result<skills::FactorySkillBundle, ClientError> {
        if !skill.is_valid() { return Err(ClientError::InvalidResponse); }
        let bundle: skills::FactorySkillBundle = Self::decode(self.http.get(format!(
            "{}/v1/runners/{runner}/commands/{command}/skills/{}/{}",self.base,skill.id,skill.version))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await?;
        if bundle.reference != *skill || !skills::valid_skill_files(&bundle.files) {
            return Err(ClientError::InvalidResponse);
        }
        Ok(bundle)
    }

    pub async fn project_knowledge_grant(&self, runner: RunnerId, registration: RegistrationId,
        command: CommandId) -> Result<Option<project_knowledge::Grant>, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{command}/project-knowledge-grant",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn values_grant(&self, runner: RunnerId, registration: RegistrationId, command: CommandId)
        -> Result<Option<settings_values::RunGrant>, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{command}/values-grant",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn take_local_mcp_probe(
        &self, runner: RunnerId, registration: RegistrationId,
    ) -> Result<Option<mcp::LocalMcpProbe>, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/mcp-tests/take", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn finish_local_mcp_probe(
        &self, runner: RunnerId, registration: RegistrationId, result: &mcp::LocalMcpProbeView,
    ) -> Result<mcp::LocalMcpProbeView, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/mcp-tests", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(result).send().await).await
    }

    pub async fn remote_mcp_lease(
        &self, runner: RunnerId, registration: RegistrationId, command: CommandId, id: &str,
    ) -> Result<(String, String), ClientError> {
        if !valid_repo_skill_id(id) {
            return Err(ClientError::InvalidResponse);
        }
        let lease: mcp::RemoteMcpLease = Self::decode(
            self.http.get(format!("{}/v1/runners/{runner}/commands/{command}/mcp/{id}", self.base))
                .header(RUNNER_HEADER, registration.to_string()).send().await,
        ).await?;
        if lease.path != format!("/mcp-runtime/{runner}/{command}/{id}")
            || lease.token.len() != 64 || !lease.token.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(ClientError::InvalidResponse);
        }
        Ok((format!("{}{}", self.base, lease.path), lease.token))
    }

    pub async fn desktop_snapshot(&self) -> Result<Snapshot, ClientError> {
        self.desktop_snapshot_with_peer().await.map(|(snapshot, _)| snapshot)
    }

    /// The HTTP peer address, not the server's address behind a proxy or tunnel.
    pub async fn desktop_snapshot_with_peer(
        &self,
    ) -> Result<(Snapshot, Option<std::net::IpAddr>), ClientError> {
        self.read_desktop_snapshot(false).await
    }

    pub async fn paged_desktop_snapshot(&self) -> Result<(Snapshot, Option<std::net::IpAddr>), ClientError> {
        self.read_desktop_snapshot(true).await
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
                    ClientError::Transport
                } else {
                    ClientError::InvalidResponse
                }
            })?,
            other => Self::decode(other).await?,
        };
        Ok((snapshot, peer))
    }
    pub async fn intent_archive(&self, project: ProjectId, query: &IntentArchiveQuery) -> Result<IntentArchivePage, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/desktop/projects/{project}/intent-archive", self.base))
            .query(query).timeout(Duration::from_secs(15)).send().await).await
    }
    pub async fn intent_list(&self, project: ProjectId, query: &desktop_reads::IntentQuery) -> Result<desktop_reads::IntentPage, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/desktop/projects/{project}/intents", self.base))
            .query(query).send().await).await
    }
    pub async fn intent_list_counts(&self, project: ProjectId) -> Result<desktop_reads::IntentCounts, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/desktop/projects/{project}/intent-counts", self.base))
            .send().await).await
    }
    pub async fn intent_context(&self, ticket: TicketId, before: Option<u64>) -> Result<desktop_reads::IntentContext, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/desktop/intents/{ticket}/context",self.base))
            .query(&before.map(|before| [("before",before)]).into_iter().flatten().collect::<Vec<_>>())
            .send().await).await
    }
    pub async fn desktop_view(&self, query: &desktop_reads::ViewQuery) -> Result<(desktop_reads::ViewResponse,Option<std::net::IpAddr>),ClientError> {
        // Never fall back to the legacy full snapshot.
        let response = self.http.post(format!("{}/v1/desktop/view",self.base)).json(query)
            .timeout(Duration::from_secs(15)).send().await;
        let peer = response.as_ref().ok().and_then(reqwest::Response::remote_addr).map(|addr| addr.ip());
        let mut response=match response {
            Ok(response) if response.status().is_success()=>response,
            Err(error) if error.is_timeout()=>return Err(ClientError::DesktopSnapshotTimeout),
            other=>return Self::decode(other).await.map(|view|(view,peer)),
        };
        if response.content_length().is_some_and(|size|size>desktop_reads::RESPONSE_LIMIT as u64) {
            return Err(ClientError::DesktopReadTooLarge);
        }
        let mut body=Vec::new();
        while let Some(chunk)=response.chunk().await.map_err(|_|ClientError::Transport)? {
            if chunk.len()>desktop_reads::RESPONSE_LIMIT.saturating_sub(body.len()) {
                return Err(ClientError::DesktopReadTooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        validate_intent_state_envelope(&body)?;
        let view=serde_json::from_slice(&body).map_err(|_|ClientError::InvalidResponse)?;
        Ok((view,peer))
    }
    pub async fn desktop_project_detail(&self,id: ProjectId) -> Result<Project,ClientError> {
        self.project(id).await
    }
    pub async fn project(&self,id: ProjectId) -> Result<Project,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/projects/{id}",self.base)).send().await).await
    }
    pub async fn session_context(&self,root: CommandId,before: Option<u64>) -> Result<desktop_reads::SessionContext,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/desktop/sessions/{root}/context",self.base))
            .query(&before.map(|before|[("before",before)]).into_iter().flatten().collect::<Vec<_>>())
            .send().await).await
    }
    pub async fn task_payload(&self, id: TicketId) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/tasks/{id}", self.base))
                .timeout(Duration::from_secs(60))
                .send()
                .await,
        )
        .await
    }
    pub async fn archive_window(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
    ) -> Result<ArchiveWindow, ClientError> {
        self.archive_view(id, after, before, false).await
    }
    pub async fn conversation_window(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
    ) -> Result<ArchiveWindow, ClientError> {
        self.archive_view(id, after, before, true).await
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
    /// Same-origin structured administration; never follow a user-provided URL.
    pub async fn management_request(
        &self,
        method: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, ClientError> {
        self.management_request_detailed(method, path, body)
            .await
            .map_err(|e| e.error)
    }
    pub async fn management_request_detailed(
        &self,
        method: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, RequestFailure> {
        if !path.starts_with("/v1/") || path.contains("..") || path.contains(['#', '\\']) {
            return Err(ClientError::InvalidResponse.into());
        }
        let request = match method {
            "GET" => self.http.get(format!("{}{path}", self.base)),
            "POST" => self.http.post(format!("{}{path}", self.base)).json(body),
            "PUT" => self.http.put(format!("{}{path}", self.base)).json(body),
            "PATCH" => self.http.patch(format!("{}{path}", self.base)).json(body),
            "DELETE" => self.http.delete(format!("{}{path}", self.base)).json(body),
            _ => return Err(ClientError::InvalidResponse.into()),
        };
        let request = if let Some(timeout)=management_timeout(method,path) {
            request.timeout(timeout)
        } else {
            request
        };
        let response = request
            .send()
            .await
            .map_err(|error| RequestFailure::from(if error.is_timeout() {
                ClientError::RequestTimeout
            } else {
                ClientError::Transport
            }))?;
        let status = response.status();
        if !status.is_success() {
            let api = response.json::<ApiError>().await.ok();
            return Err(RequestFailure {
                error: ClientError::Http {
                    status,
                    code: api.as_ref().map(|e| e.code.clone()),
                    current_revision: api.as_ref().and_then(|e| e.current_revision),
                    detail: api.as_ref().map(|e| e.message.clone()),
                },
                message: api.map(|e| e.message),
            });
        }
        response
            .json()
            .await
            .map_err(|error| if error.is_timeout() {
                ClientError::RequestTimeout.into()
            } else {
                ClientError::InvalidResponse.into()
            })
    }
    pub async fn instances(&self) -> Result<Vec<OpenCodeInstance>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/instances", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn report_instances(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        body: &ReportInstances,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .put(format!("{}/v1/runners/{runner}/instances", self.base))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn notifications(
        &self,
        before: Option<u64>,
    ) -> Result<NotificationPage, ClientError> {
        let mut request = self.http.get(format!("{}/v1/notifications", self.base));
        if let Some(before) = before {
            request = request.query(&[("before", before)]);
        }
        Self::decode(request.send().await).await
    }
    pub async fn unread_notifications(&self, before: Option<u64>) -> Result<NotificationPage, ClientError> {
        let mut request = self.http.get(format!("{}/v1/notifications/unread", self.base));
        if let Some(before) = before { request = request.query(&[("before", before)]); }
        Self::decode(request.send().await).await
    }
    pub async fn mark_notifications(&self, body: &MarkNotifications) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/notifications/read", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn submit_task(&self, body: &SubmitTask) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/tasks/submit", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn retry_task(&self, id: TicketId, body: &RetryTask) -> Result<Ticket, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/tasks/{id}/retry", self.base))
            .json(body).send().await).await
    }
    pub async fn archive_files(
        &self,
        id: CommandId,
        through: Option<u64>,
    ) -> Result<ArchiveBlobIndex, ClientError> {
        let mut request = self
            .http
            .get(format!("{}/v1/commands/{id}/files", self.base));
        if let Some(revision) = through {
            request = request.query(&[("through_revision", revision)]);
        }
        Self::decode(request.send().await).await
    }
    pub async fn archive_file_chunk(
        &self,
        id: CommandId,
        hash: &str,
        offset: u64,
    ) -> Result<ArchiveBlobChunk, ClientError> {
        if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(ClientError::InvalidResponse);
        }
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/commands/{id}/files/{hash}/{offset}",
                    self.base
                ))
                .send()
                .await,
        )
        .await
    }
    pub async fn subagent_asset_chunk(&self, root: CommandId, hash: &str, offset: u64) -> Result<ArchiveBlobChunk, ClientError> {
        if hash.len()!=64 || !hash.bytes().all(|c|c.is_ascii_hexdigit()) { return Err(ClientError::InvalidResponse); }
        Self::decode(self.http.get(format!("{}/v1/commands/{root}/subagent-assets/{hash}/{offset}",self.base)).send().await).await
    }
    pub async fn report_archive_file(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportArchiveBlob,
    ) -> Result<ArchiveBlobProgress, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/commands/{id}/files",
                    self.base
                ))
                .header("x-factory-runner-registration", registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn runner_archive(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
        after: u64,
        through: u64,
    ) -> Result<ArchivePage, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/archive",
                    self.base
                ))
                .header("x-factory-runner-registration", registration.to_string())
                .query(&[
                    ("ownership_epoch", epoch),
                    ("after", after),
                    ("through_revision", through),
                ])
                .send()
                .await,
        )
        .await
    }
    pub fn base_url(&self) -> &str {
        &self.base
    }
    pub async fn report_hosted_review(
        &self,
        id: CommandId,
        body: &ReportHostedReview,
    ) -> Result<HostedReview, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/commands/{id}/hosting", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn set_session_limit(
        &self,
        id: ProjectId,
        b: &SetSessionLimit,
    ) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects/{id}/session-limit", self.base))
                .json(b)
                .send()
                .await,
        )
        .await
    }
    pub async fn pause_project(
        &self,
        id: ProjectId,
        b: &PauseProject,
    ) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects/{id}/pause", self.base))
                .json(b)
                .send()
                .await,
        )
        .await
    }
    pub async fn save_task(&self, b: &SaveTask) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/tasks", self.base))
                .json(b)
                .send()
                .await,
        )
        .await
    }
    pub async fn setup_project(&self, b: &SetupProject) -> Result<ProjectSetupResult, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects/setup", self.base))
                .json(b)
                .send()
                .await,
        )
        .await
    }
    pub async fn scheduler_policy(
        &self,
        id: ProjectId,
    ) -> Result<Option<SchedulerPolicy>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/scheduler", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn set_scheduler(
        &self,
        id: ProjectId,
        body: &SetScheduler,
    ) -> Result<SchedulerPolicy, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects/{id}/scheduler", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn set_dependencies(
        &self,
        id: TicketId,
        body: &SetDependencies,
    ) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/tickets/{id}/dependencies", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn request_review(
        &self,
        id: StreamId,
        body: &RequestReview,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/review", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn request_integration(
        &self,
        id: StreamId,
        body: &RequestIntegration,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/integrate", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn review_job(&self, id: CommandId) -> Result<ReviewJob, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/review", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn runner_review_job(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<ReviewJob, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/review",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }
    pub async fn input_cleanup_allowed(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        command: CommandId,
        epoch: u64,
    ) -> Result<bool, ClientError> {
        Self::decode(self.http
            .get(format!("{}/v1/runners/{runner}/commands/{command}/input-cleanup", self.base))
            .header(RUNNER_HEADER, registration.to_string())
            .query(&[("epoch", epoch)])
            .send().await).await
    }

    pub async fn pending_input_purges(
        &self, runner: RunnerId, registration: RegistrationId,
    ) -> Result<Vec<input_purges::InputPurgeJob>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/input-purges", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn agent_session_deletion(&self, runner: RunnerId, registration: RegistrationId)
        -> Result<Option<project_agents::SessionDeletion>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/agent-session-deletions", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn report_agent_session_deletion(&self, runner: RunnerId, registration: RegistrationId,
        root: CommandId, report: &project_agents::DeletionReport) -> Result<(), ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/agent-session-deletions/{root}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(report).send().await).await
    }

    pub async fn input_purge_status(
        &self, ticket: TicketId,
    ) -> Result<input_purges::InputPurgeStatus, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/tasks/{ticket}/input-purge", self.base)).send().await).await
    }

    pub async fn report_input_purge(
        &self, runner: RunnerId, registration: RegistrationId, request: RequestId,
        body: &input_purges::InputPurgeReport,
    ) -> Result<input_purges::InputPurgeStatus, ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/input-purges/{request}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn terminal_cleanup_commands(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/runtime-cleanups",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .send()
                .await,
        )
        .await
    }

    pub async fn worktree_cleanup_allowed(&self, runner: RunnerId, registration: RegistrationId,
        candidate: &crate::worktree_cleanup::Candidate) -> Result<bool, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/worktree-cleanups/check", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(candidate).send().await).await
    }
    pub async fn handoff(
        &self,
        id: StreamId,
        body: &HandoffStream,
    ) -> Result<Workstream, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/handoff", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn upload_checkpoint_bundle(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
        bytes: Vec<u8>,
    ) -> anyhow::Result<BundleReceipt> {
        self.upload_snapshot_bundle(runner, registration, id, epoch, None, bytes).await
    }
    pub async fn upload_snapshot_bundle(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, epoch: u64,
        snapshot: Option<&str>, bytes: Vec<u8>,
    ) -> anyhow::Result<BundleReceipt> {
        self.deliver_snapshot(runner, registration, id, epoch, snapshot, bytes).await
    }
    pub async fn download_checkpoint_bundle(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> anyhow::Result<Vec<u8>> {
        let response = self
            .http
            .get(format!(
                "{}/v1/runners/{runner}/commands/{id}/checkpoint-bundle",
                self.base
            ))
            .header(RUNNER_HEADER, registration.to_string())
            .query(&[("epoch", epoch)])
            .send()
            .await?
            .error_for_status()?;
        anyhow::ensure!(
            response
                .content_length()
                .is_some_and(|n| n <= CHECKPOINT_BUNDLE_LIMIT as u64),
            "Invalid checkpoint bundle length"
        );
        let bytes = response.bytes().await?;
        anyhow::ensure!(
            bytes.len() <= CHECKPOINT_BUNDLE_LIMIT,
            "Checkpoint bundle too large"
        );
        Ok(bytes.to_vec())
    }
    pub async fn checkpoint(&self, id: CommandId) -> Result<Option<CheckpointSpec>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/checkpoint", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn runner_checkpoint(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<CheckpointSpec, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/checkpoint",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }
    pub async fn report_runtime_binding(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &RuntimeBinding,
    ) -> Result<RuntimeBinding, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/runtime-binding",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn termination(
        &self,
        id: CommandId,
    ) -> Result<Option<RuntimeTermination>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/termination", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn request_termination(
        &self,
        id: CommandId,
        body: &RequestTermination,
    ) -> Result<RuntimeTermination, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/commands/{id}/termination", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn runner_termination(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<RuntimeTermination>, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/termination",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }
    pub async fn report_termination(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportTermination,
    ) -> Result<RuntimeTermination, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/termination",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn knowledge_note(&self, id: KnowledgeId) -> Result<KnowledgeNote, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/knowledge/{id}", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn supervisor_policy(
        &self,
        id: ProjectId,
    ) -> Result<Option<SupervisorPolicy>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/supervisor", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn set_supervisor(
        &self,
        id: ProjectId,
        body: &SetSupervisor,
    ) -> Result<SupervisorPolicy, ClientError> {
        Self::decode(
            self.http
                .put(format!("{}/v1/projects/{id}/supervisor", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn supervisor_evaluations(
        &self,
        id: ProjectId,
    ) -> Result<Vec<SupervisorEvaluation>, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/projects/{id}/supervisor/evaluations",
                    self.base
                ))
                .send()
                .await,
        )
        .await
    }
    pub async fn close_session(
        &self,
        id: CommandId,
        body: &CloseSession,
    ) -> Result<SessionClosure, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/commands/{id}/closure", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn session_closure(
        &self,
        id: CommandId,
    ) -> Result<Option<SessionClosure>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/closure", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn continue_agent(
        &self,
        id: StreamId,
        body: &ContinueAgent,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/continue", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn request_compaction(
        &self,
        id: CommandId,
        body: &RequestCompaction,
    ) -> Result<Compaction, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/commands/{id}/compaction", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn compaction(&self, id: CommandId) -> Result<Option<Compaction>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/compaction", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn runner_compaction(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<Compaction>, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/compaction",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }
    pub async fn report_compaction(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportCompaction,
    ) -> Result<Compaction, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/commands/{id}/compaction",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn archive(
        &self,
        id: CommandId,
        after: u64,
        through: Option<u64>,
    ) -> Result<ArchivePage, ClientError> {
        let mut request = self
            .http
            .get(format!("{}/v1/commands/{id}/archive", self.base))
            .query(&[("after", after)]);
        if let Some(revision) = through {
            request = request.query(&[("through_revision", revision)]);
        }
        Self::decode(request.send().await).await
    }
    pub async fn report_archive(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportArchive,
    ) -> Result<ArchiveStatus, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/commands/{id}/archive",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn report_subagent(&self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &crate::subagents::ReportSubagent) -> Result<bool, ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/subagents",self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }
    pub async fn scan_subagent(&self, command: &RunnerCommand, registration: RegistrationId,
        body: &crate::subagents::SubagentScanPage) -> Result<Vec<crate::subagents::SubagentFileRef>, ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/subagent-scan",self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }
    pub async fn report_native_statistics(&self, command:&RunnerCommand, registration:RegistrationId,
        body:&crate::statistics::ReportNativeStatistics)->Result<bool,ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        let mut pending=body.pages().map_err(|_|ClientError::InvalidResponse)?;
        pending.reverse();
        while let Some(page)=pending.pop() {
            let bytes=serde_json::to_vec(&page).map_err(|_|ClientError::InvalidResponse)?;
            let result=Self::decode::<bool>(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/statistics-source",self.base))
                .header(RUNNER_HEADER,registration.to_string()).header(header::CONTENT_TYPE,"application/json")
                .body(bytes).send().await).await;
            match result {
                Ok(true)=>{},
                Ok(false)=>return Ok(false),
                Err(error @ ClientError::Http {status:StatusCode::PAYLOAD_TOO_LARGE,..})=>{
                    if let Some((left,right))=page.split() {pending.push(right);pending.push(left);}
                    else {return Err(error);}
                },
                Err(error)=>return Err(error),
            }
        }
        Ok(true)
    }
    pub async fn native_statistics_paths(&self,command:&RunnerCommand,registration:RegistrationId,after:&str)
        ->Result<crate::statistics::NativeStatisticsPaths,ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/commands/{id}/statistics-source",self.base))
            .header(RUNNER_HEADER,registration.to_string()).query(&[
                ("ownership_epoch",command.ownership_epoch.to_string()),("after",after.to_owned())])
            .send().await).await
    }
    pub async fn report_subagent_asset(&self, command: &RunnerCommand, registration: RegistrationId,
        body: &crate::subagents::SubagentAssetChunk) -> Result<ArchiveBlobProgress, ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/subagent-assets",self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }
    pub async fn create_knowledge(
        &self,
        body: &CreateKnowledge,
    ) -> Result<KnowledgeNote, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/knowledge", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn retire_knowledge(
        &self,
        id: KnowledgeId,
        body: &RetireKnowledge,
    ) -> Result<KnowledgeNote, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/knowledge/{id}/retire", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn knowledge(&self, id: ProjectId) -> Result<Vec<KnowledgeNote>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/knowledge", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn project_usage(&self, id: ProjectId) -> Result<ProjectUsage, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/usage", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn token_budget(&self, id: ProjectId) -> Result<TokenBudget, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/token-budget", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn set_token_budget(
        &self,
        id: ProjectId,
        body: &SetTokenBudget,
    ) -> Result<TokenBudget, ClientError> {
        Self::decode(
            self.http
                .put(format!("{}/v1/projects/{id}/token-budget", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn knowledge_context(
        &self,
        id: ProjectId,
        ticket: Option<TicketId>,
        budget: usize,
    ) -> Result<KnowledgeContext, ClientError> {
        self.knowledge_context_for_branch(id, ticket, None, budget)
            .await
    }
    pub async fn knowledge_context_for_branch(
        &self,
        id: ProjectId,
        ticket: Option<TicketId>,
        branch: Option<&str>,
        budget: usize,
    ) -> Result<KnowledgeContext, ClientError> {
        let mut request = self
            .http
            .get(format!("{}/v1/projects/{id}/context", self.base))
            .query(&[("budget_bytes", budget)]);
        if let Some(ticket) = ticket {
            request = request.query(&[("ticket", ticket)]);
        }
        if let Some(branch) = branch {
            request = request.query(&[("branch", branch)]);
        }
        Self::decode(request.send().await).await
    }
    pub async fn create_device(&self, body: &CreateDevice) -> Result<DeviceCredential, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/devices", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn devices(&self) -> Result<Vec<Device>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/devices", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn revoke_device(&self, id: DeviceId) -> Result<Device, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/devices/{id}/revoke", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn excerpt(&self, id: CommandId) -> Result<Option<SessionExcerpt>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/excerpt", self.base))
                .send()
                .await,
        )
        .await
    }
    pub async fn report_excerpt(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportExcerpt,
    ) -> Result<SessionExcerpt, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/commands/{id}/excerpt",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn update_project(
        &self,
        id: ProjectId,
        body: &UpdateProject,
    ) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .patch(format!("{}/v1/projects/{id}", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn set_control(
        &self,
        id: StreamId,
        body: &SetControl,
    ) -> Result<StreamControl, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/control", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn retry_control(
        &self,
        id: StreamId,
        body: &RetryControl,
    ) -> Result<StreamControl, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/control/retry", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn poll_session_prompt_queue(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &SessionPromptQueuePoll,
    ) -> Result<Option<QueuedSessionPrompt>, ClientError> {
        let result = Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/prompt-queue", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await;
        match result {
            // Older Factory versions have no route. The server still fences
            // completion if it has admitted prompts not yet drained by the runner.
            Err(ClientError::Http { status: StatusCode::NOT_FOUND, .. }) => Ok(None),
            other => other,
        }
    }

    pub async fn poll_session_prompt_steering(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &SessionPromptSteeringPoll,
    ) -> Result<Option<RequestId>, ClientError> {
        match Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/prompt-steering", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await {
            Err(ClientError::Http { status: StatusCode::NOT_FOUND, .. }) => Ok(None),
            other => other,
        }
    }

    pub async fn poll_prompt_delivery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &PromptDeliveryPoll,
    ) -> Result<Vec<PromptDeliveryState>, ClientError> {
        match Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/prompt-delivery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await {
            Err(ClientError::Http {status:StatusCode::NOT_FOUND,..})=>Ok(Vec::new()),
            other=>other,
        }
    }

    pub async fn settle_waiting_turn(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &SessionPromptQueuePoll,
    ) -> Result<bool, ClientError> {
        match Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/waiting-turn", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await {
            Err(ClientError::Http { status: StatusCode::NOT_FOUND, .. }) => Ok(false),
            other => other,
        }
    }

    pub async fn pending_session_interrupts(&self, runner: RunnerId, registration: RegistrationId) -> Result<Vec<CommandId>, ClientError> {
        match Self::decode(self.http.get(format!("{}/v1/runners/{runner}/session-interrupts", self.base))
            .timeout(std::time::Duration::from_secs(25))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await {
            Err(ClientError::Http { status: StatusCode::NOT_FOUND, .. }) => Ok(Vec::new()),
            other => other,
        }
    }

    pub async fn poll_session_interrupt(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &SessionInterruptPoll,
    ) -> Result<Option<RequestId>, ClientError> {
        match Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/interrupt", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await {
            Err(ClientError::Http { status: StatusCode::NOT_FOUND, .. }) => Ok(None),
            other => other,
        }
    }

    pub async fn runner_control(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<StreamControl>, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/control",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }
    pub async fn report_control(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportControl,
    ) -> Result<StreamControl, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/control",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn answer_question(
        &self,
        id: QuestionId,
        body: &AnswerQuestion,
    ) -> Result<Question, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/questions/{id}/answer", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn sync_questions(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &QuestionSnapshot,
    ) -> Result<Vec<RunnerQuestion>, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/questions",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn answer_delivery(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: QuestionId,
        body: &AnswerDelivery,
    ) -> Result<Question, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/questions/{id}/delivery",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn update_profile(
        &self,
        id: ProjectId,
        body: &UpdateProfile,
    ) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .patch(format!("{}/v1/projects/{id}/profile", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn observe_agent(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ObserveAgent,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/observe",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn observe_agent_report(&self,runner:RunnerId,registration:RegistrationId,id:CommandId,
        body:&ObserveAgentReport) -> Result<RunnerCommand,ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{id}/observe",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(body).send().await).await
    }

    pub async fn create_stream(&self, body: &CreateStream) -> Result<Workstream, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn enqueue(
        &self,
        id: StreamId,
        body: &EnqueueCommand,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/commands", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn pending(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        self.pending_wait(runner, registration, 0).await
    }
    pub async fn pending_wait(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        seconds: u8,
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        self.pending_channel(runner, registration, seconds, &[]).await
    }

    /// Keep a receive request open even when there are known active commands.
    /// Its deadline also schedules the next observation of those commands.
    pub async fn pending_channel(
        &self, runner: RunnerId, registration: RegistrationId, seconds: u8,
        known: &[CommandId],
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds.into());
        let ids = known.iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
        let response = self.http
                .get(format!("{}/v1/runners/{runner}/commands", self.base))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("wait_seconds", seconds)])
                .query(&[("known", ids)])
                .timeout(Duration::from_secs(u64::from(seconds) + 5))
                .send().await;
        let legacy = response.as_ref().is_ok_and(|r| !r.headers().contains_key("x-factory-command-wakeup"));
        let commands: Vec<RunnerCommand> = Self::decode(response).await?;
        if legacy && !known.is_empty() && commands.iter().all(|c| known.contains(&c.id)) {
            tokio::time::sleep_until(deadline).await;
        }
        Ok(commands)
    }
    pub async fn acknowledge(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &AckCommand,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/ack",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn command_result(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &CommandResult,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/result",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
    pub async fn pending_publication_recoveries(
        &self, runner: RunnerId, registration: RegistrationId,
    ) -> Result<Vec<CommandId>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/publication-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn publication_recovery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, grant_id: RequestId,
    ) -> Result<bool, ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/publication-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(&PublicationRecoveryClaim { grant_id }).send().await).await
    }

    pub async fn pending_review_snapshot_recoveries(
        &self, runner: RunnerId, registration: RegistrationId,
    ) -> Result<Vec<CommandId>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/review-snapshot-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn review_snapshot_recovery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, grant_id: RequestId,
    ) -> Result<bool, ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/review-snapshot-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(&PublicationRecoveryClaim { grant_id }).send().await).await
    }

    pub async fn report_recovered_review_snapshot(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &ReportRecoveredReviewSnapshot,
    ) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{id}/review-snapshot-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn pending_draft_reset(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<DraftReset>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/draft-reset", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn confirm_draft_reset(&self, runner: RunnerId, registration: RegistrationId, request: RequestId) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/draft-reset/{request}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn release_publication_recovery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, grant_id: RequestId,
    ) -> Result<(), ClientError> {
        self.release_failed_publication_recovery(runner, registration, id, grant_id, None).await
    }

    pub async fn release_failed_publication_recovery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, grant_id: RequestId,
        error: Option<String>,
    ) -> Result<(), ClientError> {
        Self::decode(self.http.delete(format!("{}/v1/runners/{runner}/commands/{id}/publication-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(&PublicationRecoveryRelease { grant_id, error }).send().await).await
    }

    pub async fn report_recovered_publication(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &ReportRecoveredPublication,
    ) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{id}/publication-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub fn from_env(url: &str) -> Result<Self> {
        let token = match (env::var("FACTORY_TOKEN"), env::var_os("FACTORY_TOKEN_FILE")) {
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
        headers.insert(VERSION_HEADER, header::HeaderValue::from_static("1"));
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
                .redirect(reqwest::redirect::Policy::none());
        Ok(Self {
            http: builder().timeout(Duration::from_secs(5)).build()?,
            // No whole-request deadline: creating or uploading a full pack can take a while.
            bundles: builder().connect_timeout(Duration::from_secs(5)).build()?,
            base: url.trim_end_matches('/').to_owned(),
            ping_ms: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            snapshot_uploads: Default::default(),
        })
    }

    async fn decode<T: serde::de::DeserializeOwned>(
        response: Result<reqwest::Response, reqwest::Error>,
    ) -> Result<T, ClientError> {
        let response = response.map_err(|_| ClientError::Transport)?;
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
            let code = error.map(|e| runner_error_code(&path, e));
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
        let body = response.bytes().await.map_err(|_| ClientError::Transport)?;
        serde_json::from_slice(&body).map_err(|_| ClientError::InvalidResponse)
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
        let mut request = self.http.post(format!("{}/v1/runners/register", self.base)).json(body);
        if let Some(boot) = native_boot {
            request = request.header(NATIVE_RUNNER_BOOT_HEADER, format!("{}:{}", boot.machine, boot.boot));
        }
        // An optional header keeps the strict registration JSON compatible
        // with older Factory versions. Quote the path to escape control bytes.
        if let Some(path) = workspace.and_then(|path| path.to_str()).filter(|path| path.len() <= 2048) {
            if let Ok(value) = serde_json::to_string(path) {
                request = request.header(RUNNER_WORKSPACE_HEADER, value);
            }
        }
        Self::decode(request.send().await).await
    }
    /// Releases this instance's registration on shutdown. Older servers answer 404/405.
    pub async fn depart(&self, id: RunnerId, registration: RegistrationId) -> Result<(), ClientError> {
        let response = self.http.delete(format!("{}/v1/runners/{id}/registrations/{registration}", self.base))
            .timeout(Duration::from_secs(2)).send().await.map_err(|_| ClientError::Transport)?;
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
        .await.map_err(|error| match error {
            // Legacy heartbeat endpoints may omit the structured lease error.
            // Keep this compatibility local: a bare 404 from a command, bundle
            // or event route must never restart registration and cancel sync.
            ClientError::Http { status: StatusCode::NOT_FOUND, code: None, current_revision, detail } =>
                ClientError::Http { status: StatusCode::NOT_FOUND,
                    code: Some(ErrorCode::RegistrationExpired), current_revision, detail },
            error => error,
        });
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
