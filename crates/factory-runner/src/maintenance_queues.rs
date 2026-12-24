//! Independent consumers of existing Factory queues. Empty HTTP receives sleep
//! on committed events; one blocked cleanup never delays another queue.
use crate::{Args,journal::Journal,health::Health};
use anyhow::Result;
use factory_core::RegistrationId;
use factory_protocol::client::FactoryClient;
use futures_util::{stream::FuturesUnordered,StreamExt};
use std::time::Duration;
mod recovery;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Step { Empty, Completed, Busy }

#[derive(Clone,Copy)]
enum Queue { Runtime, Session, Direct, Draft, Publication, ReviewSnapshot }

impl Queue {
    fn label(self)->&'static str {
        match self {
            Self::Runtime=>"Runtime cleanup",Self::Session=>"Agent session deletion",
            Self::Direct=>"Direct cleanup",Self::Draft=>"Draft reset",
            Self::Publication=>"Publication recovery",Self::ReviewSnapshot=>"Review snapshot recovery",
        }
    }

    async fn step(self,client:&FactoryClient,journal:&Journal,args:&Args,registration:RegistrationId,position:usize)->Result<Step> {
        match self {
            Self::Publication|Self::ReviewSnapshot=>recovery::step(client,journal,args,registration,
                matches!(self,Self::ReviewSnapshot),position).await,
            Self::Session=>crate::agent_session_cleanup::step(client,journal,args,registration).await,
            Self::Direct=>crate::direct_cleanup::step(client,journal,args,registration).await,
            Self::Draft=>if args.managed_opencode.is_some() {
                crate::draft_reset::step(client,journal,args,registration).await
            } else {std::future::pending().await},
            Self::Runtime=>{
                let commands=client.terminal_cleanup_commands(args.id,registration).await?;
                if commands.is_empty() {return Ok(Step::Empty);}
                for command in commands {
                    let Some(_claim)=journal.claim_command(&command) else {continue};
                    let mut record=tokio::task::block_in_place(||journal.receive(command))?;
                    if record.recovery_required {continue;}
                    crate::termination::process(client,journal,&mut record,args,registration).await?;
                    if record.agent.is_some() && crate::agent_can_handoff(&record.command) {
                        crate::questions::process(client,journal,&mut record,args,registration).await?;
                    }
                }
                // A returned termination can be waiting for native idle or a
                // retained handoff. Retry only that nonempty queue.
                Ok(Step::Busy)
            },
        }
    }
}

pub(crate) async fn run(client:&FactoryClient,journal:&Journal,args:&Args,
    registration:RegistrationId,health:&Health)->Result<()> {
    let mut tasks=FuturesUnordered::new();
    let mut stops=Vec::new();
    for queue in [Queue::Runtime,Queue::Session,Queue::Direct,Queue::Draft,Queue::Publication,Queue::ReviewSnapshot] {
        let client=client.waiting_for_work(20);
        let journal=journal.maintenance_lane()?;
        let (args,health)=(args.clone(),health.clone());
        let (stop,mut stopped)=tokio::sync::oneshot::channel::<()>();
        stops.push(stop);
        tasks.push(crate::spawn_maintenance(move ||tokio::runtime::Handle::current().block_on(async move {
            let mut position=0usize;
            loop {
                let outcome=tokio::select! {
                    biased;
                    _=&mut stopped=>return Ok::<_,anyhow::Error>(()),
                    outcome=queue.step(&client,&journal,&args,registration,position)=>outcome,
                };
                position=position.wrapping_add(1);
                let retry=!matches!(outcome,Ok(Step::Empty|Step::Completed));
                health.deferred(queue.label(),outcome.map(|_|()))?;
                if retry {
                    tokio::select! {
                        _=&mut stopped=>return Ok(()),
                        _=tokio::time::sleep(Duration::from_secs(3))=>{},
                    }
                }
            }
        })));
    }
    while let Some(outcome)=tasks.next().await {outcome??;}
    drop(stops);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get,Router};
    use clap::Parser;
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};

    #[tokio::test]
    async fn empty_maintenance_queues_wait_independently_and_cancel_without_detaching_workers() {
        let calls=Arc::new(AtomicUsize::new(0));
        let entered=Arc::new(tokio::sync::Notify::new());
        let route=get({
            let (calls,entered)=(calls.clone(),entered.clone());
            move || {
                let (calls,entered)=(calls.clone(),entered.clone());
                async move {
                    calls.fetch_add(1,Ordering::SeqCst);
                    entered.notify_one();
                    std::future::pending::<()>().await;
                    axum::Json(serde_json::Value::Null)
                }
            }
        });
        let router=Router::new()
            .route("/v1/runners/{runner}/runtime-cleanups",route.clone())
            .route("/v1/runners/{runner}/agent-session-deletions",route.clone())
            .route("/v1/runners/{runner}/direct-discard",route.clone())
            .route("/v1/runners/{runner}/draft-reset",route.clone())
            .route("/v1/runners/{runner}/publication-recovery",route.clone())
            .route("/v1/runners/{runner}/review-snapshot-recovery",route);
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
        let args=Args::parse_from(["runner","--id",&factory_core::RunnerId::new().to_string(),
            "--name","maintenance-test","--server",&endpoint,"--managed-opencode","unused-in-idle-test"]);
        let temp=tempfile::tempdir().unwrap();
        let journal=Journal::open(&temp.path().join("journal"),&endpoint,args.id).unwrap();
        let client=FactoryClient::new(&endpoint,"test-maintenance-queues-token-at-least-32").unwrap();
        let health=Health::default();
        crate::lifecycle::scope(async {
            tokio::select! {
                result=run(&client,&journal,&args,RegistrationId::new(),&health)=>{
                    panic!("Queues ended before cancellation: {result:?}");
                },
                _=async {
                    loop {
                        let changed=entered.notified();
                        if calls.load(Ordering::SeqCst)==6 {break;}
                        tokio::time::timeout(Duration::from_secs(2),changed).await.unwrap();
                    }
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    assert_eq!(calls.load(Ordering::SeqCst),6,"Empty receives must remain in flight");
                }=>{},
            }
            Ok(())
        }).await.unwrap();
        server.abort();
    }
}
