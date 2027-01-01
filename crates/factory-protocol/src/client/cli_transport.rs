use super::*;
use crate::sync_cli::{Batch, Page, BATCH_SIZE};
use std::collections::{BTreeMap, BTreeSet};
use tokio::sync::broadcast::error::RecvError;

impl FactoryClient {
    pub async fn sync_cli(&self, project: ProjectId, after: u64) -> Result<Page, ClientError> {
        Self::decode(
            self.streams
                .get(format!("{}/v1/projects/{project}/sync-cli", self.base))
                .query(&[("after", after)])
                .timeout(Duration::from_secs(20))
                .send()
                .await,
        )
        .await
    }

    /// One subscriber for the connection, independent of checkout workers.
    /// Losing diagnostics must never hold a Git lock or restart a transfer.
    pub async fn forward_sync_cli(
        &self,
        runner: Option<(RunnerId, RegistrationId)>,
        name: &str,
        accepts: impl Fn(ProjectId) -> bool,
    ) -> ! {
        let mut events = factory_platform::sync_cli::subscribe();
        let mut pending = BTreeMap::<ProjectId, Vec<String>>::new();
        let mut interrupted = BTreeSet::new();
        loop {
            let mut deadline = None;
            let mut lagged = false;
            for _ in 0..BATCH_SIZE {
                let event = match deadline {
                    None => events.recv().await,
                    Some(until) => match tokio::time::timeout_at(until, events.recv()).await {
                        Ok(event) => event,
                        Err(_) => break,
                    },
                };
                match event {
                    Ok((project, text)) => {
                        let Ok(project) = project.parse::<ProjectId>() else {
                            continue;
                        };
                        if accepts(project) {
                            deadline.get_or_insert_with(|| {
                                tokio::time::Instant::now() + Duration::from_millis(50)
                            });
                            pending.entry(project).or_default().push(text);
                        }
                    }
                    Err(RecvError::Lagged(_)) => lagged = true,
                    Err(RecvError::Closed) => std::future::pending().await,
                }
            }
            for (project, mut lines) in std::mem::take(&mut pending) {
                if interrupted.remove(&project) || lagged {
                    lines.insert(0, "[… CLI output interrupted …]".to_owned());
                }
                let request = match runner {
                    Some((id, reg)) => self
                        .http
                        .post(format!("{}/v1/runners/{id}/sync/{project}/cli", self.base))
                        .header(RUNNER_HEADER, reg.to_string()),
                    None => self
                        .http
                        .post(format!("{}/v1/projects/{project}/sync-cli", self.base)),
                };
                let result = request
                    .timeout(Duration::from_secs(4))
                    .json(&Batch {
                        name: name.into(),
                        lines,
                    })
                    .send()
                    .await;
                if !result.is_ok_and(|response| response.status().is_success()) {
                    interrupted.insert(project);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/client/cli_transport.rs"]
mod tests;
