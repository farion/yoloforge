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

#[test]
fn heartbeat_uses_the_negotiated_server_interval_including_changes_after_recovery() {
    let mut settings=registration();
    for (seconds,expected) in [(0,60),(10,10),(60,60),(300,300),(9999,3600)] {
        settings.heartbeat_seconds=seconds;
        assert_eq!(Cadence::Negotiated.interval(&settings),Duration::from_secs(expected));
    }
}

#[tokio::test]
async fn long_idle_lease_reports_health_changes_immediately_but_not_identical_health() {
    let mut server=Server::start().await;
    let mut registration=registration();
    registration.runner_health=true;
    registration.runner_health_retrying=true;
    let health=super::super::health::Health::default();
    let _lease=Lease::spawn(server.client.clone(),RunnerId::new(),None,true,
        registration.clone(),health.clone(),Cadence::Negotiated,TEST_INTERVAL);
    server.next(&registration).await.send(Ok(registration.clone())).unwrap();
    assert!(timeout(Duration::from_millis(100),server.requests.recv()).await.is_err());
    health.record("Upload",&Err::<(),_>(anyhow::anyhow!("storage unavailable")));
    let (body,reply)=timeout(TEST_TIMEOUT,server.requests.recv()).await.unwrap().unwrap();
    assert_eq!(body.issues.unwrap(),health.issues());
    reply.send(Ok(registration.clone())).unwrap();
    health.record("Upload",&Err::<(),_>(anyhow::anyhow!("storage unavailable")));
    assert!(timeout(Duration::from_millis(100),server.requests.recv()).await.is_err());
    health.record("Upload",&Ok::<_,anyhow::Error>(()));
    let (body,reply)=timeout(TEST_TIMEOUT,server.requests.recv()).await.unwrap().unwrap();
    assert_eq!(body.issues,Some(vec![]));
    reply.send(Ok(registration)).unwrap();
}

#[tokio::test]
async fn catalog_observations_are_delivered_once_and_retried_without_requerying_native_models() {
    let mut server=Server::start().await;
    let mut registration=registration();
    registration.claude_catalog=true;
    let lease=server.lease(&registration);
    let (body,reply)=timeout(TEST_TIMEOUT,server.requests.recv()).await.unwrap().unwrap();
    assert!(body.claude_catalog.is_none(),"Advertising support must never initiate a native catalogue read");
    reply.send(Ok(registration.clone())).unwrap();
    lease.catalog().send_replace(Some(ClaudeCatalog::Models(vec!["native-model".into()])));
    let (body,reply)=timeout(TEST_TIMEOUT,server.requests.recv()).await.unwrap().unwrap();
    assert!(matches!(body.claude_catalog,Some(ClaudeCatalog::Models(_))));
    reply.send(Err(StatusCode::SERVICE_UNAVAILABLE)).unwrap();
    let (body,reply)=timeout(TEST_TIMEOUT,server.requests.recv()).await.unwrap().unwrap();
    assert!(matches!(body.claude_catalog,Some(ClaudeCatalog::Models(_))),"Failed delivery retains the same sample");
    reply.send(Ok(registration.clone())).unwrap();
    let (body,reply)=timeout(TEST_TIMEOUT,server.requests.recv()).await.unwrap().unwrap();
    assert!(body.claude_catalog.is_none(),"Unchanged heartbeats must not repeat catalogue persistence");
    reply.send(Ok(registration)).unwrap();
}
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
            Cadence::Fixed(TEST_INTERVAL),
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
        runner_presence:false,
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
        registration.clone(), health.clone(), Cadence::Fixed(TEST_INTERVAL), TEST_INTERVAL);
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
        registration.clone(), health, Cadence::Fixed(TEST_INTERVAL), TEST_INTERVAL);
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
