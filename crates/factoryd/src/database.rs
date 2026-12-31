//! PostgreSQL libraries own transport, pooling, statements and transactions.
//! The remaining boundary retains synchronous Store callers and Factory rules.
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio_postgres::types::ToSql;
mod background_notifications;
mod driver;
mod embedded;
mod parameters;
mod pool;
mod rows;
mod transaction;
use driver::wait;
pub use parameters::{bytea_array, params, Params, ToValue, Value};
pub use pool::Pool;
pub(crate) use rows::ColumnIndex;
pub use rows::{OptionalExtension, Row, RowStream, Rows};
pub use transaction::{Transaction, TransactionBehavior};

pub type Result<T> = std::result::Result<T, Error>;
#[derive(Debug)]
pub enum Error {
    Driver(tokio_postgres::Error),
    MissingRow,
    Conversion,
    Closed,
    Configuration(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Driver(error) => write!(f, "PostgreSQL: {error}"),
            Self::Configuration(error) => write!(f, "{error}"),
            other => write!(f, "PostgreSQL operation failed: {other:?}"),
        }
    }
}
impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Driver(error) => Some(error),
            _ => None,
        }
    }
}
impl From<tokio_postgres::Error> for Error {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::Driver(error)
    }
}
impl Error {
    pub fn is_constraint_violation(&self) -> bool {
        matches!(self, Self::Driver(error) if error.code().is_some_and(|c| c.code().starts_with("23")))
    }
}

