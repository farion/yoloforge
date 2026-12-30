//! Separate native pools reserve capacity for each existing work class.
use super::{driver, Connection, Error, Result};
use deadpool_postgres::{Hook, HookError, Manager, ManagerConfig, RecyclingMethod, Timeouts};
use std::{sync::Arc, time::Duration};

pub(super) fn acquisition_error(error: deadpool_postgres::PoolError) -> Error {
    Error::Configuration(format!("PostgreSQL connection acquisition failed: {error}"))
}

pub(super) fn build(url: &str, setup: &str, capacity: usize, timeout: Duration, keepalive: Option<Arc<Runtime>>)
    -> Result<deadpool_postgres::Pool> {
    let manager = Manager::from_config(driver::config(url)?, driver::tls()?,
        ManagerConfig { recycling_method: RecyclingMethod::Fast });
    let setup = format!("SET synchronous_commit=on; {setup}");
    deadpool_postgres::Pool::builder(manager).config(pool_config(capacity, timeout))
        .runtime(deadpool_postgres::Runtime::Tokio1)
        .post_create(Hook::async_fn(move |client, _| {
            let setup = setup.clone();
            let keepalive = keepalive.clone();
            Box::pin(async move {
                let _keepalive = keepalive;
                client.batch_execute(&setup).await.map_err(HookError::Backend)
            })
        }))
        .build().map_err(|error| Error::Configuration(format!("Cannot initialize PostgreSQL pool: {error}")))
}

fn pool_config(capacity: usize, timeout: Duration) -> deadpool_postgres::PoolConfig {
    deadpool_postgres::PoolConfig {
        max_size: capacity,
        timeouts: Timeouts { wait: Some(timeout), create: None, recycle: None },
        ..Default::default()
    }
}

fn acquire_projection(pool: &deadpool_postgres::Pool) -> Result<deadpool_postgres::Object> {
    // Capacity contention waits in deadpool, never in a durable work retry queue.
    driver::wait(pool.get()).map_err(|error| Error::Configuration(
        format!("PostgreSQL projection connection acquisition failed: {error}")))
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
        if let Some(listener) = self.listener.get_mut().unwrap().take() { listener.abort(); }
        if let Ok(connection) = Connection::connect(self.url.clone()) {
            let _ = connection.execute_batch(&format!("DROP SCHEMA {} CASCADE", self.schema));
        }
    }
}

pub struct Lease {
    connection: Connection<'static>,
    writer: bool,
    // Keeps the runtime schema and embedded server alive through cleanup.
    _runtime: Arc<Runtime>,
}
impl std::ops::Deref for Lease {
    type Target = Connection<'static>;
    fn deref(&self) -> &Self::Target { &self.connection }
}
impl std::ops::DerefMut for Lease {
    fn deref_mut(&mut self) -> &mut Self::Target { &mut self.connection }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.connection.broken.store(true, std::sync::atomic::Ordering::Release);
            return;
        }
        // The native transaction's queued rollback precedes this barrier.
        // Also fence forgotten guards or raw savepoint errors. Release *all*
        // session locks so no recursive acquisition can survive pool return.
        let cleanup = if self.writer {
            "ROLLBACK; SELECT pg_advisory_unlock_all(); RESET lock_timeout"
        } else { "ROLLBACK; SELECT pg_advisory_unlock_all()" };
        if self.connection.execute_batch(cleanup).is_err() {
            self.connection.broken.store(true, std::sync::atomic::Ordering::Release);
        }
        self.connection.sync_projects.lock().unwrap().clear();
    }
}

pub struct Pool {
    general: deadpool_postgres::Pool,
    readers: deadpool_postgres::Pool,
    projections: deadpool_postgres::Pool,
    observations: deadpool_postgres::Pool,
    desktop_observations: deadpool_postgres::Pool,
    pub(crate) work_wakeups: Arc<crate::work_wakeup::Wakeups>,
    runtime: Arc<Runtime>,
}

fn capacity(value: std::result::Result<String, std::env::VarError>) -> Result<usize> {
    let size = match value {
        Ok(value) => value.parse().map_err(|_| Error::Configuration(
            "FACTORY_DB_POOL_SIZE must be an integer between 2 and 64".into()))?,
        Err(std::env::VarError::NotPresent) => 8,
        Err(_) => return Err(Error::Configuration("Invalid FACTORY_DB_POOL_SIZE".into())),
    };
    if !(2..=64).contains(&size) {
        return Err(Error::Configuration("FACTORY_DB_POOL_SIZE must be between 2 and 64".into()));
    }
    Ok(size)
}

