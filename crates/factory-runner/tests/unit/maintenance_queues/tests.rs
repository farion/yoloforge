use super::*;
use axum::{
    extract::{MatchedPath, State},
    response::sse::{Event, Sse},
    routing::{get, post},
    Router,
};
use clap::Parser;
use futures_util::stream;
use std::{collections::BTreeSet, convert::Infallible};
use tokio::sync::{mpsc, oneshot};

type Arrival = (String, oneshot::Sender<()>);

async fn idle_stream(
    State(entered): State<mpsc::UnboundedSender<Arrival>>,
    path: MatchedPath,
) -> impl axum::response::IntoResponse {
    let (release, ready) = oneshot::channel();
    entered.send((path.as_str().to_owned(), release)).unwrap();
    let _ = ready.await;
    Sse::new(
        stream::once(async { Ok::<_, Infallible>(Event::default().comment("connected")) })
            .chain(stream::pending()),
    )
}

#[tokio::test]
async fn authenticated_idle_sse_clears_only_queue_errors_without_receiving_work_or_polling() {
    check_idle_queues(true).await;
}

#[tokio::test]
async fn empty_maintenance_queues_wait_independently_and_cancel_without_detaching_workers() {
    check_idle_queues(false).await;
}

async fn check_idle_queues(no_intents: bool) {
    let mut queues = vec![
        (Queue::Runtime, "runtime-cleanups"),
        (Queue::Session, "agent-session-deletions"),
        (Queue::Direct, "direct-discard"),
        (Queue::Draft, "draft-reset"),
        (Queue::Publication, "publication-recovery"),
        (Queue::ReviewSnapshot, "review-snapshot-recovery"),
        (Queue::InputPurge, "input-purges"),
    ];
    if !no_intents {
        queues.push((Queue::Validation, "validations/next"));
    }
    let (entered, mut arrivals) = mpsc::unbounded_channel();
    let mut pending = BTreeSet::new();
    let mut router = Router::new();
    let health = Health::default();
    for (queue, suffix) in queues {
        let path = format!("/v1/runners/{{runner}}/{suffix}");
        let method = if matches!(queue, Queue::Validation) {
            post(idle_stream)
        } else {
            get(idle_stream)
        };
        router = router.route(&path, method);
        pending.insert(path);
        if no_intents {
            health
                .deferred(
                    &format!("{} queue", queue.label()),
                    Err(factory_protocol::client::ClientError::Transport(
                        "connection reset".into(),
                    )
                    .into()),
                )
                .unwrap();
        }
    }
    if no_intents {
        health
            .deferred(
                Queue::Session.label(),
                Err(anyhow::anyhow!("Native session deletion failed")),
            )
            .unwrap();
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, router.with_state(entered))
            .await
            .unwrap()
    });
    let id = factory_core::RunnerId::new().to_string();
    let args = Args::parse_from(
        [
            "runner",
            "--id",
            &id,
            "--name",
            "maintenance-test",
            "--server",
            &endpoint,
            "--managed-opencode",
            "unused",
        ]
        .into_iter()
        .chain(no_intents.then_some("--no-intents")),
    );
    let temp = tempfile::tempdir().unwrap();
    let journal = Journal::open(&temp.path().join("journal"), &endpoint, args.id).unwrap();
    let client =
        FactoryClient::new(&endpoint, "test-maintenance-queues-token-at-least-32").unwrap();
    // Keep responses blocked until every distinct endpoint is in flight. A serial
    // consumer cannot clear this barrier, even if it reconnects to the same queue.
    let mut held = Vec::new();
    let observe = async {
        while !pending.is_empty() {
            let (path, release) = tokio::time::timeout(Duration::from_secs(20), arrivals.recv())
                .await
                .unwrap_or_else(|_| panic!("Missing queue requests: {pending:?}"))
                .unwrap();
            assert!(pending.remove(&path), "Duplicate queue request: {path}");
            held.push(release);
        }
        if no_intents {
            let mut changed = health.changed();
            assert_eq!(health.issues().len(), held.len() + 1);
            for release in held.drain(..) {
                release.send(()).unwrap();
            }
            // Measure SSE processing from the actual response, independently of
            // thread scheduling, journal initialization and connection setup.
            tokio::time::timeout(Duration::from_secs(2), async {
                while health
                    .issues()
                    .iter()
                    .any(|issue| issue.operation.ends_with(" queue"))
                {
                    changed.changed().await.unwrap();
                }
            })
            .await
            .unwrap_or_else(|_| panic!("Unconnected queues: {:?}", health.issues()));
            let issues = health.issues();
            assert_eq!(issues.len(), 1);
            assert_eq!(issues[0].message, "Native session deletion failed");
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(40), arrivals.recv())
                .await
                .is_err(),
            "Idle queues must not poll or reconnect"
        );
    };
    crate::lifecycle::scope(async {
        tokio::select! {
            result = run(&client, &journal, &args, RegistrationId::new(), &health) => panic!("Idle queues returned: {result:?}"),
            () = observe => Ok(()),
        }
    }).await.unwrap();
    server.abort();
}
