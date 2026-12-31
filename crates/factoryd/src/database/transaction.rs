use super::*;
use tokio_postgres::IsolationLevel;

pub enum TransactionBehavior {
    Immediate,
}

impl<'db> Connection<'db> {
    fn transaction_view<'a>(&self, tx: deadpool_postgres::Transaction<'a>) -> Connection<'a> {
        Connection {
            workflow: self.workflow,
            driver: RefCell::new(Driver::Transaction(tx)),
            sync_projects: self.sync_projects.clone(),
            url: self.url.clone(),
            broken: self.broken.clone(),
            embedded: self.embedded.clone(),
            work_wakeups: self.work_wakeups.clone(),
            #[cfg(test)]
            statement_counts: self.statement_counts.clone(),
        }
    }
    fn start(
        &mut self,
        isolation: IsolationLevel,
        read_only: bool,
        workflow: bool,
    ) -> Result<Transaction<'_>> {
        self.ensure_healthy()?;
        // Copy the small operational context before borrowing the native client.
        let sync_projects = self.sync_projects.clone();
        let url = self.url.clone();
        let broken = self.broken.clone();
        let embedded = self.embedded.clone();
        let work_wakeups = self.work_wakeups.clone();
        #[cfg(test)]
        let statement_counts = self.statement_counts.clone();
        let tx = match self.driver.get_mut() {
            Driver::Client(client) => {
                let builder = client.build_transaction().isolation_level(isolation);
                let builder = if read_only {
                    builder.read_only(true)
                } else {
                    builder
                };
                wait(builder.start())?
            }
            Driver::Transaction(tx) => wait(tx.transaction())?,
            Driver::Closed => return Err(Error::Closed),
        };
        let connection = Connection {
            driver: RefCell::new(Driver::Transaction(tx)),
            workflow,
            sync_projects,
            url,
            broken,
            embedded,
            work_wakeups,
            #[cfg(test)]
            statement_counts,
        };
        Ok(Transaction::new(connection))
    }
    pub fn transaction(&mut self) -> Result<Transaction<'_>> {
        self.start(IsolationLevel::ReadCommitted, false, true)
    }
    pub fn transaction_with_behavior(&mut self, _: TransactionBehavior) -> Result<Transaction<'_>> {
        self.transaction()
    }
    pub fn read_transaction(&mut self) -> Result<Transaction<'_>> {
        self.start(IsolationLevel::RepeatableRead, true, false)
    }
    pub(crate) fn projection_transaction(&mut self) -> Result<Transaction<'_>> {
        self.start(IsolationLevel::RepeatableRead, false, false)
    }
    pub(crate) fn projection_ack_transaction(&mut self) -> Result<Transaction<'_>> {
        self.start(IsolationLevel::ReadCommitted, false, false)
    }
    pub(crate) fn observation_transaction(&mut self) -> Result<Transaction<'_>> {
        self.start(IsolationLevel::ReadCommitted, false, false)
    }
    pub(crate) fn atomic_journal_write<T, E: From<Error>>(
        &self,
        write: impl FnOnce(&Connection<'_>) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        self.ensure_healthy()?;
        let mut driver = self.driver.borrow_mut();
        let nested = matches!(*driver, Driver::Transaction(_));
        let tx = match &mut *driver {
            Driver::Client(client) => wait(client.transaction()).map_err(Error::from)?,
            Driver::Transaction(tx) => wait(tx.transaction()).map_err(Error::from)?,
            Driver::Closed => return Err(Error::Closed.into()),
        };
        let tx = Transaction::new(self.transaction_view(tx));
        let value = write(&tx)?;
        tx.commit_inner(!nested)?;
        Ok(value)
    }
}

