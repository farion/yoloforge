use super::*;
#[test]
fn http_client_errors_are_not_connection_outages_or_registration_loss() {
    for status in 400..500 {
        let error = ClientError::Http {
            status: reqwest::StatusCode::from_u16(status).unwrap(),
            code: None,
            current_revision: None,
            detail: None,
        };
        assert!(
            !retryable(&error),
            "HTTP {status} is not a transport outage"
        );
        assert!(
            !registration_lost(&error),
            "HTTP {status} alone must not revoke the registration"
        );
        assert!(!error.to_string().contains("nicht erreichbar"));
    }
}

use axum::{
    http::StatusCode,
    response::{
        sse::{Event, Sse},
        IntoResponse,
    },
    routing::{get, post},
    Json, Router,
};
use factory_core::{BootId, OpenCodeStatus, RegistrationId};
use futures_util::StreamExt;
use tokio::task::JoinHandle;
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
    time::timeout,
};

const TEST_TIMEOUT: Duration = Duration::from_secs(5);

#[test]
fn connection_retries_never_revoke_identity_or_retry_authorization_failures() {
    assert!(retryable(&ClientError::Transport(
        "connection reset".into()
    )));
    assert!(retryable(&ClientError::RequestTimeout));
    for (status, code, expected) in [
        (StatusCode::SERVICE_UNAVAILABLE, None, true),
        (StatusCode::UNAUTHORIZED, None, false),
        (StatusCode::FORBIDDEN, None, false),
        (
            StatusCode::CONFLICT,
            Some(ErrorCode::RegistrationExpired),
            false,
        ),
    ] {
        assert_eq!(
            retryable(&ClientError::Http {
                status,
                code,
                current_revision: None,
                detail: None
            }),
            expected
        );
    }
}

#[tokio::test]
async fn revoked_heartbeat_interrupts_work_without_waiting_for_the_next_dispatch() {
    let mut server = Server::start().await;
    let registration = registration();
    let mut lease = server.lease(&registration);
    server.accept(&registration).await;
    timeout(TEST_TIMEOUT, lease.ready()).await.unwrap().unwrap();
    let revoked = lease.revocation();
    tokio::pin!(revoked);
    server
        .next(&registration)
        .await
        .send(Err(StatusCode::SERVICE_UNAVAILABLE))
        .unwrap();
    tokio::select! {
        _ = &mut revoked => panic!("a temporary outage must preserve work"),
        reply = server.next(&registration) => reply.send(Err(StatusCode::UNAUTHORIZED)).unwrap(),
    }
    timeout(TEST_TIMEOUT, revoked).await.unwrap();
    lease.shutdown().await.unwrap();
}

#[tokio::test]
async fn presence_reconnect_restores_the_same_registration_without_waiting_for_idle_heartbeat() {
    let mut server = Server::start().await;
    let registration = registration();
    let mut lease = Lease::spawn(
        server.client.clone(),
        RunnerId::new(),
        None,
        true,
        registration.clone(),
        super::super::health::Health::default(),
        Cadence::Negotiated,
        TEST_INTERVAL,
    );
    server.accept(&registration).await;
    timeout(TEST_TIMEOUT, lease.ready()).await.unwrap().unwrap();
    server.presence.send_replace(false);
    assert!(
        lease.ready.borrow().is_some(),
        "A broken presence stream must not revoke a fresh heartbeat"
    );
    // Report the concrete disconnect while retaining the identity.
    server.accept(&registration).await;
    assert_eq!(
        timeout(TEST_TIMEOUT, lease.ready())
            .await
            .unwrap()
            .unwrap()
            .registration_id,
        registration.registration_id
    );
    server.presence.send_replace(true);
    // The negotiated idle cadence is 60 seconds; recovery must not wait for it.
    let (_, reply) = timeout(Duration::from_secs(3), server.requests.recv())
        .await
        .unwrap()
        .unwrap();
    reply.send(Ok(registration.clone())).unwrap();
    let current = server.serve_until_ready(&mut lease, &registration).await;
    assert_eq!(current.registration_id, registration.registration_id);
    assert_eq!(current.boot_id, registration.boot_id);
    lease.shutdown().await.unwrap();
}

#[test]
fn heartbeat_uses_the_negotiated_server_interval_including_changes_after_recovery() {
    let mut settings = registration();
    for (seconds, expected) in [(0, 60), (10, 10), (60, 60), (300, 300), (9999, 3600)] {
        settings.heartbeat_seconds = seconds;
        assert_eq!(
            Cadence::Negotiated.interval(&settings),
            Duration::from_secs(expected)
        );
    }
}

