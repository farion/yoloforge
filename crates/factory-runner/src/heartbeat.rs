use factory_core::{RunnerId, HEARTBEAT_INTERVAL};
use factory_protocol::{
    client::{ClientError, FactoryClient},
    models::{ClaudeCatalog, valid_claude_model_id},
    ErrorCode, Heartbeat, Registration,
};
use std::{path::PathBuf, time::Duration};
use tokio::{
    sync::watch,
    time::{sleep_until, Instant},
};

const RETRY_DELAY: Duration = Duration::from_secs(3);

/// Keeps one server registration alive independently of command processing.
/// The work loop owns the lease: dropping it stops heartbeats for that registration.
pub(crate) struct Lease {
    ready: watch::Receiver<Option<Registration>>,
    task: crate::lifecycle::Task<ClientError>,
    task_joined: bool,
    file_previews: Option<crate::lifecycle::Task<()>>,
    diagnostics: Option<crate::lifecycle::Task<()>>,
    usage_task: Option<crate::lifecycle::Task<()>>,
    usage: watch::Sender<Option<factory_protocol::provider_usage::ProviderUsage>>,
}

impl Lease {
    pub(crate) fn connection(&self) -> watch::Receiver<Option<Registration>> {
        self.ready.clone()
    }

    pub(crate) fn start(
        client: FactoryClient,
        runner: RunnerId,
        opencode_path: Option<PathBuf>,
        local: bool,
        registration: Registration,
        health: super::health::Health,
    ) -> Self {
        Self::spawn(
            client,
            runner,
            opencode_path,
            local,
            registration,
            health,
            HEARTBEAT_INTERVAL,
            RETRY_DELAY,
        )
    }

    fn spawn(
        client: FactoryClient,
        runner: RunnerId,
        opencode_path: Option<PathBuf>,
        local: bool,
        mut registration: Registration,
        health: super::health::Health,
        interval: Duration,
        retry_delay: Duration,
    ) -> Self {
        let (status, ready) = watch::channel(Some(registration.clone()));
        let (usage, quota) = watch::channel(None);
        let mut next = Instant::now() + interval;
        let task = crate::lifecycle::spawn(async move {
            let mut retrying = false;
            loop {
                sleep_until(next).await;
                let started = Instant::now();
                let (opencode, claude_catalog) = tokio::join!(
                    super::opencode_status(&opencode_path),
                    async {
                        if !local || !registration.claude_catalog { return None; }
                        let models = match opencode_path.as_ref().and_then(|path|
                            factory_opencode::OpenCodeClient::from_registration(path).ok()) {
                            Some(client) => client.claude_agent_models(None).await.ok(),
                            None => None,
                        };
                        Some(match models {
                            Some(mut models) => {
                                models.retain(|id| valid_claude_model_id(id));
                                models.truncate(256);
                                ClaudeCatalog::Models(models)
                            }
                            None => ClaudeCatalog::Unavailable,
                        })
                    },
                );
                match client
                    .heartbeat(
                        runner,
                        &Heartbeat {
                            claude_usage: registration.claude_usage.then(|| quota.borrow().clone()).flatten(),
                            issues: registration.runner_health.then(|| {
                                let mut issues = health.issues();
                                if !registration.runner_health_retrying {
                                    for issue in &mut issues { issue.retrying = None; }
                                }
                                issues
                            }),
                            claude_catalog,
                            resources: registration.resource_telemetry.then(factory_platform::resources::latest).flatten(),
                            registration_id: registration.registration_id,
                            opencode,
                        },
                    )
                    .await
                {
                    Ok(current) => {
                        registration = current;
                        if retrying {
                            println!(
                                "Runner {runner} heartbeat recovered; boot {}",
                                registration.boot_id
                            );
                            retrying = false;
                        }
                        status.send_replace(Some(registration.clone()));
                        next = started + interval;
                    }
                    Err(error) if retryable(&error) => {
                        if !retrying {
                            eprintln!("Runner {runner} heartbeat failed; retrying: {error}");
                            status.send_replace(None);
                            retrying = true;
                        }
                        next = Instant::now() + retry_delay;
                    }
                    Err(error) => {
                        // Stop advertising the lease before closing the channel.
                        // The caller handles registration loss and permanent errors.
                        status.send_replace(None);
                        return error;
                    }
                }
            }
        });
        Self { ready, task, task_joined: false, file_previews: None, diagnostics: None, usage_task: None, usage }
    }