pub struct Transaction<'a> {
    connection: Connection<'a>,
    finished: bool,
    sync_before: BTreeSet<factory_core::ProjectId>,
    wake_runners: RefCell<BTreeSet<factory_core::RunnerId>>,
    wake_commands: RefCell<
        std::collections::BTreeMap<factory_core::RunnerId, BTreeSet<factory_core::CommandId>>,
    >,
    wake_all: Cell<bool>,
    wake_events: Cell<bool>,
    wake_sync: Cell<bool>,
    created_work: RefCell<
        Vec<(
            factory_core::CommandId,
            factory_core::CommandKind,
            factory_core::StreamId,
        )>,
    >,
}
impl<'a> std::ops::Deref for Transaction<'a> {
    type Target = Connection<'a>;
    fn deref(&self) -> &Self::Target {
        &self.connection
    }
}
impl<'a> Transaction<'a> {
    fn new(connection: Connection<'a>) -> Self {
        let sync_before = connection.sync_projects.lock().unwrap().clone();
        Self {
            connection,
            finished: false,
            sync_before,
            wake_runners: Default::default(),
            wake_all: Default::default(),
            wake_events: Default::default(),
            wake_sync: Default::default(),
            wake_commands: Default::default(),
            created_work: Default::default(),
        }
    }
    pub(crate) fn wake_sync_on_commit(&self) {
        self.wake_sync.set(true);
    }
    pub(crate) fn wake_runner_on_commit(&self, runner: factory_core::RunnerId) {
        self.wake_runners.borrow_mut().insert(runner);
    }
    // Eligibility changed, but already delivered commands have no new input.
    // Preserve IDs from any command-specific writes in this transaction.
    pub(crate) fn wake_inbox_on_commit(&self, runner: factory_core::RunnerId) {
        self.wake_commands.borrow_mut().entry(runner).or_default();
    }
    pub(crate) fn wake_command_on_commit(
        &self,
        runner: factory_core::RunnerId,
        id: factory_core::CommandId,
    ) {
        self.wake_commands
            .borrow_mut()
            .entry(runner)
            .or_default()
            .insert(id);
    }
    pub(crate) fn wake_all_on_commit(&self) {
        self.wake_all.set(true);
    }
    pub(crate) fn wake_events_on_commit(&self) {
        self.wake_events.set(true);
    }
    pub(crate) fn log_work_on_commit(&self, command: &factory_core::RunnerCommand) {
        self.created_work
            .borrow_mut()
            .push((command.id, command.kind, command.stream_id));
    }
    pub fn commit(self) -> Result<()> {
        self.commit_inner(true)
    }
    fn commit_inner(mut self, publish: bool) -> Result<()> {
        self.connection.ensure_healthy()?;
        let Driver::Transaction(tx) =
            std::mem::replace(self.connection.driver.get_mut(), Driver::Closed)
        else {
            return Err(Error::Closed);
        };
        if let Err(error) = wait(after_commit(tx.commit(), || {
            self.finished = true;
            if publish {
                self.publish();
            }
        })) {
            self.connection.broken.store(true, Ordering::Release);
            return Err(error.into());
        }
        Ok(())
    }
    fn publish(&mut self) {
        self.connection.publish_sync_work();
        if let Some(wakeups) = &self.connection.work_wakeups {
            if self.wake_all.get() {
                wakeups.wake_all();
            } else {
                let broad = self.wake_runners.get_mut();
                for runner in broad.iter() {
                    wakeups.wake(*runner);
                }
                for (runner, ids) in self.wake_commands.get_mut().iter() {
                    if !broad.contains(runner) {
                        wakeups.wake_commands(*runner, ids.iter().copied().collect());
                    }
                }
            }
            if self.wake_events.get() {
                wakeups.events.notify_waiters();
            }
            if self.wake_sync.get() {
                wakeups.sync.signal();
            }
        }
        if !self.created_work.get_mut().is_empty() {
            let at_ms = crate::unix_ms();
            for (id, kind, stream) in self.created_work.get_mut().iter() {
                eprintln!("direct_start event=committed stream={stream} command={id} kind={kind:?} at_ms={at_ms}");
            }
        }
    }
}
impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        if !self.finished {
            *self.connection.sync_projects.lock().unwrap() = std::mem::take(&mut self.sync_before);
        }
        // Native Transaction::drop enqueues ROLLBACK (or rollback to savepoint).
        // PostgreSQL processes it in order before the next request.
    }
}

// Keep notification publication structurally after the awaited native commit.
// In particular dropping a pending commit future never invokes the callback.
async fn after_commit<E>(
    commit: impl std::future::Future<Output = std::result::Result<(), E>>,
    publish: impl FnOnce(),
) -> std::result::Result<(), E> {
    commit.await?;
    publish();
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/database/transaction_tests.rs"]
mod tests;
