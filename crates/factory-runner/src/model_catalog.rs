//! Refresh managed model configuration hourly or on committed provider changes.
use crate::{Args,health::Health,managed_opencode};
use anyhow::Result;
use factory_core::{RegistrationId,RequestId};
use factory_protocol::client::FactoryClient;
use std::time::Duration;
use tokio::time::Instant;

struct Schedule {
    cursor:Option<RequestId>,
    refresh_due:Instant,
}

impl Schedule {
    fn new()->Self {
        Self {cursor:None,refresh_due:Instant::now()+Self::interval()}
    }

    fn interval()->Duration {
        Duration::from_secs(factory_protocol::models::CATALOG_REFRESH_SECONDS)
    }

    fn observed(&mut self,cursor:RequestId) {
        if self.cursor!=Some(cursor) {
            self.cursor=Some(cursor);
            self.refresh_due=Instant::now();
        }
    }

    fn refreshed(&mut self,success:bool) {
        self.refresh_due=Instant::now()+if success {Self::interval()} else {Duration::from_secs(30)};
    }
}

pub(super) async fn run(client:&FactoryClient,args:&Args,registration:RegistrationId,health:&Health)->Result<()> {
    let Some(settings)=args.managed_opencode.as_deref() else {return std::future::pending().await;};
    let path=args.opencode_registration.as_deref().expect("Managed registration");
    let mut schedule=Schedule::new();
    loop {
        if Instant::now()>=schedule.refresh_due {
            let result=managed_opencode::refresh(settings,path,&args.server,args.allows_local_models(),args.no_intents).await;
            schedule.refreshed(result.is_ok());
            health.deferred("Factory model catalog refresh",result)?;
        }
        match tokio::time::timeout_at(schedule.refresh_due,
            client.model_catalog_event(args.id,registration,schedule.cursor)).await {
            Err(_)=>{},
            Ok(Ok(cursor))=>{
                health.deferred("Factory model catalog notifications",Ok(()))?;
                schedule.observed(cursor);
            },
            Ok(Err(factory_protocol::client::ClientError::Http {status,..})) if status.as_u16()==404=>{
                // Rolling upgrade: use the hourly refresh, never rapid polling.
                tokio::time::sleep_until(schedule.refresh_due).await;
            },
            Ok(Err(error))=>{
                health.deferred("Factory model catalog notifications",Err(error.into()))?;
                tokio::time::sleep_until(schedule.refresh_due.min(Instant::now()+Duration::from_secs(30))).await;
            },
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/model_catalog/tests.rs"]
mod tests;
