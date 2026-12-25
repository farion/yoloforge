use factory_core::{RunnerId, HEARTBEAT_INTERVAL};
use factory_protocol::{
    client::{ClientError, FactoryClient},
    models::{ClaudeCatalog, valid_claude_model_id},
    ErrorCode, Heartbeat, Registration,
};
use std::{path::PathBuf, time::Duration};
use tokio::{
    sync::watch,
    time::{sleep_until, Instant},
};

const RETRY_DELAY: Duration = Duration::from_secs(3);

/// Keeps one server registration alive independently of command processing.
/// The work loop owns the lease: dropping it stops heartbeats for that registration.
pub(crate) struct Lease {
    ready: watch::Receiver<Option<Registration>>,
    task: crate::lifecycle::Task<ClientError>,
    task_joined: bool,
    file_previews: Option<crate::lifecycle::Task<()>>,
    diagnostics: Option<crate::lifecycle::Task<()>>,
    usage_task: Option<crate::lifecycle::Task<()>>,
    usage: watch::Sender<Option<factory_protocol::provider_usage::ProviderUsage>>,
}

impl Lease {
    pub(crate) fn connection(&self) -> watch::Receiver<Option<Registration>> {
        self.ready.clone()
    }

    pub(crate) fn start(
        client: FactoryClient,
        runner: RunnerId,
        opencode_path: Option<PathBuf>,
        local: bool,
        registration: Registration,
        health: super::health::Health,
    ) -> Self {
        Self::spawn(
            client,
            runner,
            opencode_path,
            local,
            registration,
            health,
            HEARTBEAT_INTERVAL,
            RETRY_DELAY,
        )
    }

    fn spawn(
        client: FactoryClient,
        runner: RunnerId,
        opencode_path: Option<PathBuf>,
        local: bool,
        mut registration: Registration,
        health: super::health::Health,
        interval: Duration,
        retry_delay: Duration,
    ) -> Self {
        let (status, ready) = watch::channel(Some(registration.clone()));
        let (usage, quota) = watch::channel(None);
        let mut next = Instant::now() + interval;
        let task = crate::lifecycle::spawn(async move {
            let mut retrying = false;
            loop {
                sleep_until(next).await;
                let started = Instant::now();
                let (opencode, claude_catalog) = tokio::join!(
                    super::opencode_status(&opencode_path),
                    async {
                        if !local || !registration.claude_catalog { return None; }
                        let models = match opencode_path.as_ref().and_then(|path|
                            factory_opencode::OpenCodeClient::from_registration(path).ok()) {
                            Some(client) => client.claude_agent_models(None).await.ok(),
                            None => None,
                        };
                        Some(match models {
                            Some(mut models) => {
                                models.retain(|id| valid_claude_model_id(id));
                                models.truncate(256);
                                ClaudeCatalog::Models(models)
                            }
                            None => ClaudeCatalog::Unavailable,
                        })
                    },
                );
                match client
                    .heartbeat(
                        runner,
                        &Heartbeat {
                            claude_usage: registration.claude_usage.then(|| quota.borrow().clone()).flatten(),
                            issues: registration.runner_health.then(|| {
                                let mut issues = health.issues();
                                if !registration.runner_health_retrying {
                                    for issue in &mut issues { issue.retrying = None; }
                                }
                                issues
                            }),
                            claude_catalog,
                            resources: registration.resource_telemetry.then(factory_platform::resources::latest).flatten(),
                            registration_id: registration.registration_id,
                            opencode,
                        },
                    )
                    .await
                {
                    Ok(current) => {
                        registration = current;
                        if retrying {
                            println!(
                                "Runner {runner} heartbeat recovered; boot {}",
                                registration.boot_id
                            );
                            retrying = false;
                        }
                        status.send_replace(Some(registration.clone()));
                        next = started + interval;
                    }
                    Err(error) if retryable(&error) => {
                        if !retrying {
                            eprintln!("Runner {runner} heartbeat failed; retrying: {error}");
                            status.send_replace(None);
                            retrying = true;
                        }
                        next = Instant::now() + retry_delay;
                    }
                    Err(error) => {
                        // Stop advertising the lease before closing the channel.
                        // The caller handles registration loss and permanent errors.
                        status.send_replace(None);
                        return error;
                    }
                }
            }
        });
        Self { ready, task, task_joined: false, file_previews: None, diagnostics: None, usage_task: None, usage }
    }