#[tokio::test]
async fn long_idle_lease_reports_health_changes_immediately_but_not_identical_health() {
    // The first telemetry sample legitimately wakes every lease. Complete that
    // independent initialization before checking unchanged health notifications.
    let mut resources = factory_platform::resources::changes();
    let _ = factory_platform::resources::latest();
    timeout(TEST_TIMEOUT, resources.wait_for(|revision| *revision > 0))
        .await
        .unwrap()
        .unwrap();
    let mut server = Server::start().await;
    let registration = registration();
    let health = super::super::health::Health::default();
    let _lease = Lease::spawn(
        server.client.clone(),
        RunnerId::new(),
        None,
        true,
        registration.clone(),
        health.clone(),
        Cadence::Negotiated,
        TEST_INTERVAL,
    );
    server.accept(&registration).await;
    assert!(timeout(Duration::from_millis(100), server.requests.recv())
        .await
        .is_err());
    health.record(
        "Upload",
        &Err::<(), _>(anyhow::anyhow!("storage unavailable")),
    );
    let (body, reply) = server.request().await;
    assert_eq!(body.issues.unwrap(), health.issues());
    reply.send(Ok(registration.clone())).unwrap();
    health.record(
        "Upload",
        &Err::<(), _>(anyhow::anyhow!("storage unavailable")),
    );
    assert!(timeout(Duration::from_millis(100), server.requests.recv())
        .await
        .is_err());
    health.record("Upload", &Ok::<_, anyhow::Error>(()));
    let (body, reply) = server.request().await;
    assert_eq!(body.issues, Some(vec![]));
    reply.send(Ok(registration)).unwrap();
}

#[tokio::test]
async fn catalog_observations_are_delivered_once_and_retried_without_requerying_native_models() {
    let mut server = Server::start().await;
    let registration = registration();
    let lease = server.lease(&registration);
    let (body, reply) = server.request().await;
    assert!(
        body.claude_catalog.is_none(),
        "Advertising support must never initiate a native catalogue read"
    );
    reply.send(Ok(registration.clone())).unwrap();
    lease
        .catalog()
        .send_replace(Some(ClaudeCatalog::Models(vec!["native-model".into()])));
    let (body, reply) = server.request().await;
    assert!(matches!(
        body.claude_catalog,
        Some(ClaudeCatalog::Models(_))
    ));
    reply.send(Err(StatusCode::SERVICE_UNAVAILABLE)).unwrap();
    let (body, reply) = server.request().await;
    assert!(
        matches!(body.claude_catalog, Some(ClaudeCatalog::Models(_))),
        "Failed delivery retains the same sample"
    );
    reply.send(Ok(registration.clone())).unwrap();
    let (body, reply) = server.request().await;
    assert!(
        body.claude_catalog.is_none(),
        "Unchanged heartbeats must not repeat catalogue persistence"
    );
    reply.send(Ok(registration)).unwrap();
}
const TEST_INTERVAL: Duration = Duration::from_millis(20);
type Reply = Result<Registration, StatusCode>;
type Request = (Heartbeat, oneshot::Sender<Reply>);

struct Server {
    task: JoinHandle<()>,
    requests: mpsc::UnboundedReceiver<Request>,
    client: FactoryClient,
    presence: watch::Sender<bool>,
}

impl Server {
    async fn start() -> Self {
        Self::with_expired_presence(false).await
    }

