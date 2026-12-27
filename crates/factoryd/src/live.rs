use super::*;
use axum::response::sse::{Event, KeepAlive, Sse};
use std::{collections::VecDeque, convert::Infallible, time::Duration};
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
    pending: VecDeque<FactoryEvent>,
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
            desktop: headers_only.then(|| headers.get("x-factory-client-id")
                .and_then(|value| value.to_str().ok()).and_then(|value| value.parse().ok())).flatten(),
            app,
            principal,
            cursor,
            pending: VecDeque::new(),
        },
        |mut feed| async move {
            loop {
                let store = feed.app.store.clone();
                let changed = store.events_changed().notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                if feed.app.stopping.load(std::sync::atomic::Ordering::Relaxed) {
                    return None;
                }
                if let Some(desktop) = feed.desktop {
                    feed.app.store.sync_desktop_connected(desktop);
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
                        .json_data(&event)
                        .ok()?;
                    return Some((Ok::<_, Infallible>(output), feed));
                }
                let store = feed.app.store.clone();
                let cursor = feed.cursor;
                let headers_only = feed.headers_only;
                let page = tokio::task::spawn_blocking(move || {
                    if headers_only {
                        store.desktop_stream_events(cursor, 100)
                    } else {
                        store.events(cursor, 100)
                    }
                })
                .await
                .ok()?
                .ok()?;
                feed.pending = page.events.into();
                if feed.pending.is_empty() {
                    // Committed events (including standalone journal writes) and
                    // reconnects wake this stream through PostgreSQL NOTIFY.
                    // Only the transport-presence lease needs a timer; renewing
                    // it must not query event history or device authorization.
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
        },
    );
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(10)))
        .into_response()
}