    pub(crate) fn start_claude_usage(&mut self, settings: Option<PathBuf>) {
        let Some(settings) = settings else { return; };
        let quota = self.usage.clone();
        let Ok(client) = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none()).build() else { return; };
        self.usage_task = Some(crate::lifecycle::spawn(async move {
            loop {
                quota.send_replace(Some(super::claude_usage::sample(&settings, &client).await));
                tokio::time::sleep(Duration::from_secs(factory_protocol::provider_usage::REFRESH_SECONDS)).await;
            }
        }));
    }

    pub(crate) fn start_file_previews(&mut self, client: FactoryClient, runner: RunnerId, registration: factory_core::RegistrationId, journal: PathBuf) {
        self.diagnostics = Some(crate::lifecycle::spawn(super::runner_diagnostics::listen(client.clone(), runner, registration)));
        self.file_previews = Some(crate::lifecycle::spawn(super::file_preview::listen(client, runner, registration, journal)));
    }

    /// Called only at work-loop boundaries, so losing a lease does not cancel
    /// an in-progress command or its local journal updates.
    pub(crate) async fn ready(&mut self) -> Result<Registration, ClientError> {
        if self.ready.has_changed().is_ok() {
            if let Ok(status) = self.ready.wait_for(Option::is_some).await {
                return Ok(status.as_ref().expect("ready lease").clone());
            }
        }
        if self.task_joined { return Err(ClientError::InvalidResponse); }
        let result = (&mut self.task).await;
        self.task_joined = true;
        // The lifecycle supervisor also preserves the original panic as an error.
        Err(result.unwrap_or(ClientError::InvalidResponse))
    }

    pub(crate) async fn shutdown(&mut self) -> anyhow::Result<()> {
        self.task.abort();
        let tasks: Vec<_> = [&mut self.file_previews, &mut self.diagnostics, &mut self.usage_task]
            .into_iter().filter_map(Option::take).collect();
        for task in &tasks { task.abort(); }
        let mut errors = Vec::new();
        for task in tasks {
            if let Err(error) = task.await {
                if !error.is_cancelled() { errors.push(error.to_string()); }
            }
        }
        if !self.task_joined {
            let result = (&mut self.task).await;
            self.task_joined = true;
            match result {
                Err(error) if !error.is_cancelled() => errors.push(error.to_string()),
                Ok(error) => eprintln!("Runner heartbeat ended: {error}"),
                _ => (),
            }
        }
        anyhow::ensure!(errors.is_empty(), "Runner lease shutdown: {}", errors.join("; "));
        Ok(())
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(task) = &self.file_previews { task.abort(); }
        if let Some(task) = &self.diagnostics { task.abort(); }
        if let Some(task) = &self.usage_task { task.abort(); }
        self.task.abort();
    }
}

fn retryable(error: &ClientError) -> bool {
    match error {
        ClientError::Transport | ClientError::RequestTimeout | ClientError::DesktopSnapshotTimeout => true,
        ClientError::Http { status, .. } => status.is_server_error(),
        ClientError::InvalidResponse | ClientError::DesktopReadTooLarge
            | ClientError::UnsupportedIntentState => false,
    }
}

pub(crate) fn registration_lost(error: &ClientError) -> bool {
    // Missing commands and missing routes do not invalidate the heartbeat lease.
    // The client normalizes legacy heartbeat responses at that endpoint only.
    matches!(error, ClientError::Http {
        code: Some(ErrorCode::RegistrationExpired), ..
    })
}

pub(crate) fn deployment_route_unavailable(error: &ClientError) -> bool {
    // During container replacement the reverse proxy may return its own 404
    // before the Factory router exists. This is not a credential rejection.
    matches!(error, ClientError::Http { status, code: None, .. }
        if *status == reqwest::StatusCode::NOT_FOUND)
}

#[cfg(test)]
#[path = "../tests/unit/heartbeat/tests.rs"]
mod tests;
