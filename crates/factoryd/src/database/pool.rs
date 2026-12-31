//! Separate native pools reserve capacity for each existing work class.
use super::{driver, Connection, Error, Result};
use deadpool_postgres::{Hook, HookError, Manager, ManagerConfig, RecyclingMethod, Timeouts};
use std::{sync::Arc, time::Duration};

pub(super) fn acquisition_error(error: deadpool_postgres::PoolError) -> Error {
    Error::Configuration(format!("PostgreSQL connection acquisition failed: {error}"))
}

pub(super) fn build(
    url: &str,
    setup: &str,
    capacity: usize,
    timeout: Duration,
    keepalive: Option<Arc<Runtime>>,
) -> Result<deadpool_postgres::Pool> {
    let manager = Manager::from_config(
        driver::config(url)?,
        driver::tls()?,
        ManagerConfig {
            recycling_method: RecyclingMethod::Fast,
        },
    );
    let setup = format!("SET synchronous_commit=on; {setup}");
    deadpool_postgres::Pool::builder(manager)
        .config(pool_config(capacity, timeout))
        .runtime(deadpool_postgres::Runtime::Tokio1)
        .post_create(Hook::async_fn(move |client, _| {
            let setup = setup.clone();
            let keepalive = keepalive.clone();
            Box::pin(async move {
                let _keepalive = keepalive;
                client
                    .batch_execute(&setup)
                    .await
                    .map_err(HookError::Backend)
            })
        }))
        .build()
        .map_err(|error| {
            Error::Configuration(format!("Cannot initialize PostgreSQL pool: {error}"))
        })
}

fn pool_config(capacity: usize, timeout: Duration) -> deadpool_postgres::PoolConfig {
    deadpool_postgres::PoolConfig {
        max_size: capacity,
        timeouts: Timeouts {
            wait: Some(timeout),
            create: None,
            recycle: None,
        },
        // Prepared statements and PostgreSQL plans belong to one physical
        // connection. Reuse the warmest idle client first.
        queue_mode: deadpool_postgres::QueueMode::Lifo,
    }
}

fn acquire_projection(pool: &deadpool_postgres::Pool) -> Result<deadpool_postgres::Object> {
    // Capacity contention waits in deadpool, never in a durable work retry queue.
    driver::wait(pool.get()).map_err(|error| {
        Error::Configuration(format!(
            "PostgreSQL projection connection acquisition failed: {error}"
        ))
    })
}

pub(super) struct Runtime {
    url: String,
    schema: String,
    setup: String,
    work_wakeups: Arc<crate::work_wakeup::Wakeups>,
    listener: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    _embedded: Option<Arc<super::embedded::Server>>,
}
impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(listener) = self.listener.get_mut().unwrap().take() {
            listener.abort();
        }
        if let Ok(connection) = Connection::connect(self.url.clone()) {
            let _ = connection.execute_batch(&format!("DROP SCHEMA {} CASCADE", self.schema));
        }
    }
}

pub struct Lease {
    connection: Connection<'static>,
    // Keeps the runtime schema and embedded server alive through cleanup.
    _runtime: Arc<Runtime>,
}
impl std::ops::Deref for Lease {
    type Target = Connection<'static>;
    fn deref(&self) -> &Self::Target {
        &self.connection
    }
}
impl std::ops::DerefMut for Lease {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.connection
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        // A forgotten transaction retains its connection view. Discard its
        // native client instead of handing an open transaction to the pool.
        if std::thread::panicking() || Arc::strong_count(&self.connection.broken) != 1 {
            self.connection
                .broken
                .store(true, std::sync::atomic::Ordering::Release);
        }
        // All locks and SET LOCAL options are transaction scoped. The native
        // driver queues rollback before any subsequent borrower's first query.
    }
}

pub struct Pool {
    general: deadpool_postgres::Pool,
    readers: deadpool_postgres::Pool,
    background: std::collections::BTreeMap<&'static str, deadpool_postgres::Pool>,
    observations: deadpool_postgres::Pool,
    desktop_observations: deadpool_postgres::Pool,
    pub(crate) work_wakeups: Arc<crate::work_wakeup::Wakeups>,
    runtime: Arc<Runtime>,
}

fn capacity(value: std::result::Result<String, std::env::VarError>) -> Result<usize> {
    let size = match value {
        Ok(value) => value.parse().map_err(|_| {
            Error::Configuration("FACTORY_DB_POOL_SIZE must be an integer between 2 and 64".into())
        })?,
        Err(std::env::VarError::NotPresent) => 16,
        Err(_) => return Err(Error::Configuration("Invalid FACTORY_DB_POOL_SIZE".into())),
    };
    if !(2..=64).contains(&size) {
        return Err(Error::Configuration(
            "FACTORY_DB_POOL_SIZE must be between 2 and 64".into(),
        ));
    }
    Ok(size)
}

fn background_pools<P>(
    mut make: impl FnMut(usize) -> Result<P>,
) -> Result<std::collections::BTreeMap<&'static str, P>> {
    crate::background::KINDS
        .into_iter()
        .map(|kind| Ok((kind, make(crate::background::parallelism(kind))?)))
        .collect()
}

