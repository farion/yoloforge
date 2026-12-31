//! LISTEN is a commit-delivered wakeup hint; durable work is reconciled on
//! reconnect. The native connection driver is polled directly, without channels.
use super::{driver, Result};
use std::{sync::Arc, time::Duration};
use tokio_postgres::AsyncMessage;
use tokio_util::task::AbortOnDropHandle;

pub(super) fn start(
    url: String,
    schema: String,
    setup: String,
    wakeups: Arc<crate::work_wakeup::Wakeups>,
) -> tokio::task::JoinHandle<()> {
    driver::runtime().spawn(async move {
        let mut bootstrap = true;
        loop {
            if let Err(error) = listen(&url, &schema, &setup, wakeups.clone(), &mut bootstrap).await
            {
                wakeups.auth.disconnected();
                eprintln!("Database notifications unavailable: {error}; reconnecting");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    })
}

async fn listen(
    url: &str,
    schema: &str,
    setup: &str,
    wakeups: Arc<crate::work_wakeup::Wakeups>,
    bootstrap: &mut bool,
) -> Result<()> {
    let (client, mut connection) = driver::config(url)?.connect(driver::tls()?).await?;
    let notifications = wakeups.clone();
    let schema = schema.to_owned();
    let mut transport = AbortOnDropHandle::new(tokio::spawn(async move {
        loop {
            match futures_util::future::poll_fn(|cx| connection.poll_message(cx)).await {
                Some(Ok(AsyncMessage::Notification(message))) => dispatch(
                    &notifications,
                    &schema,
                    message.channel(),
                    message.payload(),
                ),
                Some(Ok(_)) => {}
                Some(Err(error)) => return Err(super::Error::from(error)),
                None => return Err(super::Error::Closed),
            }
        }
    }));
    client.batch_execute(setup).await?;
    client
        .batch_execute("LISTEN factory_background; LISTEN factory_events")
        .await?;
    if *bootstrap {
        client.batch_execute("INSERT INTO background_work(kind,project_id)
            SELECT kind,id FROM active_projects CROSS JOIN
            (VALUES('orchestration'),('scheduler'),('desktop'),('capacity'),('tokens')) work(kind)
            UNION ALL SELECT 'supervisor',project_id FROM supervisor_policies WHERE enabled
            UNION SELECT 'supervisor',project_id FROM supervisor_evaluations WHERE resolved=0
            UNION SELECT 'purges',t.project_id FROM input_purges p JOIN tickets t ON t.id=p.ticket_id
                WHERE p.complete=0 AND ((p.prepared=0 AND p.checked_ms=0) OR (p.prepared=1 AND NOT EXISTS
                    (SELECT 1 FROM input_purge_jobs j WHERE j.ticket_id=p.ticket_id AND j.complete=0)))
            UNION SELECT kind,p.id FROM (SELECT min(id) AS id FROM projects) p CROSS JOIN
                (VALUES('statistics'),('decisions')) work(kind) WHERE p.id IS NOT NULL
            ON CONFLICT(kind,project_id,producer) DO NOTHING").await?;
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
            wakeups
                .background(&format!("queue:{kind}"))
                .notify_waiters();
            return;
        }
        if let Some(runner) = payload
            .strip_prefix(&format!("{schema}:interrupt:"))
            .and_then(|id| id.parse().ok())
        {
            wakeups.interrupts.wake(runner);
            return;
        }
        if payload == format!("{schema}:models") {
            wakeups.models.signal();
            return;
        }
        if payload == schema {
            wakeups.events.notify_waiters();
            return;
        }
    }
    if let Some(kind) = payload.strip_prefix(&format!("{schema}:")) {
        if crate::background::KINDS.contains(&kind) || kind == "model-credential-cleanup" {
            wakeups.background(kind).notify_one();
        }
    }
}
