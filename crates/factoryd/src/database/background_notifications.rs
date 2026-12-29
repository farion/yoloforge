//! LISTEN is a commit-delivered wakeup hint; durable work is reconciled on
//! reconnect. The native connection driver is polled directly, without channels.
use super::{driver, transaction::WORKFLOW_LOCK, Result};
use std::{sync::Arc, time::Duration};
use tokio_postgres::AsyncMessage;
use tokio_util::task::AbortOnDropHandle;

pub(super) fn start(url: String, schema: String, setup: String,
    wakeups: Arc<crate::work_wakeup::Wakeups>) -> tokio::task::JoinHandle<()> {
    driver::runtime().spawn(async move {
        let mut bootstrap = true;
        loop {
            if let Err(error) = listen(&url, &schema, &setup, wakeups.clone(), &mut bootstrap).await {
                wakeups.auth.disconnected();
                eprintln!("Database notifications unavailable: {error}; reconnecting");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    })
}

async fn listen(url: &str, schema: &str, setup: &str,
    wakeups: Arc<crate::work_wakeup::Wakeups>, bootstrap: &mut bool) -> Result<()> {
    let (client, mut connection) = driver::config(url)?.connect(driver::tls()?).await?;
    let notifications = wakeups.clone();
    let schema = schema.to_owned();
    let mut transport = AbortOnDropHandle::new(tokio::spawn(async move {
        loop {
            match futures_util::future::poll_fn(|cx| connection.poll_message(cx)).await {
                Some(Ok(AsyncMessage::Notification(message))) =>
                    dispatch(&notifications, &schema, message.channel(), message.payload()),
                Some(Ok(_)) => {}
                Some(Err(error)) => return Err(super::Error::from(error)),
                None => return Err(super::Error::Closed),
            }
        }
    }));
    client.batch_execute(setup).await?;
    client.batch_execute("LISTEN factory_background; LISTEN factory_events").await?;
    if *bootstrap {
        // One implicit transaction: the lock keeps this from deadlocking with a workflow writer.
        client.batch_execute(&format!("{WORKFLOW_LOCK}; INSERT INTO background_work(kind,project_id)
            SELECT kind,id FROM projects CROSS JOIN
            (VALUES('orchestration'),('statistics'),('decisions'),('tokens'),('purges'),('desktop'),('capacity')) work(kind)
            ON CONFLICT(kind,project_id) DO UPDATE SET revision=excluded.revision,ready_ms=0")).await?;
    }
    *bootstrap = false;
    wakeups.auth.connected();
    wakeups.background_all();
    wakeups.events.notify_waiters();
    wakeups.models.signal();
    wakeups.interrupts.wake_all();
    (&mut transport).await.map_err(|_| super::Error::Closed)?
}

fn dispatch(wakeups: &crate::work_wakeup::Wakeups, schema: &str, channel: &str, payload: &str) {
    if channel == "factory_events" {
        if payload == format!("{schema}:auth") {
            wakeups.auth.invalidate();
            wakeups.background("auth").notify_waiters();
            wakeups.events.notify_waiters();
            return;
        }
        if let Some(kind) = payload.strip_prefix(&format!("{schema}:queue:")) {
            wakeups.background(&format!("queue:{kind}")).notify_waiters();
            return;
        }
        if let Some(runner) = payload.strip_prefix(&format!("{schema}:interrupt:"))
            .and_then(|id| id.parse().ok()) {
            wakeups.interrupts.wake(runner);
            return;
        }
        if payload == format!("{schema}:models") { wakeups.models.signal(); return; }
        if payload == schema { wakeups.events.notify_waiters(); return; }
    }
    if let Some(kind) = payload.strip_prefix(&format!("{schema}:")) {
        if crate::background::KINDS.contains(&kind) || kind == "model-credential-cleanup" {
            wakeups.background(kind).notify_one();
        }
    }
}
