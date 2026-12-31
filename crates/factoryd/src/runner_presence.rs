//! One continuous transport per registration. Queue deliveries are not disconnects.
use super::*;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::StreamExt;

#[derive(Default)]
pub(super) struct Transport {
    generation: u64,
    online: bool,
    replacement_attempt: Option<Instant>,
}
impl Transport {
    pub(super) fn replacement_attempt(&mut self) {
        self.replacement_attempt = Some(Instant::now());
    }
    pub(super) fn starting(&self) -> bool {
        // Conflicting registrations retry every three seconds. A crashed
        // replacement must not leave the previous runner loading forever.
        self.disconnected()
            && self
                .replacement_attempt
                .is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(12))
    }
    pub(super) fn disconnected(&self) -> bool {
        self.generation != 0 && !self.online
    }
    pub(super) fn startup_error(&self) -> Option<String> {
        (self.disconnected() && self.replacement_attempt.is_some() && !self.starting()).then(||
            "Die neue Runner-Instanz hat die Anmeldung nicht fortgesetzt. Prozess und Factory-Verbindung prüfen.".into())
    }
    fn connect(&mut self, generation: u64) {
        self.generation = generation;
        self.online = true;
        self.replacement_attempt = None;
    }
    fn disconnect(&mut self, generation: u64) -> bool {
        if self.generation != generation || !self.online {
            return false;
        }
        self.online = false;
        true
    }
}

struct Connected {
    app: App,
    runner: RunnerId,
    registration: RegistrationId,
    generation: u64,
}
impl Drop for Connected {
    fn drop(&mut self) {
        let (app, runner, registration, generation) = (
            self.app.clone(),
            self.runner,
            self.registration,
            self.generation,
        );
        tokio::spawn(async move {
            let changed = {
                let mut registry = app.registry.write().await;
                let changed = registry
                    .entries
                    .get_mut(&runner)
                    .filter(|entry| entry.registration == registration)
                    .is_some_and(|entry| entry.presence.disconnect(generation));
                if changed {
                    registry.revision.0 += 1;
                }
                changed
            };
            if !changed {
                return;
            }
            app.store.signal_sync_event();
            let store = app.store.clone();
            if let Err(error) = tokio::task::spawn_blocking(move || {
                store.set_runner_presence(runner, generation, false)
            })
            .await
            .unwrap_or(Err(StoreError::Internal))
            {
                eprintln!("Runner {runner} transport disconnect persistence failed: {error:?}");
            }
        });
    }
}

pub(super) async fn connect(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::Extension(principal): axum::Extension<Principal>,
) -> Response {
    let guard = match current_runner_registration(&app.registry, runner, &headers).await {
        Ok(g) => g,
        Err(e) => return *e,
    };
    let registration = guard.entries[&runner].registration;
    drop(guard);
    let mut changes = app.store.sync_events();
    let generation = {
        let mut registry = app.registry.write().await;
        registry.revision.0 += 1;
        let generation = registry.revision.0;
        let Some(entry) = registry
            .entries
            .get_mut(&runner)
            .filter(|entry| !entry.departed && entry.registration == registration)
        else {
            return error(
                StatusCode::CONFLICT,
                ErrorCode::RegistrationExpired,
                "Runner registration changed",
            );
        };
        entry.presence.connect(generation);
        entry.seen = Instant::now();
        generation
    };
    let connected = Connected {
        app: app.clone(),
        runner,
        registration,
        generation,
    };
    let store = app.store.clone();
    match tokio::task::spawn_blocking(move || store.set_runner_presence(runner, generation, true))
        .await
    {
        Ok(Ok(())) => {}
        Ok(Err(err)) => return db_error(err, RequestId::new()),
        Err(_) => return db_error(StoreError::Internal, RequestId::new()),
    }
    app.store.signal_sync_event();
    let events = transport_events(connected, async move {
        loop {
            if app.stopping.load(std::sync::atomic::Ordering::Acquire)
                || changes.changed().await.is_err()
            {
                break;
            }
            let current = {
                let registry = app.registry.read().await;
                registry.entries.get(&runner).is_some_and(|entry| {
                    !entry.departed
                        && entry.registration == registration
                        && entry.presence.generation == generation
                })
            };
            if !current || app.stopping.load(std::sync::atomic::Ordering::Acquire) {
                break;
            }
            let store = app.store.clone();
            let principal = principal.clone();
            if !tokio::task::spawn_blocking(move || principal.active(&store))
                .await
                .unwrap_or(false)
            {
                break;
            }
        }
    });
    (
        [("x-accel-buffering", "no"), ("cache-control", "no-cache")],
        Sse::new(events).keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(30))),
    )
        .into_response()
}

fn transport_events<G: Send + 'static>(
    connected: G,
    closed: impl std::future::Future<Output = ()> + Send + 'static,
) -> impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>> + Send {
    futures_util::stream::once(async {
        Ok::<_, std::convert::Infallible>(Event::default().event("connected").data("1"))
    })
    .chain(futures_util::stream::once(async move {
        let _connected = connected;
        closed.await;
        Ok(Event::default().event("disconnected").data("1"))
    }))
}

#[cfg(test)]
#[path = "../tests/unit/runner_presence_tests.rs"]
mod tests;
