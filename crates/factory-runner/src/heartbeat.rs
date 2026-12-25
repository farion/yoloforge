use factory_core::{RunnerId, HEARTBEAT_INTERVAL};
use factory_protocol::{
    client::{ClientError, FactoryClient},
    models::ClaudeCatalog,
    ErrorCode, Heartbeat, Registration,
};
use std::{path::PathBuf, time::Duration};
use tokio::{
    sync::watch,
    time::{sleep_until, Instant},
};

const RETRY_DELAY: Duration = Duration::from_secs(3);

enum Cadence {
    Negotiated,
    #[cfg(test)]
    Fixed(Duration),
}
impl Cadence {
    fn interval(&self,registration:&Registration)->Duration {
        match self {
            Self::Negotiated=>Duration::from_secs(if registration.heartbeat_seconds==0 {
                HEARTBEAT_INTERVAL.as_secs()
            } else {registration.heartbeat_seconds.clamp(1,3600)}),
            #[cfg(test)]
            Self::Fixed(interval)=>*interval,
        }
    }
}

/// Keeps one server registration alive independently of command processing.
/// The work loop owns the lease: dropping it stops heartbeats for that registration.
pub(crate) struct Lease {
    presence:Option<crate::lifecycle::Task<()>>,
    ready: watch::Receiver<Option<Registration>>,
    task: crate::lifecycle::Task<ClientError>,
    task_joined: bool,
    file_previews: Option<crate::lifecycle::Task<()>>,
    diagnostics: Option<crate::lifecycle::Task<()>>,
    usage_task: Option<crate::lifecycle::Task<()>>,
    usage: watch::Sender<Option<factory_protocol::provider_usage::ProviderUsage>>,
    catalog:watch::Sender<Option<ClaudeCatalog>>,
}

impl Lease {
    pub(crate) fn catalog(&self)->watch::Sender<Option<ClaudeCatalog>> {self.catalog.clone()}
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
            Cadence::Negotiated,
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
        cadence: Cadence,
        retry_delay: Duration,
    ) -> Self {
        let (status, ready) = watch::channel(Some(registration.clone()));
        let (usage, quota) = watch::channel(None);
        let (catalog,mut observed_catalog)=watch::channel(None::<ClaudeCatalog>);
        let (presence_state,mut presence_changed)=watch::channel(!registration.runner_presence);
        let presence=registration.runner_presence.then(|| {
            let client=client.clone();
            let presence_state=presence_state.clone();
            let registration=registration.registration_id;
            let health=health.clone();
            crate::lifecycle::spawn(async move {
                loop {
                    let result=match client.runner_presence(runner,registration).await {
                        Ok(mut stream)=>{
                            health.record("Runner presence",&Ok::<_,anyhow::Error>(()));
                            presence_state.send_replace(true);
                            stream.wait().await
                        },
                        Err(error)=>Err(error),
                    };
                    presence_state.send_if_modified(|online| {
                        if !*online {return false;}
                        *online=false;
                        true
                    });
                    health.record("Runner presence",&result.map_err(anyhow::Error::from));
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            })
        });
        // A legacy registration has no presence task; keep its channel open.
        let legacy_presence=(!registration.runner_presence).then_some(presence_state);
        let mut health_changed=health.changed();
        let mut resources_changed=factory_platform::resources::changes();
        let mut next=Instant::now();
        let task = crate::lifecycle::spawn(async move {
            let _legacy_presence=legacy_presence;
            let mut retrying = false;
            let mut pending_catalog=None;
            loop {
                let catalog_woken=tokio::select! {
                    _=sleep_until(next)=>false,
                    _=health_changed.changed()=>false,
                    _=resources_changed.changed()=>false,
                    _=presence_changed.changed()=>{
                        if registration.runner_presence && !*presence_changed.borrow() {
                            status.send_replace(None);
                        }
                        false
                    },
                    _=observed_catalog.changed()=>true,
                };
                let started = Instant::now();
                let opencode=super::opencode_status(&opencode_path).await;
                if catalog_woken || observed_catalog.has_changed().unwrap_or(false) {
                    pending_catalog=observed_catalog.borrow_and_update().clone();
                }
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
                            claude_catalog:if local && registration.claude_catalog {pending_catalog.clone()} else {None},
                            resources: registration.resource_telemetry.then(factory_platform::resources::latest).flatten(),
                            registration_id: registration.registration_id,
                            opencode,
                        },
                    )
                    .await
                {
                    Ok(current) => {
                        pending_catalog=None;
                        registration = current;
                        if retrying {
                            println!(
                                "Runner {runner} heartbeat recovered; boot {}",
                                registration.boot_id
                            );
                            retrying = false;
                        }
                        status.send_replace((!registration.runner_presence || *presence_changed.borrow())
                            .then(||registration.clone()));
                        next = started + cadence.interval(&registration);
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
        Self { presence, ready, task, task_joined: false, file_previews: None, diagnostics: None, usage_task: None, usage, catalog }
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
        let tasks: Vec<_> = [&mut self.presence,&mut self.file_previews, &mut self.diagnostics, &mut self.usage_task]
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
        if let Some(task)=&self.presence {task.abort();}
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
