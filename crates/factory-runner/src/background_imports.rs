//! Historical cursors drain on real changes, never on a sampling clock.
use crate::{archive, health::Health, journal::Journal, statistics_source, Args};
use factory_core::RegistrationId;
use factory_protocol::client::FactoryClient;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{oneshot, Notify},
    time::Instant,
};

const RETRY: Duration = Duration::from_secs(30);

async fn wait_until(due: Option<Instant>) {
    if let Some(due) = due {
        tokio::time::sleep_until(due).await;
    } else {
        std::future::pending::<()>().await;
    }
}

fn deadline(due: Option<u64>) -> Option<Instant> {
    due.map(|due| {
        Instant::now() + Duration::from_millis(due.saturating_sub(crate::startup::unix_ms()))
    })
}

struct Source {
    output: factory_opencode::LiveOutput,
    revision: u64,
}
type Sources = BTreeMap<PathBuf, Source>;

fn sources(
    journal: &Journal,
    args: &Args,
    activity: &Arc<Notify>,
    sources: &mut Sources,
) -> anyhow::Result<()> {
    let paths = journal.import_registrations(args)?;
    sources.retain(|path, _| paths.contains_key(path));
    for (path, sessions) in paths {
        if let Some(source) = sources.get(&path) {
            source.output.watch_activity_sessions(&sessions);
            continue;
        }
        let client = factory_opencode::OpenCodeClient::from_registration(&path)?;
        let output = client.observe_activity(&sessions);
        output.wake_on_change(activity);
        sources.insert(
            path,
            Source {
                output,
                revision: 0,
            },
        );
    }
    Ok(())
}

async fn run(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    health: &Health,
) -> anyhow::Result<()> {
    let changed = journal.changed();
    let activity = Arc::new(Notify::new());
    let mut sources_state = Sources::new();
    let mut version = None;
    let mut due = Some(Instant::now());
    let mut factory = client.command_changes(args.id, registration);
    let mut factory_revision = *factory.borrow_and_update();
    let mut source_retry = None;
    let mut source_version = journal.statistics_source_version()?;
    let mut navigation = crate::navigation_import::State::default();
    // Resume interrupted/previously parked final pages once per lane startup.
    // This is recovery of durable work, never an idle sampling pass.
    journal.wake_statistics_finalizations()?;
    loop {
        let local = changed.notified();
        let native = activity.notified();
        tokio::pin!(local, native);
        local.as_mut().enable();
        native.as_mut().enable();
        let current = journal.import_version()?;
        let journal_changed = version != Some(current);
        let revision = *factory.borrow_and_update();
        let factory_changed = revision != factory_revision;
        let mut native_changed = false;
        let mut native_sessions = BTreeSet::new();
        let mut statistics_sessions = BTreeSet::new();
        for source in sources_state.values_mut() {
            let revision = source.output.revision();
            native_changed |= revision != source.revision;
            if revision != source.revision {
                native_sessions.extend(source.output.take_activity_sessions());
                statistics_sessions.extend(source.output.take_statistics_sessions());
            }
            source.revision = revision;
        }
        statistics_sessions.extend(native_sessions.iter().cloned());
        journal.wake_statistics_sources(&statistics_sessions, crate::startup::unix_ms())?;
        if factory_changed {
            let scope =
                client.command_change_scope(args.id, registration, factory_revision, revision);
            navigation.factory_changed(std::time::Instant::now(), scope.as_deref());
            factory_revision = revision;
            journal.wake_statistics_finalizations()?;
        }
        if journal_changed || source_retry.is_some_and(|due| due <= Instant::now()) {
            let result = sources(journal, args, &activity, &mut sources_state);
            let sources_failed = result.is_err();
            source_retry = sources_failed.then(|| Instant::now() + RETRY);
            health.deferred("Historical import event sources", result)?;
        }
        if journal_changed
            || native_changed
            || factory_changed
            || due.is_some_and(|due| due <= Instant::now())
        {
            // SQLite's data_version excludes this connection's own commits:
            // saving an import cursor must not feed back into another pass.
            version = Some(current);
            let statistics = statistics_source::step(client, journal, args, registration).await;
            if let Err(error) = &statistics {
                eprintln!("Statistics source import deferred: {error:#}");
            }
            health.statistics_imports(&journal.statistics_import_failures()?);
            if statistics
                .as_ref()
                .err()
                .is_some_and(|error| error.downcast_ref::<rusqlite::Error>().is_some())
            {
                return statistics;
            }
            if let Err(error) = navigation
                .step(client, journal, args, registration, &native_sessions)
                .await
            {
                eprintln!("Native navigation import deferred: {error:#}");
            }
            let archive = archive::backfill(client, journal, args, registration).await;
            let busy = matches!(&archive, Ok(crate::maintenance_queues::Step::Busy));
            let archive_progress =
                matches!(&archive, Ok(crate::maintenance_queues::Step::Completed));
            let archive_failed = archive.is_err();
            health.deferred("Session archive import", archive.map(|_| ()))?;
            let discovered = journal.statistics_source_version()?;
            if discovered != source_version || archive_progress {
                let result = sources(journal, args, &activity, &mut sources_state);
                let sources_failed = result.is_err();
                source_retry = sources_failed.then(|| Instant::now() + RETRY);
                health.deferred("Historical import event sources", result)?;
                source_version = discovered;
            }
            let stats_due = deadline(journal.statistics_deadline()?);
            let archive_due = deadline(journal.archive_backfill_deadline()?);
            let archive_due = if archive_failed {
                Some(
                    archive_due
                        .unwrap_or_else(Instant::now)
                        .max(Instant::now() + RETRY),
                )
            } else if busy {
                archive_due.map(|due| due.max(Instant::now() + Duration::from_secs(3)))
            } else {
                archive_due
            };
            due = stats_due
                .into_iter()
                .chain(archive_due)
                .chain(source_retry)
                .chain(navigation.deadline().map(Instant::from_std))
                .min();
            tokio::task::yield_now().await;
            continue;
        }
        tokio::select! {
            biased;
            _=local=>{},
            _=native=>{},
            _=factory.changed()=>{},
            _=wait_until(due)=>{},
        }
    }
}

/// Dropping the sender stops this lane, including an outstanding network read.
pub(crate) fn start(
    client: FactoryClient,
    journal: Journal,
    args: Args,
    registration: RegistrationId,
    health: Health,
) -> oneshot::Sender<()> {
    let (stop, mut stopped) = oneshot::channel();
    crate::spawn_maintenance(move || {
        tokio::runtime::Handle::current().block_on(async {
            loop {
                let result = tokio::select! {
                    biased;
                    _=&mut stopped=>return,
                    result=run(&client,&journal,&args,registration,&health)=>result,
                };
                if let Err(error) = result {
                    eprintln!("Historical imports deferred: {error:#}");
                }
                tokio::select! {_=&mut stopped=>return,_=tokio::time::sleep(RETRY)=>{}}
            }
        })
    });
    stop
}

#[cfg(test)]
#[path = "../tests/unit/background_imports/tests.rs"]
mod tests;
