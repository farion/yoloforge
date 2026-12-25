//! PostgreSQL owns invalidation/commit delivery. LISTEN is a wakeup hint; the
//! durable outbox is reconciled after every reconnect, never polled when idle.
use super::*;
use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
use std::time::Duration;
use postgres::fallible_iterator::FallibleIterator;

pub(super) fn start(url:String,schema:String,setup:String,
    wakeups:Arc<crate::work_wakeup::Wakeups>,stopping:Arc<AtomicBool>)->Result<()> {
    std::thread::Builder::new().name("factory-db-notifications".into()).spawn(move || {
        let mut bootstrap=true;
        while !stopping.load(Ordering::Acquire) {
            let listen=||->std::result::Result<Client,Box<dyn std::error::Error>> {
                let tls=postgres_native_tls::MakeTlsConnector::new(native_tls::TlsConnector::new()?);
                let mut config=url.parse::<postgres::Config>()?;
                config.connect_timeout(Duration::from_secs(10));
                let mut client=config.connect(tls)?;
                client.batch_execute(&setup)?;
                client.batch_execute("LISTEN factory_background; LISTEN factory_events")?;
                if bootstrap {
                    client.batch_execute("INSERT INTO background_work(kind,project_id)
                        SELECT kind,id FROM projects CROSS JOIN
                         (VALUES('orchestration'),('statistics'),('decisions'),('tokens'),('purges'),('desktop'),('capacity')) work(kind)
                        ON CONFLICT(kind,project_id) DO UPDATE SET revision=excluded.revision,ready_ms=0")?;
                }
                Ok(client)
            };
            match listen() {
                Ok(mut client)=>{
                    wakeups.auth.connected();
                    bootstrap=false;
                    wakeups.background_all();
                    wakeups.events.notify_waiters();
                    wakeups.models.signal();
                    wakeups.interrupts.wake_all();
                    let mut notifications=client.notifications();
                    while !stopping.load(Ordering::Acquire) {
                        match notifications.timeout_iter(Duration::from_secs(1)).next() {
                            Ok(Some(notification))=>{
                                if notification.channel()=="factory_events" && notification.payload()==format!("{schema}:auth") {
                                    wakeups.auth.invalidate();
                                    wakeups.background("auth").notify_waiters();
                                    wakeups.events.notify_waiters();
                                    continue;
                                }
                                if let Some(kind)=notification.payload().strip_prefix(&format!("{schema}:queue:")) {
                                    if notification.channel()=="factory_events" {
                                        wakeups.background(&format!("queue:{kind}")).notify_waiters();
                                    }
                                    continue;
                                }
                                if let Some(runner)=notification.payload().strip_prefix(&format!("{schema}:interrupt:"))
                                    .and_then(|id|id.parse().ok()) {
                                    if notification.channel()=="factory_events" {wakeups.interrupts.wake(runner);}
                                    continue;
                                }
                                if notification.channel()=="factory_events" && notification.payload()==format!("{schema}:models") {
                                    wakeups.models.signal();
                                    continue;
                                }
                                if notification.channel()=="factory_events" && notification.payload()==schema {
                                    wakeups.events.notify_waiters();
                                    continue;
                                }
                                if let Some(kind)=notification.payload().strip_prefix(&format!("{schema}:")) {
                                    if crate::background::KINDS.contains(&kind) || kind=="model-credential-cleanup" {
                                        wakeups.background(kind).notify_one();
                                    }
                                }
                            },
                            Ok(None)=>{},
                            Err(error)=>{wakeups.auth.disconnected();eprintln!("Database notification connection interrupted: {error}; reconnecting");break;}
                        }
                    }
                },
                Err(error)=>{
                    wakeups.auth.disconnected();
                    eprintln!("Database notifications unavailable: {error}; reconnecting");
                    // This is transport-error recovery, not an idle work poll.
                    std::thread::sleep(Duration::from_secs(1));
                },
            }
        }
    }).map_err(|_|Error::Closed)?;
    Ok(())
}
