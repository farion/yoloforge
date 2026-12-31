//! Content-free slow-read measurements. Never record SQL text, arguments, URLs,
//! prompts, provider responses, credentials or message/log contents.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Measurements {
    sql_calls: u64,
    sql_us: u128,
    prepare_calls: u64,
    prepare_us: u128,
    pool_us: u128,
    navigation_us: u128,
    decisions_us: u128,
    tokens_us: u128,
    serialization_us: u128,
    bytes: usize,
    size_retries: u64,
    shared_us: u128,
    page_us: u128,
    context_us: u128,
}
thread_local! { static ACTIVE: RefCell<Option<Measurements>> = const {RefCell::new(None)}; }

pub(crate) fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("FACTORY_READ_DIAGNOSTICS").as_deref() == Ok("1"))
}

pub(crate) struct Request {
    operation: &'static str,
    started: Instant,
    gate: Duration,
    view: &'static str,
}
impl Request {
    pub(crate) fn new(operation: &'static str, started: Instant) -> Self {
        ACTIVE.with(|active| *active.borrow_mut() = Some(Measurements::default()));
        Self {
            operation,
            started,
            gate: started.elapsed(),
            view: "other",
        }
    }
    pub(crate) fn view(mut self, view: &str) -> Self {
        self.view = match view {
            "metadata" => "metadata",
            "overview" => "overview",
            "tasks" => "tasks",
            "sessions" => "sessions",
            "infrastructure" => "infrastructure",
            "intent" => "intent",
            _ => "other",
        };
        self
    }
}
fn should_report(verbose: bool, elapsed: Duration) -> bool {
    verbose || elapsed >= Duration::from_millis(100)
}

pub(crate) async fn http(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let started = Instant::now();
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .cloned();
    let response = next.run(request).await;
    let headers = started.elapsed();
    let status = response.status().as_u16();
    response.map(|inner| {
        axum::body::Body::new(TimedBody {
            inner,
            started,
            headers,
            route,
            status,
        })
    })
}

// Keep the original frames, trailers and size hint. Hyper may drop a body
// after its last data frame without ever polling for a trailing None.
struct TimedBody {
    inner: axum::body::Body,
    started: Instant,
    headers: Duration,
    route: Option<axum::extract::MatchedPath>,
    status: u16,
}

impl http_body::Body for TimedBody {
    type Data = bytes::Bytes;
    type Error = axum::Error;
    fn size_hint(&self) -> http_body::SizeHint {
        self.inner.size_hint()
    }
    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }
    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        std::pin::Pin::new(&mut self.inner).poll_frame(cx)
    }
}

impl Drop for TimedBody {
    fn drop(&mut self) {
        let elapsed = self.started.elapsed();
        if should_report(enabled(), elapsed) {
            eprintln!(
                "factory_http_timing route={} status={} headers_us={} total_us={} end_stream={}",
                self.route
                    .as_ref()
                    .map_or("unmatched", |path| path.as_str()),
                self.status,
                self.headers.as_micros(),
                elapsed.as_micros(),
                http_body::Body::is_end_stream(&self.inner)
            );
        }
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        ACTIVE.with(|active|if let Some(m)=active.borrow_mut().take() {
            if !should_report(enabled(),self.started.elapsed()) {return;}
            eprintln!("factory_read_timing operation={} total_us={} gate_us={} pool_us={} sql_calls={} sql_us={} prepare_calls={} prepare_us={} navigation_us={} decisions_us={} tokens_us={} serialization_us={} response_bytes={} size_retries={} view={} shared_us={} page_us={} context_us={}",
                self.operation,self.started.elapsed().as_micros(),self.gate.as_micros(),m.pool_us,
                m.sql_calls,m.sql_us,m.prepare_calls,m.prepare_us,m.navigation_us,m.decisions_us,m.tokens_us,m.serialization_us,m.bytes,m.size_retries,
                self.view,m.shared_us,m.page_us,m.context_us);
        });
    }
}
pub(crate) enum Phase {
    Sql,
    Prepare,
    Pool,
    Navigation,
    Decisions,
    Tokens,
    Serialization,
    Shared,
    Page,
    Context,
}
pub(crate) struct Span(Phase, Instant);
pub(crate) fn span(phase: Phase) -> Span {
    Span(phase, Instant::now())
}
/// Streaming queries execute while rows are pulled, not only in query_raw.
/// Add only the wait itself; row mapping and response preparation stay outside.
pub(crate) fn sql_stream_wait(elapsed: Duration) {
    ACTIVE.with(|active| {
        if let Some(m) = active.borrow_mut().as_mut() {
            m.sql_us += elapsed.as_micros();
        }
    });
}
impl Drop for Span {
    fn drop(&mut self) {
        ACTIVE.with(|active| {
            if let Some(m) = active.borrow_mut().as_mut() {
                let us = self.1.elapsed().as_micros();
                match self.0 {
                    Phase::Sql => {
                        m.sql_calls += 1;
                        m.sql_us += us;
                    }
                    Phase::Prepare => {
                        m.prepare_calls += 1;
                        m.prepare_us += us;
                    }
                    Phase::Pool => m.pool_us += us,
                    Phase::Navigation => m.navigation_us += us,
                    Phase::Decisions => m.decisions_us += us,
                    Phase::Tokens => m.tokens_us += us,
                    Phase::Serialization => m.serialization_us += us,
                    Phase::Shared => m.shared_us += us,
                    Phase::Page => m.page_us += us,
                    Phase::Context => m.context_us += us,
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "../tests/unit/read_diagnostics/tests.rs"]
mod tests;
pub(crate) fn response(bytes: usize, retry: bool) {
    ACTIVE.with(|active| {
        if let Some(m) = active.borrow_mut().as_mut() {
            m.bytes = bytes;
            m.size_retries += u64::from(retry);
        }
    });
}