impl Pool {
    pub fn new(connection: Connection<'_>) -> Result<Self> {
        let size = capacity(std::env::var("FACTORY_DB_POOL_SIZE"))?;
        let durable: String = connection.query_row("SELECT current_schema()", [], |r| r.get(0))?;
        let schema = format!("factory_runtime_{}_{}_{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| Error::Conversion)?.as_nanos(),
            super::NEXT_TEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let setup = format!("SET search_path TO {schema},\"{}\";", durable.replace('"', "\"\""));
        connection.execute_batch(&format!("CREATE SCHEMA {schema}"))?;
        let runtime = Arc::new(Runtime { url: connection.url.clone(), schema, setup,
            work_wakeups: Default::default(), listener: Default::default(),
            _embedded: connection.embedded.clone() });
        connection.execute_batch(&runtime.setup)?;
        connection.execute_batch(include_str!("../../postgres/runtime.sql"))?;
        *runtime.listener.lock().unwrap() = Some(super::background_notifications::start(
            runtime.url.clone(), durable, runtime.setup.clone(), runtime.work_wakeups.clone()));
        drop(connection);
        let make = |capacity, read_only, timeout| build(&runtime.url,
            &format!("{} {}", runtime.setup,
                if read_only { "SET default_transaction_read_only=on;" } else { "" }), capacity, timeout, Some(runtime.clone()));
        let pool = Self {
            general: make(size - size / 2, false, Duration::from_secs(30))?,
            readers: make(size / 2, true, Duration::from_secs(30))?,
            observations: make(2, false, Duration::from_secs(30))?,
            projections: make(1, false, Duration::from_secs(3))?,
            desktop_observations: make(1, true, Duration::from_secs(3))?,
            work_wakeups: runtime.work_wakeups.clone(), runtime,
        };
        // Optional background pools are established without blocking startup.
        for optional in [&pool.projections, &pool.desktop_observations] {
            let optional = optional.clone();
            driver::runtime().spawn(async move { let _ = optional.get().await; });
        }
        drop(pool.get()?);
        {
            let mut reader = pool.read()?;
            drop(reader.read_transaction()?);
        }
        Ok(pool)
    }
    fn lease(&self, client: deadpool_postgres::Object, writer: bool) -> Lease {
        let mut connection = Connection::from_client(client, self.runtime.url.clone());
        connection.work_wakeups = Some(self.work_wakeups.clone());
        Lease { connection, writer, _runtime: self.runtime.clone() }
    }
    pub fn get(&self) -> Result<Lease> {
        self.writer(driver::wait(self.general.get()).map_err(acquisition_error)?)
    }
    fn writer(&self, client: deadpool_postgres::Object) -> Result<Lease> {
        // Construct the cleanup owner before issuing a possibly failing lock
        // request. Errors and unwinding must not return a locked pool object.
        let lease = self.lease(client, true);
        if let Err(error) = lease.execute_batch(
            "SET lock_timeout='30s'; SELECT pg_advisory_lock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001)); RESET lock_timeout") {
            lease.broken.store(true, std::sync::atomic::Ordering::Release);
            return Err(error);
        }
        Ok(lease)
    }
    /// Background mutations wait for the same lock using reserved capacity.
    pub(crate) fn background_write(&self) -> Result<Lease> {
        self.writer(acquire_projection(&self.projections)?)
    }
    /// Background maintenance does not wait behind foreground writers.
    pub fn try_write(&self) -> Result<Option<Lease>> {
        let client = match driver::wait(self.general.timeout_get(&Timeouts {
            wait: Some(Duration::ZERO), ..self.general.timeouts()
        })) {
            Ok(client) => client,
            Err(deadpool_postgres::PoolError::Timeout(deadpool_postgres::TimeoutType::Wait)) => return Ok(None),
            Err(error) => return Err(acquisition_error(error)),
        };
        let lease = self.lease(client, true);
        let acquired: bool = lease.query_row(
            "SELECT pg_try_advisory_lock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001))",
            [], |r| r.get(0))?;
        if acquired { Ok(Some(lease)) } else { Ok(None) }
    }
    pub(crate) fn reader_capacity(&self) -> usize {
        self.readers.status().max_size
    }
    /// Callers establish their snapshot using the native read transaction.
    pub fn read(&self) -> Result<Lease> {
        let _timing = crate::read_diagnostics::span(crate::read_diagnostics::Phase::Pool);
        driver::wait(self.readers.get()).map(|client| self.lease(client, false)).map_err(acquisition_error)
    }
    pub(crate) fn projection(&self) -> Result<Lease> {
        acquire_projection(&self.projections).map(|client| self.lease(client, false))
    }
    pub(crate) fn observation(&self) -> Result<Lease> {
        driver::wait(self.observations.get()).map(|client| self.lease(client, false)).map_err(acquisition_error)
    }
    pub(crate) fn try_desktop_observation(&self) -> Option<Lease> {
        driver::wait(self.desktop_observations.timeout_get(&Timeouts {
            wait: Some(Duration::ZERO), ..self.desktop_observations.timeouts()
        })).ok().map(|client| self.lease(client, false))
    }
}

#[cfg(test)]
#[path = "../../tests/unit/database/pool/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "../../tests/unit/database/pool/projection_wait_tests.rs"]
mod projection_wait_tests;
