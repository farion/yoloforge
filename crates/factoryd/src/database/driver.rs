//! Drive library futures at the existing synchronous Store boundary.
//!
//! Store jobs already run on blocking executors. No SQL jobs, channels or
//! per-connection threads live here: deadpool starts the native PostgreSQL
//! connection tasks on this shared I/O runtime.
use super::{Error, Result};
use std::{future::Future, sync::OnceLock};

pub(super) fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("postgres-io")
            .enable_all()
            .build()
            .expect("Cannot initialize PostgreSQL I/O runtime")
    })
}

pub(super) fn wait<F: Future>(future: F) -> F::Output {
    let run = || {
        let _runtime = runtime().enter();
        // Native I/O wakes this executor directly. Do not inherit a caller
        // task's cooperative budget: its scheduler may itself be blocked here.
        futures_executor::block_on(tokio::task::unconstrained(future))
    };
    if tokio::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread)
    {
        tokio::task::block_in_place(run)
    } else {
        run()
    }
}

pub(super) fn config(url: &str) -> Result<tokio_postgres::Config> {
    let mut config = url.parse::<tokio_postgres::Config>()?;
    if config.get_connect_timeout().is_none() {
        config.connect_timeout(std::time::Duration::from_secs(10));
    }
    Ok(config)
}

pub(super) fn tls() -> Result<postgres_native_tls::MakeTlsConnector> {
    native_tls::TlsConnector::new()
        .map(postgres_native_tls::MakeTlsConnector::new)
        .map_err(|error| Error::Configuration(format!("Cannot initialize PostgreSQL TLS: {error}")))
}

#[cfg(test)]
#[path = "../../tests/unit/database/driver_tests.rs"]
mod tests;