impl Pool {
    pub fn new(connection: Connection<'_>) -> Result<Self> {
        let size = capacity(std::env::var("FACTORY_DB_POOL_SIZE"))?;
        let durable: String = connection.query_row("SELECT current_schema()", [], |r| r.get(0))?;
        let schema = format!(
            "factory_runtime_{}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| Error::Conversion)?
                .as_nanos(),
            super::NEXT_TEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let setup = format!(
            "SET search_path TO {schema},\"{}\";",
            durable.replace('"', "\"\"")
        );
        connection.execute_batch(&format!("CREATE SCHEMA {schema}"))?;
        let runtime = Arc::new(Runtime {
            url: connection.url.clone(),
            schema,
            setup,
            work_wakeups: Default::default(),
            listener: Default::default(),
            _embedded: connection.embedded.clone(),
        });
        connection.execute_batch(&runtime.setup)?;
        connection.execute_batch(include_str!("../../postgres/runtime.sql"))?;
        *runtime.listener.lock().unwrap() = Some(super::background_notifications::start(
            runtime.url.clone(),
            durable,
            runtime.setup.clone(),
            runtime.work_wakeups.clone(),
        ));
        drop(connection);
        let make = |capacity, read_only, timeout| {
            build(
                &runtime.url,
                &format!(
                    "{} {}",
                    runtime.setup,
                    if read_only {
                        "SET default_transaction_read_only=on;"
                    } else {
                        ""
                    }
                ),
                capacity,
                timeout,
                Some(runtime.clone()),
            )
        };
        let pool = Self {
            general: make(size - size / 2, false, Duration::from_secs(30))?,
            readers: make(size / 2, true, Duration::from_secs(30))?,
            observations: make(2, false, Duration::from_secs(30))?,
            // Each consumer owns a lazy pool sized for its dispatch parallelism.
            // No historical snapshot can consume another consumer's lease.
            background: background_pools(|capacity| make(capacity, false, Duration::from_secs(3)))?,
            desktop_observations: make(1, true, Duration::from_secs(3))?,
            work_wakeups: runtime.work_wakeups.clone(),
            runtime,
        };
        // Optional background pools are established without blocking startup.
        for optional in [
            &pool.background["orchestration"],
            &pool.desktop_observations,
        ] {
            let optional = optional.clone();
            driver::runtime().spawn(async move {
                let _ = optional.get().await;
            });
        }
        drop(pool.get()?);
        {
            let mut reader = pool.read()?;
            drop(reader.read_transaction()?);
        }
        Ok(pool)
    }
    fn lease(&self, client: deadpool_postgres::Object) -> Lease {
        let mut connection = Connection::from_client(client, self.runtime.url.clone());
        connection.work_wakeups = Some(self.work_wakeups.clone());
        Lease {
            connection,
            _runtime: self.runtime.clone(),
        }
    }
    pub fn get(&self) -> Result<Lease> {
        Ok(self.lease(driver::wait(self.general.get()).map_err(acquisition_error)?))
    }
    pub(crate) fn background(&self, kind: &str) -> Result<Lease> {
        let pool = self
            .background
            .get(kind)
            .ok_or_else(|| Error::Configuration(format!("Unknown background consumer {kind}")))?;
        Ok(self.lease(acquire_projection(pool)?))
    }
    /// Background maintenance does not wait behind foreground writers.
    pub fn try_write(&self) -> Result<Option<Lease>> {
        let client = match driver::wait(self.general.timeout_get(&Timeouts {
            wait: Some(Duration::ZERO),
            ..self.general.timeouts()
        })) {
            Ok(client) => client,
            Err(deadpool_postgres::PoolError::Timeout(deadpool_postgres::TimeoutType::Wait)) => {
                return Ok(None)
            }
            Err(error) => return Err(acquisition_error(error)),
        };
        Ok(Some(self.lease(client)))
    }
    pub(crate) fn reader_capacity(&self) -> usize {
        self.readers.status().max_size
    }
    /// Callers establish their snapshot using the native read transaction.
    pub fn read(&self) -> Result<Lease> {
        let _timing = crate::read_diagnostics::span(crate::read_diagnostics::Phase::Pool);
        driver::wait(self.readers.get())
            .map(|client| self.lease(client))
            .map_err(acquisition_error)
    }
    pub(crate) fn observation(&self) -> Result<Lease> {
        driver::wait(self.observations.get())
            .map(|client| self.lease(client))
            .map_err(acquisition_error)
    }
    pub(crate) fn try_desktop_observation(&self) -> Option<Lease> {
        driver::wait(self.desktop_observations.timeout_get(&Timeouts {
            wait: Some(Duration::ZERO),
            ..self.desktop_observations.timeouts()
        }))
        .ok()
        .map(|client| self.lease(client))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/database/pool/projection_wait_tests.rs"]
mod projection_wait_tests;
#[cfg(test)]
#[path = "../../tests/unit/database/pool/tests.rs"]
mod tests;
