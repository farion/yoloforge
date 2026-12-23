use super::*;
use factory_protocol::file_preview::{is_local, Job, Preview, LIMIT};
use std::time::Duration;
use tokio::sync::{oneshot, Notify};

#[derive(Default)]
pub(super) struct Broker {
    pending: std::sync::Mutex<BTreeMap<RequestId, Pending>>,
    changed: Notify,
}

struct Pending {
    runner: RunnerId,
    registration: RegistrationId,
    job: Option<Job>,
    response: oneshot::Sender<Preview>,
}

impl Broker {
    fn take_job(&self, runner: RunnerId, registration: RegistrationId) -> Option<Job> {
        self.pending
            .lock()
            .unwrap()
            .values_mut()
            .find(|p| p.runner == runner && p.registration == registration && p.job.is_some())
            .and_then(|p| p.job.take())
    }

    fn complete(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: RequestId,
        preview: Preview,
    ) -> bool {
        let mut pending = self.pending.lock().unwrap();
        let authorized = pending.get(&id).is_some_and(|p| {
            p.runner == runner && p.registration == registration && p.job.is_none()
        });
        authorized
            && pending
                .remove(&id)
                .is_some_and(|p| p.response.send(preview).is_ok())
    }
}

// Remove the request even when the requesting client disconnects.
struct Cleanup(Arc<Broker>, RequestId);
impl Drop for Cleanup {
    fn drop(&mut self) {
        self.0.pending.lock().unwrap().remove(&self.1);
    }
}

fn preview_response(preview: Preview) -> Response {
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(preview),
    )
        .into_response()
}

pub(super) async fn read(
    State(app): State<App>,
    Path(command): Path<CommandId>,
    Json(request): Json<factory_protocol::file_preview::Request>,
) -> Response {
    if !is_local(&request.target) {
        return preview_response(Preview::FileUnavailable);
    }
    let id = RequestId::new();
    let store = app.store.clone();
    let runner = match tokio::task::spawn_blocking(move || {
        store.command_payload(command).map(|c| c.runner_id)
    })
    .await
    {
        Ok(Ok(runner)) => runner,
        Ok(Err(err)) => return db_error(err, id),
        Err(_) => return db_error(StoreError::Internal, id),
    };
    let (response, receive) = oneshot::channel();
    {
        let registry = app.registry.read().await;
        let Some(entry) = registry
            .entries
            .get(&runner)
            .filter(|e| e.connection() != ConnectionState::Unreachable)
        else {
            return preview_response(Preview::RunnerUnavailable);
        };
        let mut pending = app.file_previews.pending.lock().unwrap();
        if pending.len() >= 64 || pending.values().filter(|p| p.runner == runner).count() >= 4 {
            return preview_response(Preview::RunnerUnavailable);
        }
        pending.insert(
            id,
            Pending {
                runner,
                registration: entry.registration,
                job: Some(Job {
                    id,
                    command,
                    request,
                }),
                response,
            },
        );
    }
    let _cleanup = Cleanup(app.file_previews.clone(), id);
    app.file_previews.changed.notify_waiters();
    let result = tokio::time::timeout(Duration::from_secs(8), receive).await;
    preview_response(
        result
            .ok()
            .and_then(Result::ok)
            .unwrap_or(Preview::RunnerUnavailable),
    )
}

pub(super) async fn poll(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
) -> Response {
    let receive = async {
        loop {
            // Create the notification future before checking for work, so an
            // insertion between the check and await cannot be lost.
            let changed = app.file_previews.changed.notified();
            let registry = work_routes::runner_access(&app, runner, &headers).await?;
            let registration = registry.entries[&runner].registration;
            let next = app.file_previews.take_job(runner, registration);
            drop(registry);
            if next.is_some() {
                return Ok::<_, Box<Response>>(next);
            }
            changed.await;
        }
    };
    match tokio::time::timeout(Duration::from_secs(18), receive).await {
        Ok(Ok(job)) => Json(job).into_response(),
        Ok(Err(response)) => *response,
        Err(_) => Json(Option::<Job>::None).into_response(),
    }
}

pub(super) async fn report(
    State(app): State<App>,
    Path((runner, id)): Path<(RunnerId, RequestId)>,
    headers: HeaderMap,
    Json(preview): Json<Preview>,
) -> Response {
    let registry = match work_routes::runner_access(&app, runner, &headers).await {
        Ok(r) => r,
        Err(e) => return *e,
    };
    if matches!(&preview, Preview::Text { content } if content.len() > LIMIT + 4)
        || matches!(&preview, Preview::Image { data, .. } if data.len() > LIMIT)
        || matches!(&preview, Preview::Download { data, .. } if data.len() > factory_protocol::file_preview::CHUNK_SIZE.div_ceil(3) * 4) {
        return Json(false).into_response();
    }
    Json(
        app.file_previews
            .complete(runner, registry.entries[&runner].registration, id, preview),
    )
    .into_response()
}

#[test]
fn stateless_file_preview_only_accepts_the_dispatched_runner_registration() {
    let broker = Arc::new(Broker::default());
    let runner = RunnerId::new();
    let registration = RegistrationId::new();
    let id = RequestId::new();
    let command = CommandId::new();
    let (response, mut received) = oneshot::channel();
    broker.pending.lock().unwrap().insert(
        id,
        Pending {
            runner,
            registration,
            job: Some(Job {
                id,
                command,
                request: factory_protocol::file_preview::Request {
                    target: "docs/report.md".into(),
                    offset: None,
                    version: None,
                },
            }),
            response,
        },
    );
    let cleanup = Cleanup(broker.clone(), id);
    assert!(!broker.complete(runner, registration, id, Preview::FileUnavailable));
    assert!(broker.take_job(RunnerId::new(), registration).is_none());
    assert!(broker.take_job(runner, RegistrationId::new()).is_none());
    assert_eq!(
        broker.take_job(runner, registration).unwrap().command,
        command
    );
    assert!(broker.take_job(runner, registration).is_none());
    assert!(!broker.complete(runner, RegistrationId::new(), id, Preview::FileUnavailable));
    assert!(broker.complete(
        runner,
        registration,
        id,
        Preview::Text {
            content: "worktree text".into()
        }
    ));
    assert!(
        matches!(received.try_recv(), Ok(Preview::Text { content }) if content == "worktree text")
    );
    drop(cleanup);
    assert!(broker.pending.lock().unwrap().is_empty());
}
