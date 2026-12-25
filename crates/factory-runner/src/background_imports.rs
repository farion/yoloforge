//! Historical cursors drain on real changes, never on a sampling clock.
use crate::{Args,archive,health::Health,journal::Journal,statistics_source};
use factory_protocol::client::FactoryClient;
use factory_core::RegistrationId;
use std::{collections::BTreeMap,path::PathBuf,sync::Arc,time::Duration};
use tokio::{sync::{Notify,oneshot},time::Instant};

const RETRY:Duration=Duration::from_secs(30);

async fn wait_until(due:Option<Instant>) {
    if let Some(due)=due {tokio::time::sleep_until(due).await;}
    else {std::future::pending::<()>().await;}
}

fn deadline(due:Option<u64>)->Option<Instant> {
    due.map(|due|Instant::now()+Duration::from_millis(due.saturating_sub(crate::startup::unix_ms())))
}

struct Source {output:factory_opencode::LiveOutput,revision:u64}
type Sources=BTreeMap<PathBuf,Source>;

fn sources(journal:&Journal,args:&Args,activity:&Arc<Notify>,sources:&mut Sources)->anyhow::Result<()> {
    let paths=journal.import_registrations(args)?;
    sources.retain(|path,_|paths.contains_key(path));
    for (path,sessions) in paths {
        if let Some(source)=sources.get(&path) {source.output.watch_activity_sessions(&sessions);continue;}
        let client=factory_opencode::OpenCodeClient::from_registration(&path)?;
        let output=client.observe_activity(&sessions);
        output.wake_on_change(activity);
        sources.insert(path,Source {output,revision:0});
    }
    Ok(())
}

async fn run(client:&FactoryClient,journal:&Journal,args:&Args,
    registration:RegistrationId,health:&Health)->anyhow::Result<()> {
    let changed=journal.changed();
    let activity=Arc::new(Notify::new());
    let mut sources_state=Sources::new();
    let mut version=None;
    let mut due=Some(Instant::now());
    let mut factory=client.command_changes(args.id,registration);
    let mut sources_failed=false;
    let mut source_version=journal.statistics_source_version()?;
    loop {
        let local=changed.notified();
        let native=activity.notified();
        tokio::pin!(local,native);
        local.as_mut().enable();
        native.as_mut().enable();
        let current=journal.import_version()?;
        let journal_changed=version!=Some(current);
        let factory_changed=factory.has_changed().unwrap_or(false);
        if factory_changed {factory.borrow_and_update();}
        let mut native_changed=false;
        for source in sources_state.values_mut() {
            let revision=source.output.revision();
            native_changed|=revision!=source.revision;
            source.revision=revision;
        }
        if journal_changed || native_changed || factory_changed {
            journal.wake_statistics_sources()?;
        }
        if journal_changed || sources_failed && due.is_some_and(|due|due<=Instant::now()) {
                let result=sources(journal,args,&activity,&mut sources_state);
                sources_failed=result.is_err();
                health.deferred("Historical import event sources",result)?;
        }
        if journal_changed || native_changed || factory_changed || due.is_some_and(|due|due<=Instant::now()) {
            // SQLite's data_version excludes this connection's own commits:
            // saving an import cursor must not feed back into another pass.
            version=Some(current);
            let statistics=statistics_source::step(client,journal,args,registration).await;
            let stats_failed=statistics.is_err();
            if let Err(error)=&statistics {eprintln!("Statistics source import deferred: {error:#}");}
            let archive=archive::backfill(client,journal,args,registration).await;
            let busy=matches!(&archive,Ok(crate::maintenance_queues::Step::Busy));
            let archive_progress=matches!(&archive,Ok(crate::maintenance_queues::Step::Completed));
            let archive_failed=archive.is_err();
            health.deferred("Session archive import",archive.map(|_|()))?;
            let discovered=journal.statistics_source_version()?;
            if discovered!=source_version || archive_progress {
                let result=sources(journal,args,&activity,&mut sources_state);
                sources_failed=result.is_err();
                health.deferred("Historical import event sources",result)?;
                source_version=discovered;
            }
            let stats_due=deadline(journal.statistics_deadline()?);
            let archive_due=deadline(journal.archive_backfill_deadline()?);
            let archive_due=if busy {archive_due.map(|due|due.max(Instant::now()+Duration::from_secs(3)))}
                else {archive_due};
            due=stats_due.into_iter().chain(archive_due).min();
            if stats_failed || archive_failed || sources_failed {
                due=Some(due.unwrap_or_else(||Instant::now()+RETRY).max(Instant::now()+RETRY));
            }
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
pub(crate) fn start(client:FactoryClient,journal:Journal,args:Args,
    registration:RegistrationId,health:Health)->oneshot::Sender<()> {
    let (stop,mut stopped)=oneshot::channel();
    crate::spawn_maintenance(move ||tokio::runtime::Handle::current().block_on(async {
        loop {
            let result=tokio::select! {
                biased;
                _=&mut stopped=>return,
                result=run(&client,&journal,&args,registration,&health)=>result,
            };
            if let Err(error)=result {eprintln!("Historical imports deferred: {error:#}");}
            tokio::select! {_=&mut stopped=>return,_=tokio::time::sleep(RETRY)=>{}}
        }
    }));
    stop
}

#[cfg(test)]
#[path = "../tests/unit/background_imports/tests.rs"]
mod tests;
