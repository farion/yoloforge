//! Synchronous Store access to PostgreSQL on a dedicated driver thread.
//!
//! Keeping SQL execution off the caller's Tokio runtime lets the existing
//! synchronous domain operations retain their transaction boundaries.
use postgres::Client;
use std::{path::Path, sync::mpsc};
mod embedded;
mod pool;
pub use pool::Pool;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Driver(postgres::Error),
    MissingRow,
    Conversion,
    Closed,
    Configuration(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Driver(e) => write!(f, "PostgreSQL: {e}"),
            Self::Configuration(e) => write!(f, "{e}"),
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
impl From<postgres::Error> for Error {
    fn from(value: postgres::Error) -> Self {
        Self::Driver(value)
    }
}
impl Error {
    pub fn is_constraint_violation(&self) -> bool {
        matches!(self, Self::Driver(e) if e.code().is_some_and(|c| c.code().starts_with("23")))
    }
}

/// Scalars retain the text protocol; bytea uses the binary protocol without
/// constructing a second, hex-encoded copy of the input.
#[derive(Debug, Clone)]
pub enum Value {
    Text(Option<String>),
    Binary(bytes::Bytes),
    BinaryArray(std::sync::Arc<Vec<Option<Vec<u8>>>>),
}
/// Typed bytea[] parameters for the set-wise relational writers. Empty values,
/// SQL NULL and embedded NUL bytes remain distinct without hex/text escaping.
pub fn bytea_array<'a>(values: impl IntoIterator<Item=Option<&'a [u8]>>) -> Value {
    Value::BinaryArray(std::sync::Arc::new(values.into_iter().map(|v|v.map(<[u8]>::to_vec)).collect()))
}
pub trait ToValue {
    fn to_value(&self) -> Value;
}
impl<T: ToValue + ?Sized> ToValue for &T {
    fn to_value(&self) -> Value {
        (*self).to_value()
    }
}
impl<T: ToValue> ToValue for Option<T> {
    fn to_value(&self) -> Value {
        self.as_ref().map(ToValue::to_value).unwrap_or(Value::Text(None))
    }
}
impl ToValue for str {
    fn to_value(&self) -> Value {
        Value::Text(Some(self.into()))
    }
}
impl ToValue for String {
    fn to_value(&self) -> Value {
        self.as_str().to_value()
    }
}
impl ToValue for bool {
    fn to_value(&self) -> Value {
        Value::Text(Some(if *self { "1" } else { "0" }.into()))
    }
}
impl ToValue for [u8] {
    fn to_value(&self) -> Value {
        Value::Binary(bytes::Bytes::copy_from_slice(self))
    }
}
impl ToValue for Vec<u8> {
    fn to_value(&self) -> Value {
        self.as_slice().to_value()
    }
}
impl ToValue for bytes::Bytes {
    fn to_value(&self) -> Value {
        Value::Binary(self.clone())
    }
}
/// PostgreSQL text-array parameters, not JSON documents or persisted arrays.
/// Quote every element so quotes, backslashes, commas and NULL remain literal.
impl ToValue for Vec<String> {
    fn to_value(&self) -> Value {
        let elements=self.iter().map(|value|format!("\"{}\"",
            value.replace('\\',"\\\\").replace('"',"\\\""))).collect::<Vec<_>>().join(",");
        Value::Text(Some(format!("{{{elements}}}")))
    }
}
impl ToValue for Vec<Option<String>> {
    fn to_value(&self) -> Value {
        let elements = self
            .iter()
            .map(|value| match value {
                None => "NULL".to_owned(),
                Some(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
            })
            .collect::<Vec<_>>()
            .join(",");
        Value::Text(Some(format!("{{{elements}}}")))
    }
}
macro_rules! numbers {
    ($($t:ty),*) => { $(impl ToValue for $t {
        fn to_value(&self) -> Value { Value::Text(Some(self.to_string())) }
    })* };
}
numbers!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize, f32, f64);

