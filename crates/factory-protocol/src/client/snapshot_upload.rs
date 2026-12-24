//! Receipt-first delivery: lost responses never require another full pack.
use super::*;
use std::{collections::HashMap, sync::{Arc, Mutex}, time::Instant};

#[derive(Clone, Default)]
pub(super) struct Uploads(Arc<Mutex<HashMap<(RunnerId, CommandId), Retry>>>);

struct Retry {
    running: bool,
    failures: u32,
    after: Instant,
    error: String,
}

struct Attempt {
    uploads: Uploads,
    key: (RunnerId, CommandId),
    finished: bool,
}

fn backoff(failures: u32, server: Option<Duration>) -> Duration {
    Duration::from_secs(2u64.saturating_pow(failures.min(6)).min(60))
        .max(server.unwrap_or_default())
}

impl Uploads {
    fn ready(&self, runner: RunnerId, command: CommandId, now: Instant) -> anyhow::Result<()> {
        let uploads = self.0.lock().unwrap();
        if let Some(retry) = uploads.get(&(runner, command)) {
            anyhow::ensure!(!retry.running, "Snapshot delivery {command} already running");
            anyhow::ensure!(now >= retry.after,
                "Snapshot delivery {command} waiting before automatic retry: {}", retry.error);
        }
        Ok(())
    }

    fn begin(&self, runner: RunnerId, command: CommandId, now: Instant) -> anyhow::Result<Attempt> {
        let key = (runner, command);
        let mut uploads = self.0.lock().unwrap();
        let retry = uploads.entry(key).or_insert_with(|| Retry {
            running: false, failures: 0, after: now,
            error: "Snapshot upload interrupted; checking the stored receipt on retry".into(),
        });
        anyhow::ensure!(!retry.running, "Snapshot delivery {command} already running");
        anyhow::ensure!(now >= retry.after,
            "Snapshot delivery {command} waiting before automatic retry: {}", retry.error);
        retry.running = true;
        Ok(Attempt { uploads: self.clone(), key, finished: false })
    }
}

impl Attempt {
    fn finish(mut self, result: &anyhow::Result<BundleReceipt>, server: Option<Duration>) {
        let mut uploads = self.uploads.0.lock().unwrap();
        if let Err(error) = result {
            let retry = uploads.get_mut(&self.key).unwrap();
            retry.running = false;
            retry.failures = retry.failures.saturating_add(1);
            retry.after = Instant::now() + backoff(retry.failures, server.map(|delay|
                delay.min(Duration::from_secs(86_400))));
            retry.error = format!("{error:#}");
        } else {
            uploads.remove(&self.key);
        }
        self.finished = true;
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if !self.finished {
            let mut uploads = self.uploads.0.lock().unwrap();
            let retry = uploads.get_mut(&self.key).unwrap();
            retry.running = false;
            retry.failures = retry.failures.saturating_add(1);
            retry.after = Instant::now() + backoff(retry.failures, None);
        }
    }
}

async fn decode<T: serde::de::DeserializeOwned>(
    response: Result<reqwest::Response, reqwest::Error>,
    retry_after: &mut Option<Duration>,
) -> anyhow::Result<T> {
    let response = response.map_err(|error| {
        let kind = if error.is_timeout() { ClientError::RequestTimeout } else { ClientError::Transport };
        anyhow::Error::new(kind).context(error.to_string())
    })?;
    let status = response.status();
    *retry_after = response.headers().get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok()).and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs);
    if !status.is_success() {
        let path = response.url().path().to_owned();
        let body = response.bytes().await?;
        let api = serde_json::from_slice::<ApiError>(&body).ok();
        let message = api.as_ref().map(|error| error.message.clone())
            .unwrap_or_else(|| String::from_utf8_lossy(&body).chars().take(2048).collect());
        return Err(anyhow::Error::new(ClientError::Http {
            status, code: api.as_ref().map(|error| error.code.clone()),
            current_revision: api.and_then(|error| error.current_revision),
            detail: Some(path),
        }).context(message));
    }
    Ok(response.json::<T>().await?)
}