    pub(crate) fn start_claude_usage(&mut self, settings: Option<PathBuf>) {
        let Some(settings) = settings else { return; };
        let quota = self.usage.clone();
        let Ok(client) = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none()).build() else { return; };
        self.usage_task = Some(crate::lifecycle::spawn(async move {
            loop {
                quota.send_replace(Some(super::claude_usage::sample(&settings, &client).await));
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        }));
    }

    pub(crate) fn start_file_previews(&mut self, client: FactoryClient, runner: RunnerId, registration: factory_core::RegistrationId, journal: PathBuf) {
        self.diagnostics = Some(crate::lifecycle::spawn(super::runner_diagnostics::listen(client.clone(), runner, registration)));
        self.file_previews = Some(crate::lifecycle::spawn(super::file_preview::listen(client, runner, registration, journal)));
    }

    /// Called only at work-loop boundaries, so losing a lease does not cancel
    /// an in-progress command or its local journal updates.
    pub(crate) async fn ready(&mut self) -> Result<Registration, ClientError> {
        if self.ready.has_changed().is_ok() {
            if let Ok(status) = self.ready.wait_for(Option::is_some).await {
                return Ok(status.as_ref().expect("ready lease").clone());
            }
        }
        if self.task_joined { return Err(ClientError::InvalidResponse); }
        let result = (&mut self.task).await;
        self.task_joined = true;
        // The lifecycle supervisor also preserves the original panic as an error.
        Err(result.unwrap_or(ClientError::InvalidResponse))
    }

    pub(crate) async fn shutdown(&mut self) -> anyhow::Result<()> {
        self.task.abort();
        let tasks: Vec<_> = [&mut self.file_previews, &mut self.diagnostics, &mut self.usage_task]
            .into_iter().filter_map(Option::take).collect();
        for task in &tasks { task.abort(); }
        let mut errors = Vec::new();
        for task in tasks {
            if let Err(error) = task.await {
                if !error.is_cancelled() { errors.push(error.to_string()); }
            }
        }
        if !self.task_joined {
            let result = (&mut self.task).await;
            self.task_joined = true;
            match result {
                Err(error) if !error.is_cancelled() => errors.push(error.to_string()),
                Ok(error) => eprintln!("Runner heartbeat ended: {error}"),
                _ => (),
            }
        }
        anyhow::ensure!(errors.is_empty(), "Runner lease shutdown: {}", errors.join("; "));
        Ok(())
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(task) = &self.file_previews { task.abort(); }
        if let Some(task) = &self.diagnostics { task.abort(); }
        if let Some(task) = &self.usage_task { task.abort(); }
        self.task.abort();
    }
}

fn retryable(error: &ClientError) -> bool {
    match error {
        ClientError::Transport | ClientError::RequestTimeout | ClientError::DesktopSnapshotTimeout => true,
        ClientError::Http { status, .. } => status.is_server_error(),
        ClientError::InvalidResponse | ClientError::DesktopReadTooLarge
            | ClientError::UnsupportedIntentState => false,
    }
}

pub(crate) fn registration_lost(error: &ClientError) -> bool {
    // Missing commands and missing routes do not invalidate the heartbeat lease.
    // The client normalizes legacy heartbeat responses at that endpoint only.
    matches!(error, ClientError::Http {
        code: Some(ErrorCode::RegistrationExpired), ..
    })
}

