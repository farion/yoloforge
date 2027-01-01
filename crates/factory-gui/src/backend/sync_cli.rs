//! An optional output reader; it never schedules or inspects a sync operation.
use super::*;

pub(crate) struct CliRead {
    pub(crate) rx: tokio::sync::mpsc::Receiver<Result<factory_protocol::sync_cli::Page, String>>,
    _task: AbortTask,
}

impl Backend {
    pub(crate) fn sync_cli(&self, project: ProjectId, after: u64) -> Option<CliRead> {
        let client = self.client.clone()?;
        let sender = self.sender();
        let (tx, rx) = tokio::sync::mpsc::channel(2);
        let task = self.runtime.spawn(read(
            move |cursor| {
                let client = client.clone();
                async move {
                    client
                        .sync_cli(project, cursor)
                        .await
                        .map_err(|error| error.to_string())
                }
            },
            tx,
            move || sender.wake.send(&sender.ctx),
            after,
        ));
        Some(CliRead {
            rx,
            _task: AbortTask(task),
        })
    }
}

async fn read<F, Fut>(
    mut fetch: F,
    tx: tokio::sync::mpsc::Sender<Result<factory_protocol::sync_cli::Page, String>>,
    wake: impl Fn(),
    mut cursor: u64,
) where
    F: FnMut(u64) -> Fut,
    Fut: std::future::Future<Output = Result<factory_protocol::sync_cli::Page, String>>,
{
    let mut failed = false;
    loop {
        let result = fetch(cursor).await;
        let publish = match &result {
            Ok(page) => {
                let changed =
                    failed || page.cursor != cursor || page.truncated || !page.lines.is_empty();
                cursor = page.cursor;
                failed = false;
                changed
            }
            Err(_) => {
                failed = true;
                true
            }
        };
        let delay = if result.is_ok() {
            Duration::from_millis(750)
        } else {
            Duration::from_secs(3)
        };
        if publish {
            if tx.send(result).await.is_err() {
                return;
            }
            wake();
        }
        tokio::time::sleep(delay).await;
    }
}

#[cfg(test)]
#[path = "../../tests/unit/backend/sync_cli_tests.rs"]
mod tests;
