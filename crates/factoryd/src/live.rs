use super::*;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::FutureExt;
use std::{collections::VecDeque, convert::Infallible, time::Duration};
type Wake = futures_util::future::Shared<std::pin::Pin<Box<tokio::sync::futures::OwnedNotified>>>;
type Page = tokio::sync::OnceCell<Option<(VecDeque<Arc<FactoryEvent>>, Option<Wake>)>>;

#[derive(Clone, Default)]
pub(super) struct Pages(
    Arc<tokio::sync::Mutex<std::collections::HashMap<(bool, u64), std::sync::Weak<Page>>>>,
);

impl Pages {
    // Only overlap identical reads. A later subscriber must obtain a fresh
    // snapshot even if a slow peer is still sending the previous page.
    async fn join(&self, headers_only: bool, cursor: u64) -> Arc<Page> {
        let mut pages = self.0.lock().await;
        pages.retain(|_, page| page.strong_count() != 0);
        let slot = pages.entry((headers_only, cursor)).or_default();
        if let Some(page) = slot.upgrade().filter(|page| !page.initialized()) {
            return page;
        }
        let page = Arc::new(Page::new());
        *slot = Arc::downgrade(&page);
        page
    }
}
#[derive(serde::Deserialize)]
pub(super) struct EventCursor {
    #[serde(default)]
    after: u64,
}
struct Feed {
    headers_only: bool,
    desktop: Option<RequestId>,
    app: App,
    principal: Principal,
    cursor: u64,
    pending: VecDeque<Arc<FactoryEvent>>,
    caught_up: Option<Wake>,
}
pub(super) async fn event_stream(
    State(app): State<App>,
    axum::Extension(principal): axum::Extension<Principal>,
    headers: HeaderMap,
    Query(query): Query<EventCursor>,
) -> Response {
    stream_response(app, principal, headers, query, false).await
}
pub(super) async fn desktop_event_stream(
    State(app): State<App>,
    axum::Extension(principal): axum::Extension<Principal>,
    headers: HeaderMap,
    Query(query): Query<EventCursor>,
) -> Response {
    stream_response(app, principal, headers, query, true).await
}
async fn stream_response(
    app: App,
    principal: Principal,
    headers: HeaderMap,
    query: EventCursor,
    headers_only: bool,
) -> Response {
    let cursor = match headers.get("last-event-id") {
        Some(v) => match v.to_str().ok().and_then(|s| s.parse::<u64>().ok()) {
            Some(v) => v,
            None => {
                return error(
                    StatusCode::BAD_REQUEST,
                    ErrorCode::InvalidRequest,
                    "Invalid event cursor",
                )
            }
        },
        None => query.after,
    };
    if cursor > i64::MAX as u64 {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid event cursor",
        );
    }
    let stream = futures_util::stream::unfold(
        Feed {
            headers_only,
            desktop: headers_only
                .then(|| {
                    headers
                        .get("x-factory-client-id")
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.parse().ok())
                })
                .flatten(),
            app,
            principal,
            cursor,
            pending: VecDeque::new(),
            caught_up: None,
        },
        |mut feed| async move {
            loop {
                if feed.app.stopping.load(std::sync::atomic::Ordering::Relaxed) {
                    return None;
                }
                if let Some(desktop) = feed.desktop {
                    feed.app.store.sync_desktop_connected(desktop);
                }
                if feed.pending.is_empty() {
                    if let Some(mut changed) = feed.caught_up.take() {
                        loop {
                            if feed.app.stopping.load(std::sync::atomic::Ordering::Relaxed) {
                                return None;
                            }
                            tokio::select! {
                                _=&mut changed=>break,
                                _=tokio::time::sleep(Duration::from_secs(10))=>{
                                    if let Some(desktop)=feed.desktop {
                                        feed.app.store.sync_desktop_connected(desktop);
                                    }
                                },
                            }
                        }
                    }
                }
                let store = feed.app.store.clone();
                let principal = feed.principal.clone();
                if !tokio::task::spawn_blocking(move || principal.active(&store))
                    .await
                    .unwrap_or(false)
                {
                    return None;
                }
                if let Some(event) = feed.pending.pop_front() {
                    feed.cursor = event.sequence;
                    let output = Event::default()
                        .id(event.sequence.to_string())
                        .event("factory")
                        .json_data(event.as_ref())
                        .ok()?;
                    return Some((Ok::<_, Infallible>(output), feed));
                }
                let store = feed.app.store.clone();
                let cursor = feed.cursor;
                let headers_only = feed.headers_only;
                let read = feed.app.live_pages.join(headers_only, cursor).await;
                let (events, wake) = read
                    .get_or_init(|| async move {
                        // Even subscribers joining after a concurrent commit need
                        // the notification armed BEFORE the shared snapshot.
                        let mut changed = Box::pin(store.events_changed().clone().notified_owned());
                        changed.as_mut().enable();
                        let limit = if headers_only { 4 } else { 100 };
                        let page = tokio::task::spawn_blocking(move || {
                            if headers_only {
                                store.desktop_stream_events(cursor, limit)
                            } else {
                                store.events(cursor, limit)
                            }
                        })
                        .await
                        .ok()?
                        .ok()?;
                        let wake = (page.events.len() < limit as usize).then(|| changed.shared());
                        Some((page.events.into_iter().map(Arc::new).collect(), wake))
                    })
                    .await
                    .as_ref()?;
                feed.caught_up = wake.clone();
                feed.pending = events.clone();
            }
        },
    );
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response()
}

#[cfg(test)]
#[path = "../tests/unit/live_pages.rs"]
mod tests;