impl postgres::types::ToSql for Value {
    fn to_sql(
        &self,
        ty: &postgres::types::Type,
        out: &mut bytes::BytesMut,
    ) -> std::result::Result<postgres::types::IsNull, Box<dyn std::error::Error + Sync + Send>>
    {
        match self {
            Self::Text(None) => Ok(postgres::types::IsNull::Yes),
            Self::Text(Some(value)) => {
                out.extend_from_slice(value.as_bytes());
                Ok(postgres::types::IsNull::No)
            }
            Self::Binary(value) => {
                out.extend_from_slice(value);
                Ok(postgres::types::IsNull::No)
            }
            Self::BinaryArray(values) => values.as_ref().to_sql(ty, out),
        }
    }
    fn accepts(_: &postgres::types::Type) -> bool {
        true
    }
    fn encode_format(&self, _: &postgres::types::Type) -> postgres::types::Format {
        match self {
            Self::Text(_) => postgres::types::Format::Text,
            Self::Binary(_) | Self::BinaryArray(_) => postgres::types::Format::Binary,
        }
    }
    postgres::types::to_sql_checked!();
}

#[macro_export]
macro_rules! pg_params {
    ($($value:expr),* $(,)?) => {
        vec![$($crate::database::ToValue::to_value(&$value)),*]
    };
}
pub use crate::pg_params as params;

