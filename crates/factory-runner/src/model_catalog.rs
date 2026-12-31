//! Refresh managed model configuration hourly or on committed provider changes.
use crate::{health::Health, managed_opencode, Args};
use anyhow::Result;
use factory_core::{RegistrationId, RequestId};
use factory_protocol::client::FactoryClient;
use std::time::Duration;
use tokio::time::Instant;

struct Schedule {
    cursor: Option<RequestId>,
    refresh_due: Instant,
}

impl Schedule {
    fn new() -> Self {
        Self {
            cursor: None,
            refresh_due: Instant::now() + Self::interval(),
        }
    }

    fn interval() -> Duration {
        Duration::from_secs(factory_protocol::models::CATALOG_REFRESH_SECONDS)
    }

    fn observed(&mut self, cursor: RequestId) {
        if self.cursor != Some(cursor) {
            self.cursor = Some(cursor);
            self.refresh_due = Instant::now();
        }
    }

    fn refreshed(&mut self, success: bool) {
        self.refresh_due = Instant::now()
            + if success {
                Self::interval()
            } else {
                Duration::from_secs(30)
            };
    }
}

#[derive(Default)]
struct NativeSchedule {
    enabled: bool,
    due: Option<Instant>,
}
impl NativeSchedule {
    fn configured(&mut self, enabled: bool) {
        if enabled && !self.enabled {
            self.due = Some(Instant::now());
        }
        if !enabled {
            self.due = None;
        }
        self.enabled = enabled;
    }
    fn refreshed(&mut self) {
        self.due = Some(Instant::now() + Schedule::interval());
    }
}

async fn native(args: &Args, detailed: bool) -> Result<factory_protocol::models::ClaudeCatalog> {
    let path = args
        .opencode_registration
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("OpenCode registration missing"))?;
    let client = factory_opencode::OpenCodeClient::from_registration(path)?;
    let models = client.claude_agent_catalog(None).await?;
    Ok(if detailed {
        factory_protocol::models::ClaudeCatalog::Detailed(models)
    } else {
        factory_protocol::models::ClaudeCatalog::Models(models.into_keys().collect())
    })
}

pub(super) async fn run(
    client: &FactoryClient,
    args: &Args,
    registration: RegistrationId,
    health: &Health,
    catalog: tokio::sync::watch::Sender<Option<factory_protocol::models::ClaudeCatalog>>,
) -> Result<()> {
    let mut schedule = Schedule::new();
    let mut native_schedule = NativeSchedule::default();
    let mut model_details = false;
    loop {
        if Instant::now() >= schedule.refresh_due && args.managed_opencode.is_some() {
            let settings = args.managed_opencode.as_deref().expect("Managed settings");
            let path = args
                .opencode_registration
                .as_deref()
                .expect("Managed registration");
            let result = managed_opencode::refresh(
                settings,
                path,
                &args.server,
                args.allows_local_models(),
                args.no_intents,
            )
            .await;
            schedule.refreshed(result.is_ok());
            health.deferred("Factory model catalog refresh", result)?;
        }
        if native_schedule.due.is_some_and(|due| due <= Instant::now()) {
            let result = native(args, model_details).await;
            native_schedule.refreshed();
            catalog.send_replace(Some(
                result
                    .as_ref()
                    .cloned()
                    .unwrap_or(factory_protocol::models::ClaudeCatalog::Unavailable),
            ));
            health.deferred("Claude model catalog refresh", result.map(|_| ()))?;
        }
        let managed_due = args
            .managed_opencode
            .is_some()
            .then_some(schedule.refresh_due);
        let due = managed_due.into_iter().chain(native_schedule.due).min();
        let receive = client.model_catalog_state(args.id, registration, schedule.cursor);
        let received = if let Some(due) = due {
            tokio::time::timeout_at(due, receive).await
        } else {
            Ok(receive.await)
        };
        match received {
            Err(_) => {}
            Ok(Ok(state)) => {
                health.deferred("Factory model catalog notifications", Ok(()))?;
                schedule.observed(state.revision);
                model_details = state.model_details;
                native_schedule.configured(state.claude_enabled && args.allows_local_models());
            }
            Ok(Err(factory_protocol::client::ClientError::Http { status, .. }))
                if status.as_u16() == 404 =>
            {
                // Rolling upgrade: use the hourly refresh, never rapid polling.
                tokio::time::sleep_until(
                    due.unwrap_or_else(|| Instant::now() + Schedule::interval()),
                )
                .await;
            }
            Ok(Err(error)) => {
                health.deferred("Factory model catalog notifications", Err(error.into()))?;
                tokio::time::sleep_until(due.map_or_else(
                    || Instant::now() + Duration::from_secs(30),
                    |due| due.min(Instant::now() + Duration::from_secs(30)),
                ))
                .await;
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/model_catalog/tests.rs"]
mod tests;
