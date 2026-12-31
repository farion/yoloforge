//! Independent consumers of existing Factory queues. Empty HTTP receives sleep
//! on committed events; one blocked cleanup never delays another queue.
use crate::{health::Health, journal::Journal, Args};
use anyhow::Result;
use factory_core::RegistrationId;
use factory_protocol::client::FactoryClient;
use futures_util::{stream::FuturesUnordered, StreamExt};
use std::time::Duration;
mod recovery;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Empty,
    Completed,
    Busy,
}

#[derive(Clone, Copy)]
enum Queue {
    Runtime,
    Session,
    Direct,
    Draft,
    Publication,
    ReviewSnapshot,
    Validation,
    InputPurge,
}

impl Queue {
    fn label(self) -> &'static str {
        match self {
            Self::Runtime => "Runtime cleanup",
            Self::Session => "Agent session deletion",
            Self::Direct => "Direct cleanup",
            Self::Draft => "Draft reset",
            Self::Publication => "Publication recovery",
            Self::ReviewSnapshot => "Review snapshot recovery",
            Self::Validation => "Project validation",
            Self::InputPurge => "Original input cleanup",
        }
    }

    async fn step(
        self,
        client: &FactoryClient,
        journal: &Journal,
        args: &Args,
        registration: RegistrationId,
        position: usize,
    ) -> Result<Step> {
        match self {
            Self::InputPurge => {
                crate::input_purges::step(client, journal, args, registration).await
            }
            Self::Validation => {
                if args.no_intents || args.containment.is_some() {
                    std::future::pending().await
                } else if let Some(job) = client.next_project_check(args.id, registration).await? {
                    let root = args
                        .workspace_root
                        .as_deref()
                        .ok_or_else(|| anyhow::anyhow!("Workspace root missing"))?;
                    crate::project_checks::execute(client, args.id, registration, job, root).await;
                    Ok(Step::Completed)
                } else {
                    Ok(Step::Empty)
                }
            }
            Self::Publication | Self::ReviewSnapshot => {
                recovery::step(
                    client,
                    journal,
                    args,
                    registration,
                    matches!(self, Self::ReviewSnapshot),
                    position,
                )
                .await
            }
            Self::Session => {
                crate::agent_session_cleanup::step(client, journal, args, registration).await
            }
            Self::Direct => crate::direct_cleanup::step(client, journal, args, registration).await,
            Self::Draft => {
                if args.managed_opencode.is_some() {
                    crate::draft_reset::step(client, journal, args, registration).await
                } else {
                    std::future::pending().await
                }
            }
            Self::Runtime => {
                let commands = client
                    .terminal_cleanup_commands(args.id, registration)
                    .await?;
                if commands.is_empty() {
                    return Ok(Step::Empty);
                }
                for command in commands {
                    let Some(_claim) = journal.claim_command(&command) else {
                        continue;
                    };
                    let mut record = tokio::task::block_in_place(|| journal.receive(command))?;
                    if record.recovery_required {
                        continue;
                    }
                    crate::termination::process(client, journal, &mut record, args, registration)
                        .await?;
                    if record.agent.is_some() && crate::agent_can_handoff(&record.command) {
                        crate::questions::process(client, journal, &mut record, args, registration)
                            .await?;
                    }
                }
                // A returned termination can be waiting for native idle or a
                // retained handoff. Retry only that nonempty queue.
                Ok(Step::Busy)
            }
        }
    }
}

pub(crate) async fn run(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    health: &Health,
) -> Result<()> {
    let mut tasks = FuturesUnordered::new();
    let mut stops = Vec::new();
    for queue in [
        Queue::Runtime,
        Queue::Session,
        Queue::Direct,
        Queue::Draft,
        Queue::Publication,
        Queue::ReviewSnapshot,
        Queue::Validation,
        Queue::InputPurge,
    ] {
        let received = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let connection_label = format!("{} queue", queue.label());
        let client = client.waiting_for_work(20).observing_queue({
            let (health, received, label) =
                (health.clone(), received.clone(), connection_label.clone());
            move |event| match event {
                factory_protocol::client::QueueObservation::Connected => {
                    health.record(&label, &Ok::<_, anyhow::Error>(()))
                }
                factory_protocol::client::QueueObservation::Received => {
                    received.store(true, std::sync::atomic::Ordering::Release)
                }
            }
        });
        let journal = journal.maintenance_lane()?;
        let (args, health) = (args.clone(), health.clone());
        let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
        stops.push(stop);
        tasks.push(crate::spawn_maintenance(move || {
            tokio::runtime::Handle::current().block_on(async move {
                let mut position = 0usize;
                loop {
                    received.store(false, std::sync::atomic::Ordering::Release);
                    let outcome = tokio::select! {
                        biased;
                        _=&mut stopped=>return Ok::<_,anyhow::Error>(()),
                        outcome=queue.step(&client,&journal,&args,registration,position)=>outcome,
                    };
                    position = position.wrapping_add(1);
                    let retry = !matches!(outcome, Ok(Step::Empty | Step::Completed));
                    let label = if outcome.is_err()
                        && !received.load(std::sync::atomic::Ordering::Acquire)
                    {
                        connection_label.as_str()
                    } else {
                        queue.label()
                    };
                    health.deferred(label, outcome.map(|_| ()))?;
                    if retry {
                        tokio::select! {
                            _=&mut stopped=>return Ok(()),
                            _=tokio::time::sleep(Duration::from_secs(3))=>{},
                        }
                    }
                }
            })
        }));
    }
    while let Some(outcome) = tasks.next().await {
        outcome??;
    }
    drop(stops);
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/maintenance_queues/tests.rs"]
mod tests;