impl FactoryClient {
    /// Avoid reading a multi-MiB journal bundle while another lane is sending
    /// it, or while the shared overload backoff is still active.
    pub fn snapshot_delivery_ready(&self, runner: RunnerId, id: CommandId) -> anyhow::Result<()> {
        self.snapshot_uploads.ready(runner, id, Instant::now())
    }

    pub(super) async fn deliver_snapshot(&self, runner: RunnerId, registration: RegistrationId,
        id: CommandId, epoch: u64, snapshot: Option<&str>, bytes: Vec<u8>,
    ) -> anyhow::Result<BundleReceipt> {
        let attempt = self.snapshot_uploads.begin(runner, id, Instant::now())?;
        let mut retry_after = None;
        let result = async {
            let url = format!("{}/v1/runners/{runner}/commands/{id}/checkpoint-bundle", self.base);
            let query = |request: reqwest::RequestBuilder| {
                let request = request.header(RUNNER_HEADER, registration.to_string())
                    .query(&[("epoch", epoch)]);
                if let Some(snapshot) = snapshot { request.query(&[("snapshot", snapshot)]) } else { request }
            };
            let receipt: Option<BundleReceipt> = decode(
                query(self.http.get(format!("{url}/receipt"))).send().await, &mut retry_after).await?;
            if let Some(receipt) = receipt { return Ok(receipt); }
            // Separate from the five-second control-plane client. A finite
            // whole-request deadline still recovers from a stalled connection.
            decode(query(self.bundles.post(url)).timeout(Duration::from_secs(360))
                .body(bytes).send().await, &mut retry_after).await
        }.await;
        attempt.finish(&result, retry_after);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn server(replies: Vec<(&'static str, &'static str, Duration)>)
        -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let mut requests = Vec::new();
            for (headers, body, delay) in replies {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                loop {
                    let mut chunk = [0; 4096];
                    let size = socket.read(&mut chunk).await.unwrap();
                    assert!(size > 0);
                    request.extend_from_slice(&chunk[..size]);
                    if let Some(end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&request[..end]);
                        let length = header.lines().find_map(|line|
                            line.to_ascii_lowercase().strip_prefix("content-length: ")
                                .and_then(|value| value.parse::<usize>().ok())).unwrap_or(0);
                        if request.len() >= end + 4 + length { break; }
                    }
                }
                requests.push(String::from_utf8(request).unwrap());
                tokio::time::sleep(delay).await;
                if headers != "disconnect" {
                    socket.write_all(format!("HTTP/1.1 {headers}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()).as_bytes()).await.unwrap();
                }
            }
            requests
        });
        (base, task)
    }

    fn client(base: String) -> FactoryClient {
        FactoryClient {
            http: Client::builder().no_proxy().timeout(Duration::from_millis(100)).build().unwrap(),
            bundles: Client::builder().no_proxy().build().unwrap(),
            base, ping_ms: Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            snapshot_uploads: Default::default(),
            git_headers: Default::default(),
        }
    }

    #[tokio::test]
    async fn snapshot_delivery_lost_response_recovers_by_receipt_without_reupload() {
        let receipt = r#"{"sha256":"saved","bytes":7}"#;
        let (base, worker) = server(vec![
            ("200 OK", "null", Duration::ZERO),
            ("disconnect", "", Duration::ZERO),
            ("200 OK", receipt, Duration::ZERO),
        ]).await;
        let client = client(base);
        let (runner, registration, id) = (RunnerId::new(), RegistrationId::new(), CommandId::new());
        assert!(client.upload_snapshot_bundle(runner, registration, id, 1, None, b"journal".to_vec()).await.is_err());
        assert!(client.snapshot_delivery_ready(runner, id).is_err());
        client.snapshot_uploads.0.lock().unwrap().get_mut(&(runner, id)).unwrap().after = Instant::now();
        let saved = client.clone().upload_snapshot_bundle(runner, registration, id, 1, None, b"journal".to_vec())
            .await.unwrap();
        assert_eq!(saved.sha256, "saved");
        let requests = worker.await.unwrap();
        assert!(requests[0].starts_with("GET ") && requests[0].contains("/receipt?epoch=1"));
        assert!(requests[1].starts_with("POST ") && requests[1].ends_with("journal"));
        assert!(requests[2].starts_with("GET "));
        assert!(requests.iter().all(|request| request.contains(&registration.to_string())));
    }

    #[tokio::test]
    async fn snapshot_delivery_uses_bulk_deadline_not_control_deadline() {
        let (base, worker) = server(vec![
            ("200 OK", "null", Duration::ZERO),
            ("200 OK", r#"{"sha256":"saved","bytes":7}"#, Duration::from_millis(180)),
        ]).await;
        let client = client(base);
        client.upload_snapshot_bundle(RunnerId::new(), RegistrationId::new(), CommandId::new(),
            1, Some("commit"), b"journal".to_vec()).await.unwrap();
        let requests = worker.await.unwrap();
        assert!(requests.iter().all(|request| request.contains("snapshot=commit")));
    }

    #[tokio::test]
    async fn snapshot_delivery_preserves_server_failure_and_retry_after_across_lanes() {
        let (base, worker) = server(vec![("503 Service Unavailable\r\nRetry-After: 90",
            r#"{"code":"internal","message":"Snapshot upload capacity busy; retry this upload","request_id":"00000000-0000-0000-0000-000000000001","current_revision":null}"#,
            Duration::ZERO)]).await;
        let client = client(base);
        let (runner, registration, id) = (RunnerId::new(), RegistrationId::new(), CommandId::new());
        let error = client.upload_snapshot_bundle(runner, registration, id, 1, None, vec![1]).await.unwrap_err();
        assert!(format!("{error:#}").contains("Snapshot upload capacity busy"));
        assert!(format!("{error:#}").contains("503"));
        assert!(matches!(error.downcast_ref::<ClientError>(),
            Some(ClientError::Http { code: Some(ErrorCode::Internal), .. })));
        let clone = client.clone();
        assert!(clone.snapshot_uploads.ready(runner, id, Instant::now() + Duration::from_secs(60)).is_err());
        let retry = clone.upload_snapshot_bundle(runner, registration, id, 1, None, vec![1]).await.unwrap_err();
        assert!(retry.to_string().contains("Snapshot upload capacity busy"));
        assert_eq!(worker.await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn snapshot_delivery_preserves_non_json_gateway_failure() {
        let (base, worker) = server(vec![("502 Bad Gateway",
            "upstream reset before response headers", Duration::ZERO)]).await;
        let client=client(base);
        let error=client.upload_snapshot_bundle(RunnerId::new(),RegistrationId::new(),
            CommandId::new(),1,None,vec![1]).await.unwrap_err();
        let diagnostic=format!("{error:#}");
        assert!(diagnostic.contains("502"));
        assert!(diagnostic.contains("upstream reset before response headers"));
        worker.await.unwrap();
    }

    #[test]
    fn snapshot_delivery_single_flight_backoff_cancellation_and_recovery() {
        let uploads = Uploads::default();
        let clone = uploads.clone();
        let runner = RunnerId::new();
        let id = CommandId::new();
        let now = Instant::now();
        let attempt = uploads.begin(runner, id, now).unwrap();
        assert!(clone.begin(runner, id, now).is_err());
        let failure = Err(anyhow::anyhow!("HTTP 503: writer busy"));
        attempt.finish(&failure, Some(Duration::from_secs(90)));
        assert!(clone.begin(runner, id, now + Duration::from_secs(60))
            .err().unwrap().to_string().contains("writer busy"));
        let attempt = clone.begin(runner, id, Instant::now() + Duration::from_secs(91)).unwrap();
        drop(attempt);
        assert!(uploads.begin(runner, id, Instant::now()).is_err());
        let attempt = uploads.begin(runner, id, Instant::now() + Duration::from_secs(120)).unwrap();
        attempt.finish(&Ok(BundleReceipt { sha256: "unchanged".into(), bytes: 42 }), None);
        assert!(uploads.0.lock().unwrap().is_empty());
        assert!(uploads.begin(runner, id, Instant::now()).is_ok());
    }
}