pub(crate) fn deployment_route_unavailable(error: &ClientError) -> bool {
    // During container replacement the reverse proxy may return its own 404
    // before the Factory router exists. This is not a credential rejection.
    matches!(error, ClientError::Http { status, code: None, .. }
        if *status == reqwest::StatusCode::NOT_FOUND)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deployment_route_404_retries_without_weakening_typed_or_authentication_errors() {
        let error = |status, code| ClientError::Http { status, code, current_revision: None, detail: None };
        assert!(deployment_route_unavailable(&error(reqwest::StatusCode::NOT_FOUND, None)));
        assert!(!registration_lost(&error(reqwest::StatusCode::NOT_FOUND, None)));
        for status in [reqwest::StatusCode::UNAUTHORIZED, reqwest::StatusCode::FORBIDDEN,
            reqwest::StatusCode::BAD_REQUEST, reqwest::StatusCode::CONFLICT] {
            assert!(!deployment_route_unavailable(&error(status, None)));
        }
        assert!(!deployment_route_unavailable(&error(reqwest::StatusCode::NOT_FOUND,
            Some(ErrorCode::RegistrationExpired))));
    }

    use tokio::task::JoinHandle;
    use axum::{http::StatusCode, response::IntoResponse, routing::post, Json, Router};
    use factory_core::{BootId, OpenCodeStatus, RegistrationId};
    use tokio::{
        net::TcpListener,
        sync::{mpsc, oneshot},
        time::timeout,
    };

    const TEST_TIMEOUT: Duration = Duration::from_secs(5);
    const TEST_INTERVAL: Duration = Duration::from_millis(20);
    type Reply = Result<Registration, StatusCode>;
    type Request = (Heartbeat, oneshot::Sender<Reply>);

    struct Server {
        task: JoinHandle<()>,
        requests: mpsc::UnboundedReceiver<Request>,
        client: FactoryClient,
    }

    impl Server {
        async fn start() -> Self {
            let (send, requests) = mpsc::unbounded_channel::<Request>();
            let app = Router::new().route(
                "/v1/runners/{runner}/heartbeat",
                post(move |Json(body): Json<Heartbeat>| {
                    let send = send.clone();
                    async move {
                        let (reply, result) = oneshot::channel();
                        send.send((body, reply)).unwrap();
                        match result.await.unwrap_or(Err(StatusCode::SERVICE_UNAVAILABLE)) {
                            Ok(registration) => Json(registration).into_response(),
                            Err(status) => status.into_response(),
                        }
                    }
                }),
            );
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let client = FactoryClient::new(
                &format!("http://{}", listener.local_addr().unwrap()),
                "test-only-factory-token-0123456789abcdef",
            )
            .unwrap();
            let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            Self {
                task,
                requests,
                client,
            }
        }

        fn lease(&self, registration: &Registration) -> Lease {
            Lease::spawn(
                self.client.clone(),
                RunnerId::new(),
                None,
                true,
                registration.clone(),
                super::super::health::Health::default(),
                TEST_INTERVAL,
                TEST_INTERVAL,
            )
        }

        async fn next(&mut self, registration: &Registration) -> oneshot::Sender<Reply> {
            let (body, reply) = timeout(TEST_TIMEOUT, self.requests.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(body.registration_id, registration.registration_id);
            assert!(matches!(body.opencode, OpenCodeStatus::NotConfigured));
            reply
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    fn registration() -> Registration {
        Registration {
            runner_health_retrying: false,
            runner_health: false,
            claude_catalog: false,
            claude_usage: false,
            resource_telemetry: false,
            registration_id: RegistrationId::new(),
            boot_id: BootId::new(),
            heartbeat_seconds: HEARTBEAT_INTERVAL.as_secs(),
        }
    }

    #[tokio::test]
    async fn operational_failure_is_reported_until_the_same_operation_recovers() {
        let mut server = Server::start().await;
        let mut registration = registration();
        registration.runner_health = true;
        registration.runner_health_retrying = true;
        let health = super::super::health::Health::default();
        health.record("Snapshot upload", &Err::<(), _>(anyhow::anyhow!("HTTP 500: bundle rejected")));
        let _lease = Lease::spawn(server.client.clone(), RunnerId::new(), None, true,
            registration.clone(), health.clone(), TEST_INTERVAL, TEST_INTERVAL);
        let (body, reply) = timeout(TEST_TIMEOUT, server.requests.recv()).await.unwrap().unwrap();
        assert_eq!(body.issues.unwrap(), health.issues());
        reply.send(Ok(registration.clone())).unwrap();
        health.record("Snapshot upload", &Ok::<_, anyhow::Error>(()));
        let (body, reply) = timeout(TEST_TIMEOUT, server.requests.recv()).await.unwrap().unwrap();
        assert_eq!(body.issues, Some(vec![]));
        reply.send(Ok(registration)).unwrap();
    }

    #[tokio::test]
    async fn retry_state_is_omitted_until_server_supports_it() {
        let mut server = Server::start().await;
        let mut registration = registration();
        registration.runner_health = true;
        let health = super::super::health::Health::default();
        health.command("Command receive", &Err::<(), _>(anyhow::anyhow!("Factory nicht erreichbar")));
        let _lease = Lease::spawn(server.client.clone(), RunnerId::new(), None, true,
            registration.clone(), health, TEST_INTERVAL, TEST_INTERVAL);
        let (body, reply) = timeout(TEST_TIMEOUT, server.requests.recv()).await.unwrap().unwrap();
        let issue = body.issues.unwrap().pop().unwrap();
        assert_eq!(issue.retrying, None);
        assert!(serde_json::to_value(issue).unwrap().get("retrying").is_none());
        registration.runner_health_retrying = true;
        reply.send(Ok(registration.clone())).unwrap();
        let (body, reply) = timeout(TEST_TIMEOUT, server.requests.recv()).await.unwrap().unwrap();
        assert_eq!(body.issues.unwrap()[0].retrying, Some(true));
        reply.send(Ok(registration)).unwrap();
    }

    #[tokio::test]
    async fn heartbeats_continue_while_the_work_loop_is_waiting() {
        let mut server = Server::start().await;
        let registration = registration();
        let mut lease = server.lease(&registration);
        let (unblock, blocked_work) = oneshot::channel();
        let (started, work_started) = oneshot::channel();
        let work = tokio::spawn(async move {
            let current = lease.ready().await.unwrap();
            started.send(current.registration_id).unwrap();
            blocked_work.await.unwrap();
            // Like the real work loop, this task still owns the lease during work.
            lease.ready().await.unwrap().registration_id
        });
        assert_eq!(
            timeout(TEST_TIMEOUT, work_started).await.unwrap().unwrap(),
            registration.registration_id
        );

        for _ in 0..3 {
            server
                .next(&registration)
                .await
                .send(Ok(registration.clone()))
                .unwrap();
            assert!(!work.is_finished());
        }
        unblock.send(()).unwrap();
        assert_eq!(
            timeout(TEST_TIMEOUT, work).await.unwrap().unwrap(),
            registration.registration_id
        );
    }

    #[tokio::test]
    async fn transient_failure_pauses_new_work_until_the_same_lease_recovers() {
        let mut server = Server::start().await;
        let registration = registration();
        let mut lease = server.lease(&registration);
        server
            .next(&registration)
            .await
            .send(Err(StatusCode::SERVICE_UNAVAILABLE))
            .unwrap();

        let retry = server.next(&registration).await;
        assert!(timeout(TEST_INTERVAL, lease.ready()).await.is_err());
        retry.send(Ok(registration.clone())).unwrap();
        let current = timeout(TEST_TIMEOUT, lease.ready()).await.unwrap().unwrap();
        assert_eq!(current.registration_id, registration.registration_id);
    }

    #[tokio::test]
    async fn heartbeat_loss_cancels_sync_and_recovery_starts_a_fresh_attempt() {
        let mut server = Server::start().await;
        let registration = registration();
        let lease = server.lease(&registration);
        let (started, mut attempts) = mpsc::unbounded_channel();
        let (released, mut releases) = mpsc::unbounded_channel();
        struct Attempt(mpsc::UnboundedSender<()>);
        impl Drop for Attempt {
            fn drop(&mut self) { let _ = self.0.send(()); }
        }
        let _sync = crate::connected_sync::spawn(lease.connection(), move || {
            let (started, released) = (started.clone(), released.clone());
            async move {
                let _attempt = Attempt(released);
                started.send(()).unwrap();
                std::future::pending::<()>().await;
            }
        });
        timeout(TEST_TIMEOUT, attempts.recv()).await.unwrap().unwrap();
        server.next(&registration).await.send(Err(StatusCode::SERVICE_UNAVAILABLE)).unwrap();
        timeout(TEST_TIMEOUT, releases.recv()).await.unwrap().unwrap();
        let retry = server.next(&registration).await;
        assert!(timeout(TEST_INTERVAL, attempts.recv()).await.is_err());
        retry.send(Ok(registration.clone())).unwrap();
        timeout(TEST_TIMEOUT, attempts.recv()).await.unwrap().unwrap();
        drop(lease);
        timeout(TEST_TIMEOUT, releases.recv()).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn missing_registration_is_returned_to_the_work_loop() {
        let mut server = Server::start().await;
        let initial_registration = registration();
        let mut lease = server.lease(&initial_registration);
        server
            .next(&initial_registration)
            .await
            .send(Err(StatusCode::NOT_FOUND))
            .unwrap();
        timeout(TEST_TIMEOUT, lease.ready.wait_for(Option::is_none))
            .await
            .unwrap()
            .unwrap();
        let error = timeout(TEST_TIMEOUT, lease.ready())
            .await
            .unwrap()
            .unwrap_err();
        assert!(matches!(
            &error,
            ClientError::Http {
                status: StatusCode::NOT_FOUND,
                ..
            }
        ));
        assert!(registration_lost(&error));

        // A bare 404 from the heartbeat endpoint still renews its own lease.
        let replacement = self::registration();
        drop(lease);
        let mut lease = server.lease(&replacement);
        server.next(&replacement).await.send(Ok(replacement.clone())).unwrap();
        let current = timeout(TEST_TIMEOUT, lease.ready()).await.unwrap().unwrap();
        assert_eq!(current.registration_id, replacement.registration_id);
    }
}
