use super::*;
// An archive batch carries up to 8 MiB of native JSON, plus its SSE/window
// envelope and position keys. The old header-only feed bound was 2 MiB.
const MAX_EVENT_FRAME_BYTES: usize = 9 * 1024 * 1024;
pub struct EventFeed {
    response: reqwest::Response,
    buffer: Vec<u8>,
    cursor: u64,
}
impl FactoryClient {
    pub async fn event_stream(&self, after: u64) -> Result<EventFeed, ClientError> {
        self.feed_at("/v1/events/stream", after).await
    }
    pub async fn desktop_event_stream(&self, after: u64) -> Result<EventFeed, ClientError> {
        self.feed_at("/v1/desktop/events/stream", after).await
    }
    async fn feed_at(&self, path: &str, after: u64) -> Result<EventFeed, ClientError> {
        let response = self
            .streams
            .get(format!("{}{path}", self.base))
            .header("last-event-id", after.to_string())
            .timeout(Duration::from_secs(3600))
            .send()
            .await
            .map_err(ClientError::request)?;
        if !response.status().is_success() {
            let status = response.status();
            let error = response.json::<ApiError>().await.ok();
            let detail = Some(http_failure_detail(path, error.as_ref()));
            return Err(ClientError::Http {
                status,
                code: error.as_ref().map(|e| e.code.clone()),
                current_revision: error.and_then(|e| e.current_revision),
                detail,
            });
        }
        Ok(EventFeed {
            response,
            buffer: Vec::new(),
            cursor: after,
        })
    }
}
fn frame(buffer: &mut Vec<u8>) -> Option<Vec<u8>> {
    let lf = buffer.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
    let crlf = buffer
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, 4));
    let (index, len) = lf.into_iter().chain(crlf).min_by_key(|v| v.0)?;
    let value = buffer[..index].to_vec();
    buffer.drain(..index + len);
    Some(value)
}
fn fields(bytes: &[u8]) -> Result<(Option<u64>, Option<String>, String), ClientError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ClientError::InvalidResponse)?;
    let mut id = None;
    let mut event = None;
    let mut data = Vec::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("id:") {
            id = value.trim().parse::<u64>().ok();
        }
        if let Some(value) = line.strip_prefix("data:") {
            data.push(value.strip_prefix(' ').unwrap_or(value));
        }
        if let Some(value) = line.strip_prefix("event:") {
            event = Some(value.trim().to_owned());
        }
    }
    Ok((id, event, data.join("\n")))
}

fn parse(bytes: &[u8], cursor: u64) -> Result<Option<FactoryEvent>, ClientError> {
    let (id, _, data) = fields(bytes)?;
    if data.is_empty() {
        return Ok(None);
    }
    let event: FactoryEvent =
        serde_json::from_str(&data).map_err(|_| ClientError::InvalidResponse)?;
    if id != Some(event.sequence) || event.sequence <= cursor {
        return Err(ClientError::InvalidResponse);
    }
    Ok(Some(event))
}

fn queue_frame<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
    path: &str,
) -> Result<Option<T>, ClientError> {
    let (_, event, data) = fields(bytes)?;
    if data.is_empty() {
        return Ok(None);
    }
    if event.as_deref() == Some("error") {
        #[derive(serde::Deserialize)]
        struct Failure {
            status: u16,
            error: ApiError,
        }
        let failure: Failure =
            serde_json::from_str(&data).map_err(|_| ClientError::InvalidResponse)?;
        let detail = http_failure_detail(path, Some(&failure.error));
        let current_revision = failure.error.current_revision;
        let code = failure.error.code;
        return Err(ClientError::Http {
            status: reqwest::StatusCode::from_u16(failure.status)
                .map_err(|_| ClientError::InvalidResponse)?,
            code: Some(code),
            current_revision,
            detail: Some(detail),
        });
    }
    serde_json::from_str(&data)
        .map(Some)
        .map_err(|_| ClientError::InvalidResponse)
}

pub(super) async fn queue_value<T: serde::de::DeserializeOwned>(
    mut response: reqwest::Response,
) -> Result<T, ClientError> {
    let mut buffer = Vec::new();
    let path = response.url().path().to_owned();
    loop {
        while let Some(bytes) = frame(&mut buffer) {
            if let Some(value) = queue_frame(&bytes, &path)? {
                return Ok(value);
            }
        }
        let chunk = response
            .chunk()
            .await
            .map_err(ClientError::request)?
            .ok_or(ClientError::InvalidResponse)?;
        // As with the JSON queue response, payload size is governed by the
        // existing command limits, not the smaller event-history frame limit.
        buffer.extend_from_slice(&chunk);
    }
}
impl EventFeed {
    pub async fn next(&mut self) -> Result<Option<FactoryEvent>, ClientError> {
        loop {
            if let Some(bytes) = frame(&mut self.buffer) {
                if let Some(event) = parse(&bytes, self.cursor)? {
                    self.cursor = event.sequence;
                    return Ok(Some(event));
                }
                continue;
            }
            let Some(chunk) = self.response.chunk().await.map_err(ClientError::request)? else {
                return if self.buffer.is_empty() {
                    Ok(None)
                } else {
                    Err(ClientError::InvalidResponse)
                };
            };
            if self.buffer.len() + chunk.len() > MAX_EVENT_FRAME_BYTES {
                return Err(ClientError::InvalidResponse);
            }
            self.buffer.extend_from_slice(&chunk);
        }
    }
}
#[cfg(test)]
#[path = "../../tests/unit/client/live/queue_tests.rs"]
mod queue_tests;
#[cfg(test)]
#[path = "../../tests/unit/client/live/stream_timeout_tests.rs"]
mod stream_timeout_tests;
#[cfg(test)]
#[path = "../../tests/unit/client/live/tests.rs"]
mod tests;
