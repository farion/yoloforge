//! Ordered live reports. The HTTP handlers remain authoritative for ownership,
//! validation, database transactions and receipts, including old outbox replays.
use super::*;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use factory_protocol::ReportKind;
use std::io::Read;

const BODY: usize = 9 * 1024 * 1024;
const FRAME: usize = BODY + 128;

pub(super) async fn connect(
    State(app): State<App>,
    Path(runner): Path<RunnerId>,
    headers: HeaderMap,
    axum::Extension(principal): axum::Extension<Principal>,
    ws: WebSocketUpgrade,
) -> Response {
    if let Err(e) = work_routes::runner_access(&app, runner, &headers).await {
        return *e;
    }
    ws.max_frame_size(FRAME)
        .max_message_size(FRAME)
        .on_upgrade(move |socket| serve(socket, app, runner, headers, principal))
}

fn decode(frame: Message) -> Option<Vec<u8>> {
    match frame {
        Message::Text(text) => Some(text.as_bytes().to_vec()),
        Message::Binary(bytes) => {
            let mut raw = Vec::new();
            flate2::read::GzDecoder::new(bytes.as_ref())
                .take(FRAME as u64 + 1)
                .read_to_end(&mut raw)
                .ok()?;
            (raw.len() <= FRAME).then_some(raw)
        }
        _ => None,
    }
}

async fn serve(
    mut socket: WebSocket,
    app: App,
    runner: RunnerId,
    headers: HeaderMap,
    principal: Principal,
) {
    while let Ok(Some(Ok(frame))) =
        tokio::time::timeout(std::time::Duration::from_secs(90), socket.recv()).await
    {
        if matches!(frame, Message::Ping(_) | Message::Pong(_)) {
            continue;
        }
        if app.stopping.load(std::sync::atomic::Ordering::Acquire) {
            break;
        }
        let (device, store) = (principal.clone(), app.store.clone());
        let Ok(Some(raw)) = tokio::task::spawn_blocking(move || {
            if !device.active(&store) {
                return None;
            }
            decode(frame)
        })
        .await
        else {
            break;
        };
        let response = dispatch(app.clone(), runner, headers.clone(), &raw).await;
        let status = response.status().as_u16();
        let Ok(body) = axum::body::to_bytes(response.into_body(), 32 * 1024 * 1024).await else {
            break;
        };
        let value = serde_json::from_slice::<&serde_json::value::RawValue>(&body).ok();
        let Ok(reply) = serde_json::to_string(&(status, value)) else {
            break;
        };
        if socket.send(Message::Text(reply.into())).await.is_err() {
            break;
        }
    }
}

async fn dispatch(app: App, runner: RunnerId, headers: HeaderMap, raw: &[u8]) -> Response {
    let Ok((id, kind, body)) =
        serde_json::from_slice::<(CommandId, ReportKind, &serde_json::value::RawValue)>(raw)
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let limit = match kind {
        ReportKind::Statistics => factory_protocol::statistics::IMPORT_BYTES,
        ReportKind::Archive | ReportKind::Navigation | ReportKind::Subagent => BODY,
        _ => 2 * 1024 * 1024,
    };
    if body.get().len() > limit {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let path = Path((runner, id));
    macro_rules! payload {
        () => {
            match serde_json::from_str(body.get()) {
                Ok(value) => Json(value),
                Err(_) => return StatusCode::BAD_REQUEST.into_response(),
            }
        };
    }
    match kind {
        ReportKind::Archive => {
            archive_routes::write(State(app), path, headers, Ok(payload!())).await
        }
        ReportKind::Navigation => {
            archive_routes::navigation(State(app), path, headers, payload!()).await
        }
        ReportKind::Statistics => {
            archive_routes::statistics_source(State(app), path, headers, payload!()).await
        }
        ReportKind::Subagent => {
            archive_routes::write_subagent(State(app), path, headers, payload!()).await
        }
        ReportKind::Control => {
            work_routes::runner_control(State(app), path, headers, Query(payload!().0)).await
        }
        ReportKind::Termination => {
            termination_routes::runner_read(State(app), path, headers, Query(payload!().0)).await
        }
        ReportKind::Compaction => {
            compaction_routes::runner_read(State(app), path, headers, Query(payload!().0)).await
        }
        ReportKind::Interrupt => {
            work_routes::poll_session_interrupt(State(app), path, headers, Ok(payload!())).await
        }
        ReportKind::Selection => {
            work_routes::poll_session_selection(State(app), path, headers, Ok(payload!())).await
        }
        ReportKind::PromptQueue => {
            work_routes::poll_session_prompt_queue(State(app), path, headers, Ok(payload!())).await
        }
        ReportKind::Questions => {
            work_routes::sync_questions(State(app), path, headers, Ok(payload!())).await
        }
        ReportKind::Observe => {
            work_routes::observe_agent(State(app), path, headers, Ok(payload!())).await
        }
        ReportKind::Excerpt => {
            work_routes::report_excerpt(State(app), path, headers, Ok(payload!())).await
        }
    }
}