#[cfg(test)]
mod array_parameter_tests {
    use super::*;
    fn text(value: Value) -> Option<String> {
        match value { Value::Text(text) => text, _ => panic!("Expected text parameter") }
    }
    #[test]
    fn stateless_text_arrays_preserve_literal_null_quotes_backslashes_and_delimiters() {
        assert_eq!(text(Vec::<String>::new().to_value()).as_deref(),Some("{}"));
        let values:Vec<String>=vec!["NULL".into(),"a,b".into(),"{x}".into(),"a\"b".into(),"a\\b".into(),"".into(),"λ".into()];
        assert_eq!(text(values.to_value()).as_deref(),Some(r#"{"NULL","a,b","{x}","a\"b","a\\b","","λ"}"#));
        let nullable:Vec<Option<String>>=vec![None,Some("NULL".into()),Some(String::new()),Some("a\"b\\c".into())];
        assert_eq!(text(nullable.to_value()).as_deref(),Some(r#"{NULL,"NULL","","a\"b\\c"}"#));
    }

    #[test]
    fn stateless_bytea_parameters_are_binary_lossless_and_share_cloned_buffers() {
        use postgres::types::{ToSql, Type, Format, IsNull};
        for bytes in [vec![], vec![0, b'\\', 255, b'\''], vec![0xa5; 1024 * 1024]] {
            let value = bytes.to_value();
            let cloned = value.clone();
            let (Value::Binary(left), Value::Binary(right)) = (&value, &cloned) else { panic!("Binary expected") };
            assert_eq!(left.as_ptr(), right.as_ptr());
            assert!(matches!(value.encode_format(&Type::BYTEA), Format::Binary));
            let mut encoded = bytes::BytesMut::new();
            assert!(matches!(value.to_sql(&Type::BYTEA, &mut encoded).unwrap(), IsNull::No));
            assert_eq!(&encoded[..], bytes);
        }
        assert!(matches!(Option::<Vec<u8>>::None.to_value(), Value::Text(None)));
    }

    #[test]
    fn stateless_bytea_array_parameters_use_native_binary_encoding() {
        use postgres::types::{ToSql, Type, FromSql};
        let originals=vec![None,Some(vec![]),Some(vec![0,255,b'\\',b'"'])];
        let value=bytea_array(originals.iter().map(|v|v.as_deref()));
        let mut encoded=bytes::BytesMut::new();
        value.to_sql(&Type::BYTEA_ARRAY,&mut encoded).unwrap();
        let decoded=Vec::<Option<Vec<u8>>>::from_sql(&Type::BYTEA_ARRAY,&encoded).unwrap();
        assert_eq!(decoded,originals);
        let Value::BinaryArray(values)=value.clone() else {panic!("Array expected")};
        let Value::BinaryArray(original)=value else {panic!("Array expected")};
        assert!(std::sync::Arc::ptr_eq(&values,&original));
    }
}
pub trait Params {
    fn values(self) -> Vec<Value>;
}
impl Params for Vec<Value> {
    fn values(self) -> Vec<Value> {
        self
    }
}
impl Params for [(); 0] {
    fn values(self) -> Vec<Value> {
        Vec::new()
    }
}
macro_rules! arrays {
    ($($n:expr),*) => { $(impl<T: ToValue> Params for [T; $n] {
        fn values(self) -> Vec<Value> { self.iter().map(ToValue::to_value).collect() }
    })* };
}
arrays!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);

type Job = Box<dyn FnOnce(&mut Client) + Send>;
mod statement_cache;
pub struct Connection {
    // Startup migration readers use the old layout until schema 145 commits.
    // Pooled runtime connections always see the normalized historical layout.
    pub(crate) normalized_history: std::cell::Cell<bool>,
    sender: mpsc::Sender<Job>,
    statements: std::cell::RefCell<statement_cache::StatementCache<postgres::Statement>>,
    in_transaction: std::cell::Cell<bool>,
    sync_projects: std::cell::RefCell<std::collections::BTreeSet<factory_core::ProjectId>>,
    url: String,
    broken: std::cell::Cell<bool>,
    embedded: Option<std::sync::Arc<embedded::Server>>,
    work_wakeups: Option<std::sync::Arc<crate::work_wakeup::Wakeups>>,
    #[cfg(test)]
    statement_counts: std::cell::Cell<(u64,u64)>,
}
impl Connection {
    /// Dedicated integration-test database only. Paths select isolated schemas,
    /// so existing reopen/parallel-writer fixtures retain their semantics.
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
                NEXT_TEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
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

    /// An explicitly configured URL never falls back to local storage.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::configured(path.as_ref(), std::env::var("DATABASE_URL"))
    }

    fn configured(
        path: &Path,
        url: std::result::Result<String, std::env::VarError>,
    ) -> Result<Self> {
        match url {
            Ok(url) => {
                if url.trim().is_empty() {
                    return Err(Error::Configuration(
                        "DATABASE_URL must not be empty".into(),
                    ));
                }
                Self::connect(url)
            }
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
        let worker_url = url.clone();
        let (sender, jobs) = mpsc::channel::<Job>();
        let (ready, receive) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("factory-postgres".into())
            .spawn(move || {
                let tls = match native_tls::TlsConnector::new() {
                    Ok(tls) => postgres_native_tls::MakeTlsConnector::new(tls),
                    Err(_) => {
                        let _ = ready.send(Err(Error::Configuration(
                            "Cannot initialize PostgreSQL TLS".into(),
                        )));
                        return;
                    }
                };
                let config = worker_url.parse::<postgres::Config>().map(|mut config| {
                    if config.get_connect_timeout().is_none() {
                        config.connect_timeout(std::time::Duration::from_secs(10));
                    }
                    config
                });
                let mut client = match config.and_then(|config| config.connect(tls)) {
                    Ok(mut client) => {
                        if let Err(error) = client.batch_execute("SET synchronous_commit=on") {
                            let _ = ready.send(Err(Error::Driver(error)));
                            return;
                        }
                        let _ = ready.send(Ok(()));
                        client
                    }
                    Err(error) => {
                        let _ = ready.send(Err(Error::Driver(error)));
                        return;
                    }
                };
                for job in jobs {
                    job(&mut client);
                }
            })
            .map_err(|_| Error::Closed)?;
        receive.recv().map_err(|_| Error::Closed)??;
        Ok(Self {
            normalized_history: std::cell::Cell::new(false),
            sender,
            statements: Default::default(),
            in_transaction: std::cell::Cell::new(false),
            sync_projects: Default::default(),
            url,
            broken: std::cell::Cell::new(false),
            embedded: None,
            work_wakeups: None,
            #[cfg(test)]
            statement_counts: std::cell::Cell::new((0,0)),
        })
    }

    fn call<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Client) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (send, receive) = mpsc::sync_channel(1);
        self.sender
            .send(Box::new(move |client| {
                let _ = send.send(action(client));
            }))
            .map_err(|_| Error::Closed)?;
        receive.recv().map_err(|_| Error::Closed)?
    }
    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Sql);
        // Keep read-lease transaction boundaries and pool health checks warm.
        // Other batches may change schema/search_path or invalidate handles;
        // invalidate conservatively, including when that batch later fails.
        if !matches!(sql.trim(), "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY"
            | "COMMIT" | "ROLLBACK" | "SELECT 1") {
            self.statements.borrow_mut().clear();
        }
        let sql = sql.to_owned();
        self.call(move |client| Ok(client.batch_execute(&sql)?))
    }
    /// Keep a multi-relation journal write atomic, including the few callers
    /// that append events without an enclosing Store mutation transaction.
    /// Nested writes use a savepoint so a caller cannot commit a partial event
    /// after handling an adapter/child-write failure.
    pub(crate) fn atomic_journal_write<T, E: From<Error>>(
        &self,
        write: impl FnOnce(&Self) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let nested = self.in_transaction.get();
        self.execute_batch(if nested { "SAVEPOINT factory_journal_write" } else {
            "BEGIN; SELECT pg_advisory_xact_lock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001))"
        })?;
        self.in_transaction.set(true);
        struct Guard<'a> {
            db: &'a Connection, nested: bool, finished: bool,
            sync_before: std::collections::BTreeSet<factory_core::ProjectId>,
        }
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                if !self.finished {
                    let _ = self.db.execute_batch(if self.nested {
                        "ROLLBACK TO factory_journal_write; RELEASE factory_journal_write"
                    } else { "ROLLBACK" });
                    *self.db.sync_projects.borrow_mut() = std::mem::take(&mut self.sync_before);
                }
                self.db.in_transaction.set(self.nested);
            }
        }
        let mut guard = Guard { db: self, nested, finished: false,
            sync_before: self.sync_projects.borrow().clone() };
        let value = write(self)?;
        self.execute_batch(if nested { "RELEASE factory_journal_write" } else { "COMMIT" })?;
        guard.finished = true;
        if !nested { self.publish_sync_work(); }
        Ok(value)
    }
    pub(crate) fn sync_project_on_commit(&self, project: factory_core::ProjectId) {
        self.sync_projects.borrow_mut().insert(project);
    }

    fn publish_sync_work(&self) {
        let projects = std::mem::take(&mut *self.sync_projects.borrow_mut());
        if let Some(wakeups) = &self.work_wakeups { wakeups.sync.enqueue(projects); }
    }

    pub(crate) fn connected_sync_desktops(&self) -> Vec<String> {
        self.work_wakeups.as_ref().map(|w|w.sync.connected_desktops()).unwrap_or_default()
    }
    pub fn execute(&self, sql: &str, params: impl Params) -> Result<usize> {
        let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Sql);
        #[cfg(test)]
        self.statement_counts.set((self.statement_counts.get().0+1,self.statement_counts.get().1));
        let sql = sql.to_owned();
        let values = params.values();
        let standalone = !self.in_transaction.get();
        self.call(move |client| {
            let refs: Vec<&(dyn postgres::types::ToSql + Sync)> =
                values.iter().map(|v| v as _).collect();
            serialized(client, standalone, |client| {
                Ok(client.execute(&sql, &refs)? as usize)
            })
        })
    }
    fn rows(&self, sql: &str, params: impl Params) -> Result<Vec<Row>> {
        self.prepare(sql)?.rows(params)
    }
    pub fn query_row<T>(
        &self,
        sql: &str,
        params: impl Params,
        map: impl FnOnce(&Row) -> Result<T>,
    ) -> Result<T> {
        let rows = self.rows(sql, params)?;
        map(rows.first().ok_or(Error::MissingRow)?)
    }
    pub fn prepare<'a>(&'a self, sql: &str) -> Result<Statement<'a>> {
        let cached = self.statements.borrow_mut().get(sql);
        let handle = match cached {
            Some(handle) => handle,
            None => {
                let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Prepare);
                #[cfg(test)]
                self.statement_counts.set((self.statement_counts.get().0,self.statement_counts.get().1+1));
                let query = sql.to_owned();
                let handle = self.call(move |client| Ok(client.prepare(&query)?))?;
                self.statements.borrow_mut().insert(sql, handle.clone());
                handle
            }
        };
        Ok(Statement {
            connection: self,
            handle,
            standalone_write: matches!(sql.split_whitespace().next(), Some("INSERT" | "UPDATE" | "DELETE")),
        })
    }
    /// Driver query/execute calls and explicit prepare calls, not protocol
    /// round-trips. Test-only so production connection behavior is unchanged.
    #[cfg(test)]
    pub(crate) fn test_statement_counts(&self)->(u64,u64) {
        self.statement_counts.get()
    }
    pub fn transaction(&mut self) -> Result<Transaction<'_>> {
        // The previous Store serialized all access. Retain that invariant across
        // processes too, including event cursor commit order, during this port.
        self.execute_batch(
            "BEGIN ISOLATION LEVEL READ COMMITTED; SELECT pg_advisory_xact_lock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001));",
        )?;
        self.in_transaction.set(true);
        Ok(Transaction {
            connection: self,
            finished: false,
            wake_runners: Default::default(),
            wake_all: Default::default(),
            wake_events: Default::default(),
            wake_sync: Default::default(),
            created_work: Default::default(),
        })
    }
    /// MVCC snapshot: no writer advisory lock, including while a writer commits.
    pub fn read_transaction(&mut self) -> Result<Transaction<'_>> {
        // A read-pool lease already owns its snapshot; direct connections start
        // one here. The guard adopts it and ends it on commit/drop.
        if !self.in_transaction.get() {
            self.execute_batch("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")?;
            self.in_transaction.set(true);
        }
        Ok(Transaction {
            connection: self,
            finished: false,
            wake_runners: Default::default(),
            wake_all: Default::default(),
            wake_events: Default::default(),
            wake_sync: Default::default(),
            created_work: Default::default(),
        })
    }
    pub fn transaction_with_behavior(&mut self, _: TransactionBehavior) -> Result<Transaction<'_>> {
        self.transaction()
    }
    pub(crate) fn projection_transaction(&mut self)->Result<Transaction<'_>> {
        self.execute_batch("BEGIN ISOLATION LEVEL REPEATABLE READ")?;
        self.projection_guard()
    }
    pub(crate) fn projection_ack_transaction(&mut self)->Result<Transaction<'_>> {
        self.execute_batch("BEGIN ISOLATION LEVEL READ COMMITTED")?;
        self.projection_guard()
    }
    /// Only row-scoped presence/lease metadata; never workflow transitions or
    /// event insertion, whose commit ordering still uses the workflow writer.
    pub(crate) fn observation_transaction(&mut self)->Result<Transaction<'_>> {
        self.execute_batch("BEGIN ISOLATION LEVEL READ COMMITTED")?;
        self.projection_guard()
    }
    fn projection_guard(&mut self)->Result<Transaction<'_>> {
        self.in_transaction.set(true);
        Ok(Transaction {
            connection:self,finished:false,wake_runners:Default::default(),wake_all:Default::default(),
            wake_events:Default::default(),wake_sync:Default::default(),created_work:Default::default(),
        })
    }
}
static NEXT_TEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn serialized<T>(
    client: &mut Client,
    standalone: bool,
    action: impl FnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    if !standalone {
        return action(client);
    }
    client.batch_execute(
        "BEGIN ISOLATION LEVEL READ COMMITTED; SELECT pg_advisory_xact_lock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001))",
    )?;
    match action(client) {
        Ok(value) => {
            if let Err(error) = client.batch_execute("COMMIT") {
                let _ = client.batch_execute("ROLLBACK");
                return Err(error.into());
            }
            Ok(value)
        }
        Err(error) => {
            let _ = client.batch_execute("ROLLBACK");
            Err(error)
        }
    }
}
pub enum TransactionBehavior {
    Immediate,
}
pub struct Transaction<'a> {
    connection: &'a Connection,
    finished: bool,
    wake_runners: std::cell::RefCell<std::collections::BTreeSet<factory_core::RunnerId>>,
    wake_all: std::cell::Cell<bool>,
    wake_events: std::cell::Cell<bool>,
    wake_sync: std::cell::Cell<bool>,
    created_work: std::cell::RefCell<Vec<(factory_core::CommandId, factory_core::CommandKind, factory_core::StreamId)>>,
}
impl std::ops::Deref for Transaction<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.connection
    }
}
impl Transaction<'_> {
    pub(crate) fn wake_sync_on_commit(&self) { self.wake_sync.set(true); }

    pub(crate) fn wake_runner_on_commit(&self, runner: factory_core::RunnerId) {
        self.wake_runners.borrow_mut().insert(runner);
    }

    pub(crate) fn wake_all_on_commit(&self) {
        self.wake_all.set(true);
    }

    pub(crate) fn wake_events_on_commit(&self) {
        self.wake_events.set(true);
    }

    pub(crate) fn log_work_on_commit(&self, command: &factory_core::RunnerCommand) {
        self.created_work.borrow_mut().push((command.id, command.kind, command.stream_id));
    }

    pub fn commit(mut self) -> Result<()> {
        self.connection.execute_batch("COMMIT")?;
        self.connection.in_transaction.set(false);
        self.finished = true;
        self.connection.publish_sync_work();
        let committed_ms = (!self.created_work.get_mut().is_empty()).then(crate::unix_ms);
        if let Some(wakeups) = &self.connection.work_wakeups {
            if self.wake_all.get() {
                wakeups.wake_all();
            } else {
                for runner in self.wake_runners.get_mut().iter() {
                    wakeups.wake(*runner);
                }
            }
            if self.wake_events.get() { wakeups.events.notify_waiters(); }
            if self.wake_sync.get() { wakeups.sync.signal(); }
        }
        if let Some(at_ms) = committed_ms {
            for (id, kind, stream) in self.created_work.get_mut().iter() {
                eprintln!("direct_start event=committed stream={stream} command={id} kind={kind:?} at_ms={at_ms}");
            }
        }
        Ok(())
    }
}
impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.connection.execute_batch("ROLLBACK");
            self.connection.in_transaction.set(false);
            self.connection.sync_projects.borrow_mut().clear();
        }
    }
}
pub struct Statement<'a> {
    connection: &'a Connection,
    // This handle can only be executed through the connection that prepared it.
    // Statement's borrow prevents returning the pool lease before its last use.
    handle: postgres::Statement,
    standalone_write: bool,
}
impl Statement<'_> {
    /// Decode-only mapping callbacks can consume a bounded row stream. The
    /// database worker never accumulates a complete second copy of the result.
    fn stream(&self, params: impl Params) -> Result<RowStream> {
        #[cfg(test)]
        self.connection.statement_counts.set((self.connection.statement_counts.get().0+1,
            self.connection.statement_counts.get().1));
        let handle = self.handle.clone();
        let values = params.values();
        let standalone_write = self.standalone_write && !self.connection.in_transaction.get();
        let (send, stream) = row_channel();
        self.connection.sender.send(Box::new(move |client| {
            use postgres::fallible_iterator::FallibleIterator;
            let result = serialized(client, standalone_write, |client| {
                let refs: Vec<&(dyn postgres::types::ToSql + Sync)> =
                    values.iter().map(|value| value as _).collect();
                let mut rows = client.query_raw(&handle, refs)?;
                while let Some(row) = rows.next()? {
                    if send.send(Ok(Some(Row(row)))).is_err() { break; }
                }
                Ok(())
            });
            let _ = send.send(result.map(|()| None));
        })).map_err(|_| Error::Closed)?;
        Ok(stream)
    }

    fn rows(&self, params: impl Params) -> Result<Vec<Row>> {
        let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Sql);
        #[cfg(test)]
        self.connection.statement_counts.set((self.connection.statement_counts.get().0+1,
            self.connection.statement_counts.get().1));
        let handle = self.handle.clone();
        let values = params.values();
        let standalone_write = self.standalone_write && !self.connection.in_transaction.get();
        self.connection.call(move |client| {
            let refs: Vec<&(dyn postgres::types::ToSql + Sync)> =
                values.iter().map(|value| value as _).collect();
            serialized(client, standalone_write, |client|
                Ok(client.query(&handle, &refs)?.into_iter().map(Row).collect()))
        })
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
        let _timing=crate::read_diagnostics::span(crate::read_diagnostics::Phase::Sql);
        let mut rows = self.stream(params)?;
        let mut mapped = Vec::new();
        while let Some(row) = rows.next()? {
            mapped.push(map(&row));
        }
        Ok(mapped.into_iter())
    }
    /// For aggregation-only readers. Do not execute another statement on this
    /// connection until the stream is exhausted or dropped. `query` deliberately
    /// remains materialized for read/modify/write loops using the same lease.
    pub fn query_stream(&mut self, params: impl Params) -> Result<RowStream> {
        self.stream(params)
    }
    pub fn query(&mut self, params: impl Params) -> Result<Rows> {
        Ok(Rows {
            rows: self.rows(params)?.into_iter(),
            current: None,
        })
    }
}
pub struct RowStream<T=Row> {
    receive: mpsc::Receiver<Result<Option<T>>>,
    finished: bool,
}
fn row_channel<T>() -> (mpsc::SyncSender<Result<Option<T>>>, RowStream<T>) {
    let (send, receive)=mpsc::sync_channel(8);
    (send,RowStream {receive,finished:false})
}
impl<T> RowStream<T> {
    pub fn next(&mut self) -> Result<Option<T>> {
        if self.finished { return Ok(None); }
        match self.receive.recv().map_err(|_| Error::Closed)? {
            Ok(Some(row)) => Ok(Some(row)),
            result => {
                self.finished = true;
                result
            }
        }
    }
}
#[cfg(test)]
mod row_stream_tests {
    use super::*;
    #[test]
    fn stateless_row_stream_bounds_raw_results_and_propagates_completion_errors() {
        let (send,mut rows)=row_channel::<usize>();
        for value in 0..8 {send.try_send(Ok(Some(value))).unwrap();}
        assert!(matches!(send.try_send(Ok(Some(8))),Err(mpsc::TrySendError::Full(_))));
        for value in 0..8 {assert_eq!(rows.next().unwrap(),Some(value));}
        send.send(Err(Error::Conversion)).unwrap();
        assert!(matches!(rows.next(),Err(Error::Conversion)));
        assert_eq!(rows.next().unwrap(),None);
        drop(rows);
        assert!(matches!(send.try_send(Ok(None)),Err(mpsc::TrySendError::Disconnected(_))));
    }

