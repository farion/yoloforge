//! Receipt-first delivery: lost responses never require another full pack.
use super::*;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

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
            anyhow::ensure!(
                !retry.running,
                "Snapshot delivery {command} already running"
            );
            anyhow::ensure!(
                now >= retry.after,
                "Snapshot delivery {command} waiting before automatic retry: {}",
                retry.error
            );
        }
        Ok(())
    }

    fn begin(&self, runner: RunnerId, command: CommandId, now: Instant) -> anyhow::Result<Attempt> {
        let key = (runner, command);
        let mut uploads = self.0.lock().unwrap();
        let retry = uploads.entry(key).or_insert_with(|| Retry {
            running: false,
            failures: 0,
            after: now,
            error: "Snapshot upload interrupted; checking the stored receipt on retry".into(),
        });
        anyhow::ensure!(
            !retry.running,
            "Snapshot delivery {command} already running"
        );
        anyhow::ensure!(
            now >= retry.after,
            "Snapshot delivery {command} waiting before automatic retry: {}",
            retry.error
        );
        retry.running = true;
        Ok(Attempt {
            uploads: self.clone(),
            key,
            finished: false,
        })
    }
}

impl Attempt {
    fn finish(mut self, result: &anyhow::Result<BundleReceipt>, server: Option<Duration>) {
        let mut uploads = self.uploads.0.lock().unwrap();
        if let Err(error) = result {
            let retry = uploads.get_mut(&self.key).unwrap();
            retry.running = false;
            retry.failures = retry.failures.saturating_add(1);
            retry.after = Instant::now()
                + backoff(
                    retry.failures,
                    server.map(|delay| delay.min(Duration::from_secs(86_400))),
                );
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
    let response = response.map_err(ClientError::request)?;
    let status = response.status();
    *retry_after = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs);
    if !status.is_success() {
        let path = response.url().path().to_owned();
        let body = response.bytes().await?;
        let api = serde_json::from_slice::<ApiError>(&body).ok();
        let message = api
            .as_ref()
            .map(|error| error.message.clone())
            .unwrap_or_else(|| String::from_utf8_lossy(&body).chars().take(2048).collect());
        return Err(anyhow::Error::new(ClientError::Http {
            status,
            code: api.as_ref().map(|error| error.code.clone()),
            current_revision: api.and_then(|error| error.current_revision),
            detail: Some(path),
        })
        .context(message));
    }
    Ok(response.json::<T>().await?)
}

impl FactoryClient {
    /// Avoid reading a multi-MiB journal bundle while another lane is sending
    /// it, or while the shared overload backoff is still active.
    pub fn snapshot_delivery_ready(&self, runner: RunnerId, id: CommandId) -> anyhow::Result<()> {
        self.snapshot_uploads.ready(runner, id, Instant::now())
    }

    pub(super) async fn deliver_snapshot(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
        snapshot: Option<&str>,
        bytes: Vec<u8>,
    ) -> anyhow::Result<BundleReceipt> {
        let attempt = self.snapshot_uploads.begin(runner, id, Instant::now())?;
        let mut retry_after = None;
        let result = async {
            let url = format!(
                "{}/v1/runners/{runner}/commands/{id}/checkpoint-bundle",
                self.base
            );
            let query = |request: reqwest::RequestBuilder| {
                let request = request
                    .header(RUNNER_HEADER, registration.to_string())
                    .query(&[("epoch", epoch)]);
                if let Some(snapshot) = snapshot {
                    request.query(&[("snapshot", snapshot)])
                } else {
                    request
                }
            };
            let receipt: Option<BundleReceipt> = decode(
                query(self.http.get(format!("{url}/receipt"))).send().await,
                &mut retry_after,
            )
            .await?;
            if let Some(receipt) = receipt {
                return Ok(receipt);
            }
            // Separate from the five-second control-plane client. A finite
            // whole-request deadline still recovers from a stalled connection.
            decode(
                query(self.bundles.post(url))
                    .timeout(Duration::from_secs(360))
                    .body(bytes)
                    .send()
                    .await,
                &mut retry_after,
            )
            .await
        }
        .await;
        attempt.finish(&result, retry_after);
        result
    }
}

#[cfg(test)]
#[path = "../../tests/unit/client/snapshot_upload/tests.rs"]
pub(super) mod tests;
