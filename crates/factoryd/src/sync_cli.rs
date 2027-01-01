//! Short-lived project tails. Writers publish without waiting for any reader.
use super::*;
use factory_protocol::sync_cli::{Batch, Line, Page, BATCH_SIZE};
use std::{collections::VecDeque, time::Duration};
use tokio::sync::watch;

const TAIL_BYTES: usize = 512 * 1024;
const TAIL_LINES: usize = 2048;

struct Tail {
    cursor: u64,
    bytes: usize,
    lines: VecDeque<Line>,
    truncated: bool,
}

impl Tail {
    fn new() -> Self {
        Self {
            cursor: unix_ms() * 1024,
            bytes: 0,
            lines: VecDeque::new(),
            truncated: false,
        }
    }

    fn append(&mut self, line: Line) {
        self.cursor += 1;
        self.bytes += line.text.len() + line.source.len();
        self.lines.push_back(line);
        while self.bytes > TAIL_BYTES || self.lines.len() > TAIL_LINES {
            let old = self.lines.pop_front().unwrap();
            self.bytes -= old.text.len() + old.source.len();
            self.truncated = true;
        }
    }

    fn page(&self, after: u64) -> Page {
        let start = self.cursor - self.lines.len() as u64;
        let reset = after < start || after > self.cursor;
        let offset = if reset { 0 } else { (after - start) as usize };
        // The tail is already byte- and line-bounded. A new viewer must see
        // the latest operation immediately, not replay pages of old output.
        let lines = self.lines.range(offset..).cloned().collect();
        Page {
            cursor: self.cursor,
            truncated: reset && (after != 0 || self.truncated),
            lines,
        }
    }
}

pub(super) struct Hub {
    tails: moka::sync::Cache<ProjectId, watch::Sender<Tail>>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            tails: moka::sync::Cache::builder()
                .max_capacity(128)
                .time_to_idle(Duration::from_secs(30 * 60))
                .build(),
        }
    }
}

impl Hub {
    pub(super) fn start() -> Arc<Self> {
        let hub = Arc::new(Self::default());
        let weak = Arc::downgrade(&hub);
        let mut events = factory_platform::sync_cli::subscribe();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok((project, text)) => {
                        let Some(hub) = weak.upgrade() else { break };
                        if let Ok(project) = project.parse() {
                            hub.publish(project, "Factory", vec![text]);
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let Some(hub) = weak.upgrade() else { break };
                        for (_, tail) in &hub.tails {
                            tail.send_modify(|log| {
                                log.append(Line {
                                    text: "[… CLI output interrupted …]".into(),
                                    at_ms: unix_ms(),
                                    source: "Factory".into(),
                                })
                            });
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        hub
    }

    fn tail(&self, project: ProjectId) -> watch::Sender<Tail> {
        self.tails
            .get_with(project, || watch::channel(Tail::new()).0)
    }

    fn publish(&self, project: ProjectId, source: &str, lines: Vec<String>) {
        let source = factory_platform::sync_cli::redact(source);
        let source = source
            .chars()
            .filter(|ch| !ch.is_control())
            .take(100)
            .collect::<String>();
        let at_ms = unix_ms();
        let lines = lines
            .into_iter()
            .map(|text| Line {
                source: source.clone(),
                text: factory_platform::sync_cli::redact(&text),
                at_ms,
            })
            .collect::<Vec<_>>();
        self.tail(project).send_modify(move |tail| {
            for line in lines {
                tail.append(line);
            }
        });
    }

    async fn page(&self, project: ProjectId, after: u64) -> Page {
        let mut events = self.tail(project).subscribe();
        if events.borrow_and_update().cursor == after {
            let _ = tokio::time::timeout(Duration::from_secs(12), events.changed()).await;
        }
        let page = events.borrow().page(after);
        page
    }
}

#[derive(serde::Deserialize)]
pub(super) struct Cursor {
    #[serde(default)]
    after: u64,
}

pub(super) async fn read(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Query(cursor): Query<Cursor>,
) -> Response {
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(app.sync_cli.page(project, cursor.after).await),
    )
        .into_response()
}

fn receive(app: &App, project: ProjectId, source: String, batch: Batch) -> Response {
    if batch.name.len() > 320
        || batch.lines.is_empty()
        || batch.lines.len() > BATCH_SIZE + 1
        || batch.lines.iter().any(|line| line.len() > 16384)
    {
        return invalid_request("Oversized sync output");
    }
    app.sync_cli.publish(project, &source, batch.lines);
    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn desktop(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    headers: HeaderMap,
    Json(batch): Json<Batch>,
) -> Response {
    let Some(id) = headers
        .get("x-factory-client-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|id| id.parse::<RequestId>().ok())
    else {
        return invalid_request("Missing desktop identity");
    };
    let source = format!("Desktop · {} ({:.8})", batch.name, id.to_string());
    receive(&app, project, source, batch)
}

pub(super) async fn runner(
    State(app): State<App>,
    Path((runner, project)): Path<(RunnerId, ProjectId)>,
    headers: HeaderMap,
    Json(batch): Json<Batch>,
) -> Response {
    let source = match runner_access(&app, runner, &headers).await {
        Ok(registry) => format!("Runner · {}", registry.entries[&runner].input.name),
        Err(response) => return *response,
    };
    receive(&app, project, source, batch)
}

#[cfg(test)]
#[path = "../tests/unit/sync_cli.rs"]
mod tests;
