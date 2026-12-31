//! Runner transport for shared current-process diagnostics.
use factory_core::{RegistrationId, RunnerId};
use factory_protocol::{client::FactoryClient, process_logs, runner_diagnostics::Page};
use std::time::Duration;

pub(crate) use process_logs::record;

pub(crate) async fn listen(client: FactoryClient, runner: RunnerId, registration: RegistrationId) {
    loop {
        match client.poll_runner_diagnostics(runner, registration).await {
            Ok(Some(job)) => {
                // Preserve the Runner wire contract for older servers.
                let page = match process_logs::page(&job.query) {
                    Page::Error { code } if code == "process_restarted" => {
                        Page::error("runner_restarted")
                    }
                    page => page,
                };
                let _ = client
                    .report_runner_diagnostics(runner, registration, job.id, &page)
                    .await;
            }
            Ok(None) => {}
            Err(error) if super::heartbeat::registration_lost(&error) => return,
            Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
        }
    }
}