    #[test]
    fn stateless_row_stream_requires_the_workers_final_commit_result() {
        let (send,mut rows)=row_channel::<usize>();
        send.send(Ok(None)).unwrap();
        assert_eq!(rows.next().unwrap(),None);
        assert_eq!(rows.next().unwrap(),None);
        let (send,mut rows)=row_channel::<usize>();
        drop(send);
        assert!(matches!(rows.next(),Err(Error::Closed)));
    }
}
pub struct Rows {
    rows: std::vec::IntoIter<Row>,
    current: Option<Row>,
}
impl Rows {
    pub fn next(&mut self) -> Result<Option<&Row>> {
        self.current = self.rows.next();
        Ok(self.current.as_ref())
    }
}
pub struct Row(postgres::Row);
pub trait ColumnIndex:
    postgres::row::RowIndex + std::fmt::Debug + std::fmt::Display + Copy
{
}
impl<T: postgres::row::RowIndex + std::fmt::Debug + std::fmt::Display + Copy> ColumnIndex for T {}
impl Row {
    pub fn get<I: ColumnIndex, T: FromColumn>(&self, index: I) -> Result<T> {
        T::read(&self.0, index)
    }
}
pub trait FromColumn: Sized {
    fn read<I: ColumnIndex>(row: &postgres::Row, index: I) -> Result<Self>;
}
impl<T: FromColumn> FromColumn for Option<T> {
    fn read<I: ColumnIndex>(row: &postgres::Row, index: I) -> Result<Self> {
        if row.try_get::<_, Option<NullProbe>>(index)?.is_none() {
            Ok(None)
        } else {
            T::read(row, index).map(Some)
        }
    }
}
struct NullProbe;
impl<'a> postgres::types::FromSql<'a> for NullProbe {
    fn from_sql(
        _: &postgres::types::Type,
        _: &'a [u8],
    ) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self)
    }
    fn accepts(_: &postgres::types::Type) -> bool {
        true
    }
}
impl FromColumn for String {
    fn read<I: ColumnIndex>(row: &postgres::Row, index: I) -> Result<Self> {
        Ok(row.try_get(index)?)
    }
}
impl FromColumn for Vec<u8> {
    fn read<I: ColumnIndex>(row: &postgres::Row, index: I) -> Result<Self> {
        Ok(row.try_get(index)?)
    }
}
impl FromColumn for i64 {
    fn read<I: ColumnIndex>(row: &postgres::Row, index: I) -> Result<Self> {
        if let Ok(value) = row.try_get::<_, i64>(index) {
            return Ok(value);
        }
        if let Ok(value) = row.try_get::<_, i32>(index) {
            return Ok(value.into());
        }
        if let Ok(value) = row.try_get::<_, i16>(index) {
            return Ok(value.into());
        }
        if let Ok(value) = row.try_get::<_, bool>(index) {
            return Ok(i64::from(value));
        }
        Err(Error::Conversion)
    }
}
macro_rules! column_integers {
    ($($t:ty),*) => { $(impl FromColumn for $t {
        fn read<I: ColumnIndex>(row: &postgres::Row, index: I) -> Result<Self> {
            i64::read(row, index)?.try_into().map_err(|_| Error::Conversion)
        }
    })* };
}
column_integers!(i32, u8, u16, u32, u64, usize);
impl FromColumn for bool {
    fn read<I: ColumnIndex>(row: &postgres::Row, index: I) -> Result<Self> {
        if let Ok(value) = row.try_get::<_, bool>(index) {
            return Ok(value);
        }
        Ok(i64::read(row, index)? != 0)
    }
}
impl FromColumn for f64 {
    fn read<I: ColumnIndex>(row: &postgres::Row, index: I) -> Result<Self> {
        if let Ok(value) = row.try_get::<_, f64>(index) {
            return Ok(value);
        }
        Ok(i64::read(row, index)? as f64)
    }
}
pub trait OptionalExtension<T> {
    fn optional(self) -> Result<Option<T>>;
}
impl<T> OptionalExtension<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Ok(v) => Ok(Some(v)),
            Err(Error::MissingRow) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
