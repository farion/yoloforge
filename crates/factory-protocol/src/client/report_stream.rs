use super::*;
use futures_util::{SinkExt, StreamExt};
use reqwest_websocket::{Message, RequestBuilderExt, WebSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::sync::Mutex;

struct Live {
    runner: RunnerId,
    registration: RegistrationId,
    last: Instant,
    socket: WebSocket,
}

pub(super) struct Streams {
    client: Client,
    enabled: AtomicBool,
    // Independent delivery: a slow statistics upload cannot delay the live tail.
    archive: [Mutex<Option<Live>>; 2],
    statistics: Mutex<Option<Live>>,
    navigation: Mutex<Option<Live>>,
    execution: [Mutex<Option<Live>>; 4],
}

impl Streams {
    pub(super) fn new(client: Client) -> Self {
        Self {
            client,
            enabled: AtomicBool::new(false),
            archive: Default::default(),
            statistics: Default::default(),
            navigation: Default::default(),
            execution: Default::default(),
        }
    }

    pub(super) fn enable(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }

    // None means no report was sent: old server, incompatible proxy or a
    // concurrent writer. After send, only the durable caller may decide to retry.
    pub(super) async fn report<T: serde::de::DeserializeOwned>(
        &self,
        base: &str,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        kind: ReportKind,
        body: &(impl serde::Serialize + Sync),
    ) -> Option<Result<T, ClientError>> {
        if !self.enabled.load(Ordering::Acquire) {
            return None;
        }
        // A receipt belongs to exactly one writer. Reuse an idle socket first
        // and open additional ones lazily when independent commands overlap.
        let lanes: &[Mutex<Option<Live>>] = match kind {
            ReportKind::Archive => &self.archive,
            ReportKind::Statistics => std::slice::from_ref(&self.statistics),
            ReportKind::Navigation | ReportKind::Subagent => std::slice::from_ref(&self.navigation),
            _ => &self.execution,
        };
        let mut slot = lanes.iter().find_map(|lane| lane.try_lock().ok())?;
        let json = serde_json::to_string(&(id, kind, body)).ok()?;
        if json.len() > 9 * 1024 * 1024 {
            return None;
        }
        let frame = match super::requests_sessions::compressed(json.as_bytes()) {
            Ok(Some(bytes)) => Message::Binary(bytes.into()),
            _ => Message::Text(json),
        };
        // Taking the socket before awaiting I/O makes cancellation safe. A
        // late receipt can never be consumed by the following report.
        let mut live = match slot.take().filter(|v| {
            v.runner == runner
                && v.registration == registration
                && v.last.elapsed() < Duration::from_secs(75)
        }) {
            Some(live) => live,
            None => {
                let open = async {
                    self.client
                        .get(format!("{base}/v1/runners/{runner}/reports"))
                        .header(RUNNER_HEADER, registration.to_string())
                        .upgrade()
                        .send()
                        .await?
                        .into_websocket()
                        .await
                };
                let Ok(Ok(socket)) = tokio::time::timeout(Duration::from_secs(5), open).await
                else {
                    self.enable(false);
                    return None;
                };
                Live {
                    runner,
                    registration,
                    last: Instant::now(),
                    socket,
                }
            }
        };
        let exchange = async {
            live.socket
                .send(frame)
                .await
                .map_err(|e| ClientError::Transport(e.to_string()))?;
            while let Some(message) = live.socket.next().await {
                match message.map_err(|e| ClientError::Transport(e.to_string()))? {
                    Message::Text(text) => {
                        return serde_json::from_str::<(u16, serde_json::Value)>(&text)
                            .map_err(|_| ClientError::InvalidResponse)
                    }
                    Message::Ping(_) | Message::Pong(_) => continue,
                    _ => break,
                }
            }
            Err(ClientError::Transport(
                "Report connection closed before receipt".into(),
            ))
        };
        let (code, value) = match tokio::time::timeout(Duration::from_secs(5), exchange).await {
            Ok(Ok(receipt)) => receipt,
            Ok(Err(error)) => return Some(Err(error)),
            Err(_) => return Some(Err(ClientError::RequestTimeout)),
        };
        live.last = Instant::now();
        *slot = Some(live);
        let Ok(status) = StatusCode::from_u16(code) else {
            return Some(Err(ClientError::InvalidResponse));
        };
        if status.is_success() {
            return Some(serde_json::from_value(value).map_err(|_| ClientError::InvalidResponse));
        }
        let error = serde_json::from_value::<ApiError>(value).ok();
        Some(Err(ClientError::Http {
            status,
            current_revision: error.as_ref().and_then(|e| e.current_revision),
            detail: Some(http_failure_detail("/reports", error.as_ref())),
            code: error.map(|e| e.code),
        }))
    }
}