enum Driver<'a> {
    Client(deadpool_postgres::Object),
    Transaction(deadpool_postgres::Transaction<'a>),
    Closed,
}
pub struct Connection<'a> {
    pub(crate) workflow: bool,
    driver: RefCell<Driver<'a>>,
    sync_projects: Arc<Mutex<BTreeSet<factory_core::ProjectId>>>,
    url: String,
    broken: Arc<AtomicBool>,
    embedded: Option<Arc<embedded::Server>>,
    work_wakeups: Option<Arc<crate::work_wakeup::Wakeups>>,
    #[cfg(test)]
    statement_counts: Arc<(std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64)>,
}
impl<'db> Connection<'db> {
    #[doc(hidden)]
    pub fn open_test(path: impl AsRef<Path>) -> Result<Self> {
        use sha2::{Digest, Sha256};
        let url = std::env::var("TEST_DATABASE_URL").map_err(|_| {
            Error::Configuration(
                "Set TEST_DATABASE_URL to a disposable PostgreSQL 16+ database".into(),
            )
        })?;
        if url.trim().is_empty() {
            return Err(Error::Configuration(
                "TEST_DATABASE_URL must not be empty".into(),
            ));
        }
        let identity = if path.as_ref() == Path::new(":memory:") {
            format!(
                "{}-{:?}-{}",
                std::process::id(),
                std::time::SystemTime::now(),
                NEXT_TEST.fetch_add(1, Ordering::Relaxed)
            )
        } else {
            std::path::absolute(path.as_ref())
                .map_err(|_| Error::Conversion)?
                .to_string_lossy()
                .into_owned()
        };
        let hash = format!("{:x}", Sha256::digest(identity.as_bytes()));
        let schema = format!("factory_test_{}", &hash[..40]);
        let connection = Self::connect(url)?;
        connection.execute_batch(&format!(
            "CREATE SCHEMA IF NOT EXISTS {schema}; SET search_path TO {schema};"
        ))?;
        Ok(connection)
    }
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::configured(path.as_ref(), std::env::var("DATABASE_URL"))
    }
    fn configured(
        path: &Path,
        url: std::result::Result<String, std::env::VarError>,
    ) -> Result<Self> {
        match url {
            Ok(url) if url.trim().is_empty() => Err(Error::Configuration(
                "DATABASE_URL must not be empty".into(),
            )),
            Ok(url) => Self::connect(url),
            Err(std::env::VarError::NotPresent) => {
                let (url, server) = embedded::Server::start(path)?;
                let mut connection = Self::connect(url)?;
                connection.embedded = Some(server);
                Ok(connection)
            }
            Err(_) => Err(Error::Configuration(
                "DATABASE_URL must contain valid Unicode".into(),
            )),
        }
    }
    pub fn connect(url: String) -> Result<Self> {
        let pool = pool::build(&url, "", 1, std::time::Duration::from_secs(30), None)?;
        let client = wait(pool.get()).map_err(pool::acquisition_error)?;
        Ok(Self::from_client(client, url))
    }
    fn from_client(client: deadpool_postgres::Object, url: String) -> Self {
        Self {
            workflow: false,
            driver: RefCell::new(Driver::Client(client)),
            sync_projects: Default::default(),
            url,
            broken: Default::default(),
            embedded: None,
            work_wakeups: None,
            #[cfg(test)]
            statement_counts: Default::default(),
        }
    }
    fn with_client<T>(
        &self,
        action: impl FnOnce(&tokio_postgres::Client) -> Result<T>,
    ) -> Result<T> {
        self.ensure_healthy()?;
        match &*self.driver.borrow() {
            Driver::Client(client) => action(client),
            Driver::Transaction(tx) => action(tx.client()),
            Driver::Closed => Err(Error::Closed),
        }
    }
    fn cache(&self) -> Result<Arc<deadpool_postgres::StatementCache>> {
        self.ensure_healthy()?;
        match &*self.driver.borrow() {
            Driver::Client(client) => Ok(client.statement_cache.clone()),
            Driver::Transaction(tx) => Ok(tx.statement_cache.clone()),
            Driver::Closed => Err(Error::Closed),
        }
    }
    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        let _timing = crate::read_diagnostics::span(crate::read_diagnostics::Phase::Sql);
        // DDL/search_path changes invalidate native prepared handles as before.
        if sql.split(';').any(|part| {
            matches!(
                part.split_whitespace().next(),
                Some("CREATE" | "ALTER" | "DROP" | "DISCARD" | "DEALLOCATE" | "DO")
            ) || part.trim_start().starts_with("SET search_path")
        }) {
            self.cache()?.clear();
        }
        self.with_client(|client| Ok(wait(client.batch_execute(sql))?))
    }
    pub(crate) fn sync_project_on_commit(&self, project: factory_core::ProjectId) {
        self.sync_projects.lock().unwrap().insert(project);
    }
    fn publish_sync_work(&self) {
        let projects = std::mem::take(&mut *self.sync_projects.lock().unwrap());
        if let Some(wakeups) = &self.work_wakeups {
            wakeups.sync.enqueue(projects);
        }
    }
    pub(crate) fn connected_sync_desktops(&self) -> Vec<String> {
        self.work_wakeups
            .as_ref()
            .map(|w| w.sync.connected_desktops())
            .unwrap_or_default()
    }
    fn write<T>(&self, action: impl FnOnce(&tokio_postgres::Client) -> Result<T>) -> Result<T> {
        self.ensure_healthy()?;
        let mut driver = self.driver.borrow_mut();
        match &mut *driver {
            Driver::Client(client) => {
                let tx = wait(
                    client
                        .build_transaction()
                        .isolation_level(tokio_postgres::IsolationLevel::ReadCommitted)
                        .start(),
                )?;
                let value = action(tx.client())?;
                if let Err(error) = wait(tx.commit()) {
                    self.broken.store(true, Ordering::Release);
                    return Err(error.into());
                }
                Ok(value)
            }
            Driver::Transaction(tx) => action(tx.client()),
            Driver::Closed => Err(Error::Closed),
        }
    }
    pub fn execute(&self, sql: &str, params: impl Params) -> Result<usize> {
        let _timing = crate::read_diagnostics::span(crate::read_diagnostics::Phase::Sql);
        #[cfg(test)]
        self.statement_counts.0.fetch_add(1, Ordering::Relaxed);
        let values = params.values();
        let refs: Vec<&(dyn ToSql + Sync)> = values.iter().map(|value| value as _).collect();
        let statement = self.prepare(sql)?.handle;
        self.write(|client| Ok(wait(client.execute(&statement, &refs))? as usize))
    }
    pub fn query_row<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<T> {
        self.prepare(sql)?.query_row(params, map)
    }
    pub fn prepare<'a>(&'a self, sql: &str) -> Result<Statement<'a, 'db>> {
        self.ensure_healthy()?;
        let _timing = crate::read_diagnostics::span(crate::read_diagnostics::Phase::Prepare);
        #[cfg(test)]
        let cache = self.cache()?;
        #[cfg(test)]
        let before = cache.size();
        let handle = match &*self.driver.borrow() {
            Driver::Client(client) => wait(client.prepare_cached(sql))?,
            Driver::Transaction(tx) => wait(tx.prepare_cached(sql))?,
            Driver::Closed => return Err(Error::Closed),
        };
        #[cfg(test)]
        if cache.size() > before {
            self.statement_counts.1.fetch_add(1, Ordering::Relaxed);
        }
        Ok(Statement {
            connection: self,
            handle,
            standalone_write: matches!(
                sql.split_whitespace().next(),
                Some("INSERT" | "UPDATE" | "DELETE")
            ),
        })
    }
    fn ensure_healthy(&self) -> Result<()> {
        if self.broken.load(Ordering::Acquire) {
            Err(Error::Closed)
        } else {
            Ok(())
        }
    }
}
impl Drop for Connection<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // Share the fence with the owner even when this is a transaction
            // view and its caller catches the panic before dropping the lease.
            self.broken.store(true, Ordering::Release);
        }
        if self.broken.load(Ordering::Acquire) || std::thread::panicking() {
            // Taking an object prevents recycling. ClientWrapper aborts the
            // native connection task, releasing server locks/transactions.
            if matches!(self.driver.get_mut(), Driver::Client(_)) {
                if let Driver::Client(client) =
                    std::mem::replace(self.driver.get_mut(), Driver::Closed)
                {
                    drop(deadpool_postgres::Object::take(client));
                }
            }
        }
    }
}
pub struct Statement<'a, 'db> {
    connection: &'a Connection<'db>,
    handle: tokio_postgres::Statement,
    standalone_write: bool,
}
impl Statement<'_, '_> {
    fn rows(&self, params: impl Params) -> Result<Vec<Row>> {
        let _timing = crate::read_diagnostics::span(crate::read_diagnostics::Phase::Sql);
        #[cfg(test)]
        self.connection
            .statement_counts
            .0
            .fetch_add(1, Ordering::Relaxed);
        let values = params.values();
        let refs: Vec<&(dyn ToSql + Sync)> = values.iter().map(|value| value as _).collect();
        let query = |client: &tokio_postgres::Client| {
            Ok(wait(client.query(&self.handle, &refs))?
                .into_iter()
                .map(Row)
                .collect())
        };
        if self.standalone_write {
            self.connection.write(query)
        } else {
            self.connection.with_client(query)
        }
    }
    pub fn query_row<T>(
        &mut self,
        params: impl Params,
        map: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<T> {
        let rows = self.rows(params)?;
        map(rows.first().ok_or(Error::MissingRow)?)
    }
    pub fn query_map<T>(
        &mut self,
        params: impl Params,
        mut map: impl FnMut(&Row) -> Result<T>,
    ) -> Result<std::vec::IntoIter<Result<T>>> {
        let mut rows = self.query_stream(params)?;
        let mut mapped = Vec::new();
        while let Some(row) = rows.next()? {
            mapped.push(map(&row));
        }
        Ok(mapped.into_iter())
    }
    pub fn query_stream(&mut self, params: impl Params) -> Result<RowStream<'_>> {
        use futures_util::TryStreamExt;
        if self.standalone_write {
            return Ok(RowStream {
                rows: Box::pin(futures_util::stream::iter(
                    self.rows(params)?.into_iter().map(Ok),
                )),
                finished: false,
                timed: false,
            });
        }
        let _timing = crate::read_diagnostics::span(crate::read_diagnostics::Phase::Sql);
        #[cfg(test)]
        self.connection
            .statement_counts
            .0
            .fetch_add(1, Ordering::Relaxed);
        let values = params.values();
        let refs: Vec<&(dyn ToSql + Sync)> = values.iter().map(|value| value as _).collect();
        let stream = self
            .connection
            .with_client(|client| Ok(wait(client.query_raw(&self.handle, refs))?))?;
        Ok(RowStream {
            rows: Box::pin(stream.map_ok(Row).map_err(Error::from)),
            finished: false,
            timed: true,
        })
    }
    pub fn query(&mut self, params: impl Params) -> Result<Rows> {
        Ok(Rows::new(self.rows(params)?))
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/database/support/impl_Connection.rs"
));
static NEXT_TEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