    async fn with_expired_presence(expired: bool) -> Self {
        let (send, requests) = mpsc::unbounded_channel::<Request>();
        let (presence, presence_state) = watch::channel(true);
        let app =
            Router::new()
                .route(
                    "/v1/runners/{runner}/heartbeat",
                    post(move |Json(body): Json<Heartbeat>| {
                        let send = send.clone();
                        async move {
                            let (reply, result) = oneshot::channel();
                            send.send((body, reply)).unwrap();
                            match result.await.unwrap_or(Err(StatusCode::SERVICE_UNAVAILABLE)) {
                        Ok(registration) => Json(registration).into_response(),
                        Err(StatusCode::CONFLICT) => (StatusCode::CONFLICT, Json(serde_json::json!({
                            "code": "registration_expired", "message": "Runner must register",
                            "request_id": factory_core::RequestId::new()
                        }))).into_response(),
                        Err(status) => status.into_response(),
                    }
                        }
                    }),
                )
                .route(
                    "/v1/runners/{runner}/presence",
                    get(move || {
                        let mut presence = presence_state.clone();
                        async move {
                            presence.wait_for(|online| *online).await.unwrap();
                            presence.borrow_and_update();
                            if expired {
                                return (StatusCode::CONFLICT,Json(serde_json::json!({
                        "code":"registration_expired","message":"Runner must register",
                        "request_id":factory_core::RequestId::new()
                    }))).into_response();
                            }
                            Sse::new(
                                futures_util::stream::once(async {
                                    Ok::<_, std::convert::Infallible>(
                                        Event::default().event("connected").data("1"),
                                    )
                                })
                                .chain(
                                    futures_util::stream::once(async move {
                                        let _ = presence.wait_for(|online| !*online).await;
                                        Ok(Event::default().event("disconnected").data("1"))
                                    }),
                                ),
                            )
                            .into_response()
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
            presence,
        }
    }

    fn lease(&self, registration: &Registration) -> Lease {
        self.lease_with_interval(registration, TEST_INTERVAL)
    }

    fn lease_with_interval(&self, registration: &Registration, interval: Duration) -> Lease {
        Lease::spawn(
            self.client.clone(),
            RunnerId::new(),
            None,
            true,
            registration.clone(),
            super::super::health::Health::default(),
            Cadence::Fixed(interval),
            TEST_INTERVAL,
        )
    }

    async fn accept(&mut self, registration: &Registration) {
        self.next(registration)
            .await
            .send(Ok(registration.clone()))
            .unwrap();
    }

    // Health recovery and resource samples can each wake the heartbeat lane.
    // Answer these requests while waiting so the fixture cannot cause a timeout.
    async fn serve_until_ready(
        &mut self,
        lease: &mut Lease,
        registration: &Registration,
    ) -> Registration {
        timeout(TEST_TIMEOUT, async {
            loop {
                tokio::select! {
                    ready = lease.ready() => break ready.unwrap(),
                    _ = self.accept(registration) => {},
                }
            }
        })
        .await
        .unwrap()
    }

    async fn request(&mut self) -> Request {
        timeout(TEST_TIMEOUT, self.requests.recv())
            .await
            .unwrap()
            .unwrap()
    }

    async fn next(&mut self, registration: &Registration) -> oneshot::Sender<Reply> {
        let (body, reply) = self.request().await;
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
        registration_id: RegistrationId::new(),
        boot_id: BootId::new(),
        heartbeat_seconds: HEARTBEAT_INTERVAL.as_secs(),
    }
}

#[tokio::test]
async fn operational_failure_is_reported_until_the_same_operation_recovers() {
    let mut server = Server::start().await;
    let registration = registration();
    let health = super::super::health::Health::default();
    health.record(
        "Snapshot upload",
        &Err::<(), _>(anyhow::anyhow!("HTTP 500: bundle rejected")),
    );
    let _lease = Lease::spawn(
        server.client.clone(),
        RunnerId::new(),
        None,
        true,
        registration.clone(),
        health.clone(),
        Cadence::Fixed(TEST_INTERVAL),
        TEST_INTERVAL,
    );
    let (body, reply) = server.request().await;
    assert_eq!(body.issues.unwrap(), health.issues());
    reply.send(Ok(registration.clone())).unwrap();
    health.record("Snapshot upload", &Ok::<_, anyhow::Error>(()));
    let (body, reply) = server.request().await;
    assert_eq!(body.issues, Some(vec![]));
    reply.send(Ok(registration)).unwrap();
}

#[tokio::test]
async fn retry_state_is_always_sent_without_feature_negotiation() {
    let mut server = Server::start().await;
    let registration = registration();
    let health = super::super::health::Health::default();
    health.command(
        "Command receive",
        &Err::<(), _>(anyhow::anyhow!("Factory nicht erreichbar")),
    );
    let _lease = Lease::spawn(
        server.client.clone(),
        RunnerId::new(),
        None,
        true,
        registration.clone(),
        health,
        Cadence::Fixed(TEST_INTERVAL),
        TEST_INTERVAL,
    );
    let (body, reply) = server.request().await;
    let issue = body.issues.unwrap().pop().unwrap();
    assert_eq!(issue.retrying, Some(true));
    assert_eq!(serde_json::to_value(issue).unwrap()["retrying"], true);
    reply.send(Ok(registration.clone())).unwrap();
    let (body, reply) = server.request().await;
    assert_eq!(body.issues.unwrap()[0].retrying, Some(true));
    reply.send(Ok(registration)).unwrap();
}

#[tokio::test]
async fn successful_heartbeats_keep_work_ready_without_presence_sse() {
    let mut server = Server::start().await;
    server.presence.send_replace(false);
    let registration = registration();
    let mut lease = server.lease(&registration);
    for _ in 0..3 {
        server.accept(&registration).await;
    }
    assert_eq!(
        timeout(TEST_TIMEOUT, lease.ready())
            .await
            .unwrap()
            .unwrap()
            .registration_id,
        registration.registration_id,
        "A successful heartbeat is an independent life sign"
    );
    server.presence.send_replace(true);
    let current = server.serve_until_ready(&mut lease, &registration).await;
    assert_eq!(current.registration_id, registration.registration_id);
    let in_flight = server.next(&registration).await;
    server.presence.send_replace(false);
    assert!(lease.ready.borrow().is_some());
    in_flight.send(Ok(registration.clone())).unwrap();
    for _ in 0..3 {
        server.accept(&registration).await;
    }
    assert_eq!(
        timeout(TEST_TIMEOUT, lease.ready())
            .await
            .unwrap()
            .unwrap()
            .registration_id,
        registration.registration_id,
        "A disconnected stream must not pause healthy heartbeats"
    );
    lease.shutdown().await.unwrap();
}

fn observe_sync(
    lease: &Lease,
) -> (
    crate::connected_sync::Task,
    mpsc::UnboundedReceiver<()>,
    mpsc::UnboundedReceiver<()>,
) {
    let (started, attempts) = mpsc::unbounded_channel();
    let (released, releases) = mpsc::unbounded_channel();
    struct Attempt(mpsc::UnboundedSender<()>);
    impl Drop for Attempt {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    let sync = crate::connected_sync::spawn_durable(lease.connection(), move |mut connection| {
        let (started, released) = (started.clone(), released.clone());
        async move {
            let _attempt = Attempt(released);
            started.send(()).unwrap();
            while connection.changed().await.is_ok() {}
        }
    });
    (sync, attempts, releases)
}

#[tokio::test]
async fn presence_failure_does_not_cancel_connected_work_with_healthy_heartbeats() {
    let mut server = Server::start().await;
    let registration = registration();
    let health = super::super::health::Health::default();
    let mut changed = health.changed();
    let lease = Lease::spawn(
        server.client.clone(),
        RunnerId::new(),
        None,
        true,
        registration.clone(),
        health.clone(),
        Cadence::Fixed(TEST_INTERVAL),
        TEST_INTERVAL,
    );
    let (_sync, mut attempts, mut releases) = observe_sync(&lease);
    server.accept(&registration).await;
    timeout(TEST_TIMEOUT, attempts.recv())
        .await
        .unwrap()
        .unwrap();
    let mut connection = lease.connection();
    assert!(connection.borrow_and_update().is_some());
    server.presence.send_replace(false);
    timeout(TEST_TIMEOUT, async {
        loop {
            if health
                .issues()
                .iter()
                .any(|issue| issue.operation == "Runner presence")
            {
                break;
            }
            changed.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
    for _ in 0..3 {
        server.accept(&registration).await;
    }
    assert!(
        timeout(TEST_INTERVAL, releases.recv()).await.is_err(),
        "A stream failure must not cancel work while heartbeats succeed"
    );
    assert!(
        !connection.has_changed().unwrap(),
        "Renewing the same lease must not wake all project sync workers"
    );
    assert!(
        timeout(TEST_INTERVAL, attempts.recv()).await.is_err(),
        "Transport recovery must not manufacture a duplicate attempt"
    );
    drop(lease);
    timeout(TEST_TIMEOUT, releases.recv())
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn unconfigured_claude_features_do_not_probe_or_publish_samples() {
    let mut server = Server::start().await;
    let registration = registration();
    let mut lease = server.lease(&registration);
    lease.start_claude_usage(None);
    let (body, reply) = server.request().await;
    assert!(body.claude_usage.is_none());
    assert!(body.claude_catalog.is_none());
    assert_eq!(body.issues, Some(vec![]));
    assert!(lease.usage_task.is_none());
    reply.send(Ok(registration)).unwrap();
    lease.shutdown().await.unwrap();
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
    for _ in 0..3 {
        server.accept(&registration).await;
        assert!(!work.is_finished());
    }
    assert_eq!(
        timeout(TEST_TIMEOUT, work_started).await.unwrap().unwrap(),
        registration.registration_id
    );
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
async fn heartbeat_loss_preserves_sync_and_recovery_does_not_duplicate_the_attempt() {
    let mut server = Server::start().await;
    let registration = registration();
    let lease = server.lease(&registration);
    let (_sync, mut attempts, mut releases) = observe_sync(&lease);
    server.accept(&registration).await;
    timeout(TEST_TIMEOUT, attempts.recv())
        .await
        .unwrap()
        .unwrap();
    server
        .next(&registration)
        .await
        .send(Err(StatusCode::SERVICE_UNAVAILABLE))
        .unwrap();
    let mut connection = lease.connection();
    timeout(TEST_TIMEOUT, connection.wait_for(Option::is_none))
        .await
        .unwrap()
        .unwrap();
    assert!(
        timeout(TEST_INTERVAL, releases.recv()).await.is_err(),
        "heartbeat loss must preserve in-flight sync state"
    );
    let retry = server.next(&registration).await;
    assert!(timeout(TEST_INTERVAL, attempts.recv()).await.is_err());
    retry.send(Ok(registration.clone())).unwrap();
    timeout(TEST_TIMEOUT, connection.wait_for(Option::is_some))
        .await
        .unwrap()
        .unwrap();
    assert!(
        timeout(TEST_INTERVAL, attempts.recv()).await.is_err(),
        "reconnection must not duplicate the attempt"
    );
    drop(lease);
    timeout(TEST_TIMEOUT, releases.recv())
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn expired_presence_wakes_idle_inbox_before_next_heartbeat() {
    let mut server = Server::with_expired_presence(true).await;
    server.presence.send_replace(false);
    let registration = registration();
    let mut lease = server.lease_with_interval(&registration, Duration::from_secs(60));
    server.accept(&registration).await;
    timeout(TEST_TIMEOUT, lease.ready()).await.unwrap().unwrap();
    server.presence.send_replace(true);
    timeout(TEST_TIMEOUT, lease.ended()).await.unwrap();
    assert!(registration_lost(&lease.ready().await.unwrap_err()));
    assert!(server.requests.try_recv().is_err());
}

#[tokio::test]
async fn missing_registration_is_returned_to_the_work_loop() {
    let mut server = Server::start().await;
    let initial_registration = registration();
    let mut lease = server.lease(&initial_registration);
    server
        .next(&initial_registration)
        .await
        .send(Err(StatusCode::CONFLICT))
        .unwrap();
    let error = timeout(TEST_TIMEOUT, lease.ready())
        .await
        .unwrap()
        .unwrap_err();
    assert!(matches!(
        &error,
        ClientError::Http {
            status: StatusCode::CONFLICT,
            ..
        }
    ));
    assert!(registration_lost(&error));
    assert!(
        lease.ready.has_changed().is_err(),
        "Only the heartbeat owns readiness; the presence stream must not hold it open"
    );

    // A new explicit registration starts a fresh lease.
    let replacement = self::registration();
    drop(lease);
    let mut lease = server.lease(&replacement);
    server
        .next(&replacement)
        .await
        .send(Ok(replacement.clone()))
        .unwrap();
    let current = timeout(TEST_TIMEOUT, lease.ready()).await.unwrap().unwrap();
    assert_eq!(current.registration_id, replacement.registration_id);
}

#[tokio::test]
async fn missing_heartbeat_route_is_not_reinterpreted_as_registration_expiry() {
    let mut server = Server::start().await;
    let registration = registration();
    let mut lease = server.lease(&registration);
    server.accept(&registration).await;
    timeout(TEST_TIMEOUT, lease.ready()).await.unwrap().unwrap();
    server
        .next(&registration)
        .await
        .send(Err(StatusCode::NOT_FOUND))
        .unwrap();
    let retry = server.next(&registration).await;
    assert!(lease.connection().borrow().is_none());
    assert!(!*lease.revoked.borrow());
    retry.send(Ok(registration.clone())).unwrap();
    let current = timeout(TEST_TIMEOUT, lease.ready()).await.unwrap().unwrap();
    assert_eq!(current.registration_id, registration.registration_id);
    lease.shutdown().await.unwrap();
}
