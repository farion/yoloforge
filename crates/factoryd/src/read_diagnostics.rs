//! Opt-in content-free measurements. Never record SQL text, arguments, URLs,
//! prompts, provider responses, credentials or message/log contents.
use std::{cell::RefCell, time::{Duration, Instant}};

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
}
thread_local! { static ACTIVE: RefCell<Option<Measurements>> = const {RefCell::new(None)}; }

pub(crate) fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(||std::env::var("FACTORY_READ_DIAGNOSTICS").as_deref()==Ok("1"))
}

pub(crate) struct Request {
    operation: &'static str,
    started: Instant,
    gate: Duration,
}
impl Request {
    pub(crate) fn new(operation: &'static str, started: Instant) -> Self {
        if enabled() {ACTIVE.with(|active|*active.borrow_mut()=Some(Measurements::default()));}
        Self {operation,started,gate:started.elapsed()}
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        ACTIVE.with(|active|if let Some(m)=active.borrow_mut().take() {
            eprintln!("factory_read_timing operation={} total_us={} gate_us={} pool_us={} sql_calls={} sql_us={} prepare_calls={} prepare_us={} navigation_us={} decisions_us={} tokens_us={} serialization_us={} response_bytes={} size_retries={}",
                self.operation,self.started.elapsed().as_micros(),self.gate.as_micros(),m.pool_us,
                m.sql_calls,m.sql_us,m.prepare_calls,m.prepare_us,m.navigation_us,m.decisions_us,m.tokens_us,m.serialization_us,m.bytes,m.size_retries);
        });
    }
}
pub(crate) enum Phase { Sql, Prepare, Pool, Navigation, Decisions, Tokens, Serialization }
pub(crate) struct Span(Phase, Instant);
pub(crate) fn span(phase: Phase) -> Span {Span(phase,Instant::now())}
impl Drop for Span {
    fn drop(&mut self) {
        ACTIVE.with(|active|if let Some(m)=active.borrow_mut().as_mut() {
            let us=self.1.elapsed().as_micros();
            match self.0 {
                Phase::Sql=>{m.sql_calls+=1;m.sql_us+=us;},
                Phase::Prepare=>{m.prepare_calls+=1;m.prepare_us+=us;},
                Phase::Pool=>m.pool_us+=us,
                Phase::Navigation=>m.navigation_us+=us,
                Phase::Decisions=>m.decisions_us+=us,
                Phase::Tokens=>m.tokens_us+=us,
                Phase::Serialization=>m.serialization_us+=us,
            }
        });
    }
}
pub(crate) fn response(bytes: usize, retry: bool) {
    ACTIVE.with(|active|if let Some(m)=active.borrow_mut().as_mut() {
        m.bytes=bytes;
        m.size_retries+=u64::from(retry);
    });
}
