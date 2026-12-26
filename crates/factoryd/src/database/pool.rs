//! Bounded pools with reserved read capacity, sharing one instance-local live schema.
use super::{Connection, Error, Result};
use std::{sync::Arc, time::Duration};

fn pool_builder<M:r2d2::ManageConnection>()->r2d2::Builder<M> {
    // The driver detects closed connections, and has_broken fences failed or
    // unfinished leases on return. A SELECT 1 before every actual operation is
    // redundant (and cannot guarantee that the following operation succeeds).
    r2d2::Pool::builder().test_on_check_out(false)
}

fn acquire_projection<M:r2d2::ManageConnection>(
    pool:&r2d2::Pool<M>,
)->Result<r2d2::PooledConnection<M>> {
    // Let the existing pool wait for its reserved connection. Ordinary capacity
    // contention is not failed work and must not feed the durable retry outbox.
    pool.get().map_err(|error|Error::Configuration(
        format!("PostgreSQL projection connection acquisition failed: {error}")))
}

struct Runtime {
    url: String,
    schema: String,
    setup: String,
    work_wakeups: Arc<crate::work_wakeup::Wakeups>,
    stopping: Arc<std::sync::atomic::AtomicBool>,
    // Outlives every pooled connection and runtime-schema cleanup.
    _embedded: Option<Arc<super::embedded::Server>>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.stopping.store(true, std::sync::atomic::Ordering::Release);
        // All leases/managers have gone away. Never touch another instance's schema.
        if let Ok(connection) = Connection::connect(self.url.clone()) {
            let _ = connection.execute_batch(&format!("DROP SCHEMA {} CASCADE", self.schema));
        }
    }
}

pub struct Manager(Arc<Runtime>, bool);
impl r2d2::ManageConnection for Manager {
    type Connection = Connection;
    type Error = Error;

    fn connect(&self) -> Result<Connection> {
        let mut connection = Connection::connect(self.0.url.clone())?;
        connection.work_wakeups = Some(self.0.work_wakeups.clone());
        connection.execute_batch(&self.0.setup)?;
        connection.normalized_history.set(true);
        if self.1 {
            connection.execute_batch("SET default_transaction_read_only=on")?;
        }
        Ok(connection)
    }

    fn is_valid(&self, connection: &mut Connection) -> Result<()> {
        connection.execute_batch("SELECT 1")
    }

    fn has_broken(&self, connection: &mut Connection) -> bool {
        connection.broken.get()
            || connection.in_transaction.get()
            || connection
                .call(|client| Ok(client.is_closed()))
                .unwrap_or(true)
    }
}

pub struct Lease {
    connection: r2d2::PooledConnection<Manager>,
    writer: bool,
}

impl std::ops::Deref for Lease {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.connection
    }
}
impl std::ops::DerefMut for Lease {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if self.connection.in_transaction.get() {
            if self.connection.execute_batch("ROLLBACK").is_err() {
                self.connection.broken.set(true);
            }
            self.connection.in_transaction.set(false);
        }
        if self.writer
            && self
                .connection
                .execute_batch("SELECT pg_advisory_unlock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001))")
                .is_err()
        {
            self.connection.broken.set(true);
        }
    }
}

pub struct Pool {
    general: r2d2::Pool<Manager>,
    readers: r2d2::Pool<Manager>,
    projections: r2d2::Pool<Manager>,
    observations: r2d2::Pool<Manager>,
    desktop_observations: r2d2::Pool<Manager>,
    pub(crate) work_wakeups: Arc<crate::work_wakeup::Wakeups>,
}

