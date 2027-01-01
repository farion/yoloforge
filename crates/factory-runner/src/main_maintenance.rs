//! Runner maintenance lifecycle.
use super::*;
#[path = "model_catalog.rs"]
mod model_catalog;

pub(super) fn spawn_maintenance<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
) -> lifecycle::Task<T> {
    // A separate thread also isolates synchronous Git, filesystem and SQLite work.
    lifecycle::spawn_blocking(job)
}

pub(super) async fn maintain(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    health: &health::Health,
    registration: RegistrationId,
    connection: tokio::sync::watch::Receiver<Option<Registration>>,
    catalog: tokio::sync::watch::Sender<Option<factory_protocol::models::ClaudeCatalog>>,
) -> Result<()> {
    tokio::select! {
        never=client.forward_sync_cli(Some((args.id,registration)), "", |_| true)=>never,
        result=model_catalog::run(client,args,registration,health,catalog)=>result,
        result=maintenance_queues::run(client,journal,args,registration,health)=>result,
        result=local_mcp::maintain(client,args,registration)=>result,
        result=maintain_local(client,journal,args,health,registration,connection)=>result,
    }
}

pub(super) async fn maintain_local(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    health: &health::Health,
    registration: RegistrationId,
    connection: tokio::sync::watch::Receiver<Option<Registration>>,
) -> Result<()> {
    let mut next_delivery = 0;
    let mut delivery_retry = std::collections::HashMap::new();
    let mut next_presence = std::time::Instant::now();
    let mut presence_candidates = presence::Candidates::new(client, args.id, registration);
    let _imports_stop = background_imports::start(
        client.clone(),
        journal.maintenance_lane()?,
        args.clone(),
        registration,
        health.clone(),
    );
    let _worktree_cleanup_stop = worktree_cleanup::start(
        client.clone(),
        journal.maintenance_lane()?,
        args.clone(),
        registration,
        health.clone(),
    );
    let _project_sync = connected_sync::spawn_durable(connection, {
        let changed = journal.checkout_events.clone();
        let (client, args, journal) = (client.clone(), args.clone(), journal.path().to_owned());
        move |connection| {
            let changed = changed.clone();
            let (client, args, journal) = (client.clone(), args.clone(), journal.clone());
            async move {
                project_sync::maintain_with_turns(
                    &client,
                    &args,
                    registration,
                    &journal,
                    connection,
                    changed,
                )
                .await;
            }
        }
    });
    loop {
        let changed = journal.changed();
        let changed = changed.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        let result = command_maintenance(
            client,
            journal,
            args,
            registration,
            &mut next_delivery,
            &mut delivery_retry,
            health,
        )
        .await;
        let retry = match &result {
            Ok(due) => *due,
            Err(_) => Some(std::time::Instant::now() + Duration::from_secs(3)),
        };
        health.deferred("Runner maintenance", result.map(|_| ()))?;
        if std::time::Instant::now() >= next_presence {
            // Observation must not block command processing indefinitely or turn a
            // missing optional endpoint on an older server into a runner failure.
            let _ = tokio::time::timeout(
                Duration::from_secs(8),
                presence::sync(
                    client,
                    journal,
                    args,
                    registration,
                    &mut presence_candidates,
                ),
            )
            .await;
            next_presence = std::time::Instant::now() + Duration::from_secs(60);
        }
        let mut due = next_presence;
        if let Some(retry) = retry {
            due = due.min(retry);
        }
        if let Some(input_due) = journal.input_cleanup_deadline()? {
            let delay = input_due.saturating_sub(startup::unix_ms());
            due = due.min(
                std::time::Instant::now()
                    + Duration::from_millis(if delay == 0 { 3000 } else { delay }),
            );
        }
        tokio::select! {
             _=presence_candidates.changed()=>{next_presence=std::time::Instant::now();},
            _=&mut changed=>{},
            _=tokio::time::sleep_until(due.into())=>{},
        }
    }
}