impl Pool {
    pub fn new(connection: Connection) -> Result<Self> {
        let size: u32 = match std::env::var("FACTORY_DB_POOL_SIZE") {
            Ok(value) => value.parse().map_err(|_| {
                Error::Configuration(
                    "FACTORY_DB_POOL_SIZE must be an integer between 2 and 64".into(),
                )
            })?,
            Err(std::env::VarError::NotPresent) => 8,
            Err(_) => return Err(Error::Configuration("Invalid FACTORY_DB_POOL_SIZE".into())),
        };
        if !(2..=64).contains(&size) {
            return Err(Error::Configuration(
                "FACTORY_DB_POOL_SIZE must be between 2 and 64".into(),
            ));
        }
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
            stopping: Default::default(),
            _embedded: connection.embedded.clone(),
        });
        connection.execute_batch(&runtime.setup)?;
        connection.execute_batch(include_str!("../../postgres/runtime.sql"))?;
        super::background_notifications::start(runtime.url.clone(),durable,runtime.setup.clone(),
            runtime.work_wakeups.clone(),runtime.stopping.clone())?;
        drop(connection);
        let build = |capacity, read_only| {
            pool_builder()
                .max_size(capacity)
                .min_idle(Some(0))
                .connection_timeout(Duration::from_secs(30))
                .idle_timeout(Some(Duration::from_secs(300)))
                .build(Manager(runtime.clone(), read_only))
                .map_err(|_| {
                    Error::Configuration("Cannot initialize PostgreSQL connection pool".into())
                })
        };
        let readers = build(size / 2, true)?;
        let general = build(size - size / 2, false)?;
        // Presence and lease renewals only touch their own rows. They must not
        // queue behind workflow writers or historical projection rebuilds.
        let observations = build(2, false)?;
        // Background UI aggregates never borrow a request/heartbeat connection
        // or queue behind historical statistics/deletion planning.
        let desktop_observations = pool_builder().max_size(1).min_idle(Some(1))
            .connection_timeout(Duration::from_secs(3))
            .build_unchecked(Manager(runtime.clone(),true));
        // Establish the optional projection connection in the background. A
        // statistics connection failure must not prevent Factory startup.
        let projections = pool_builder().max_size(1).min_idle(Some(1))
            .connection_timeout(Duration::from_secs(3))
            .idle_timeout(Some(Duration::from_secs(300)))
            .build_unchecked(Manager(runtime.clone(),false));
        let pool = Self { general, readers, projections, observations, desktop_observations,
            work_wakeups: runtime.work_wakeups.clone() };
        // Fail startup rather than discover unusable session setup on first request.
        drop(pool.get()?);
        drop(pool.read()?);
        Ok(pool)
    }

    pub fn get(&self) -> Result<Lease> {
        let connection = self.general.get().map_err(|_| {
            Error::Configuration(
                "PostgreSQL connection pool unavailable (30-second acquisition limit)".into(),
            )
        })?;
        Self::writer(connection)
    }

    fn writer(connection:r2d2::PooledConnection<Manager>)->Result<Lease> {
        // Retain the former critical section for read/modify/write helpers that
        // span multiple statements (including auxiliary-file updates). Readers
        // use their reserved pool and never acquire this writer-only lock.
        if let Err(error) = connection.execute_batch(
            "SET lock_timeout='30s'; SELECT pg_advisory_lock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001)); RESET lock_timeout",
        ) {
            connection.broken.set(true);
            return Err(error);
        }
        Ok(Lease {
            connection,
            writer: true,
        })
    }

    /// Background mutations wait on the same PostgreSQL writer lock using the
    /// reserved background connection, never a foreground pool slot or a retry
    /// outbox entry. Callers must release their planning lease first.
    pub(crate) fn background_write(&self)->Result<Lease> {
        Self::writer(acquire_projection(&self.projections)?)
    }

    /// Background maintenance must not occupy a pool slot while queued behind
    /// foreground writers. No work has started when this returns None.
    pub fn try_write(&self) -> Result<Option<Lease>> {
        let Some(connection) = self.general.try_get() else { return Ok(None); };
        let acquired: bool = match connection.query_row(
            "SELECT pg_try_advisory_lock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001))", [], |r| r.get(0)) {
            Ok(acquired) => acquired,
            Err(error) => {
                connection.broken.set(true);
                return Err(error);
            }
        };
        if !acquired { return Ok(None); }
        Ok(Some(Lease { connection, writer: true }))
    }

    pub fn read(&self) -> Result<Lease> {
        let timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Pool);
        let connection = self.readers.get().map_err(|_| {
            Error::Configuration(
                "PostgreSQL read pool unavailable (30-second acquisition limit)".into(),
            )
        })?;
        drop(timing);
        let lease = Lease {
            connection,
            writer: false,
        };
        lease.execute_batch("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")?;
        lease.in_transaction.set(true);
        Ok(lease)
    }

    /// Reserved capacity for rebuildable projections. Source decoding must not
    /// occupy a foreground writer slot or acquire its advisory lock.
    pub(crate) fn projection(&self)->Result<Lease> {
        acquire_projection(&self.projections).map(|connection|Lease {connection,writer:false})
    }

    pub(crate) fn observation(&self) -> Result<Lease> {
        let connection=self.observations.get().map_err(|_|
            Error::Configuration("PostgreSQL observation connection unavailable".into()))?;
        Ok(Lease {connection,writer:false})
    }

    pub(crate) fn try_desktop_observation(&self) -> Option<Lease> {
        self.desktop_observations.try_get().map(|connection| Lease {connection,writer:false})
    }
}

#[cfg(test)]
#[path = "../../tests/unit/database/pool/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/unit/database/pool/projection_wait_tests.rs"]
mod projection_wait_tests;
