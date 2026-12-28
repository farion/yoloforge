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
        let (status, ready) = watch::channel(None);
        let (usage, quota) = watch::channel(None);
        let (catalog,mut observed_catalog)=watch::channel(None::<ClaudeCatalog>);
        let (presence_state,mut presence_changed)=watch::channel(false);
        let presence=Some({
            let client=client.clone();
            let presence_state=presence_state.clone();
            let status=status.clone();
            let registration=registration.registration_id;
            let health=health.clone();
            crate::lifecycle::spawn(async move {
                loop {
                    let result=match client.runner_presence(runner,registration).await {
                        Ok(mut stream)=>{
                            health.record("Runner presence",&Ok::<_,anyhow::Error>(()));
                            presence_state.send_replace(true);
                            stream.wait().await.map_err(anyhow::Error::from)
                        },
                        Err(error)=>Err(anyhow::Error::from(error)),
                    };
                    presence_state.send_if_modified(|online| {
                        if !*online {return false;}
                        *online=false;
                        true
                    });
                    // Presence loss must stop new work even while a heartbeat
                    // request is still in flight.
                    status.send_replace(None);
                    health.record("Runner presence",&result);
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            })
        });
        let mut health_changed=health.changed();
        let mut resources_changed=factory_platform::resources::changes();
        let mut next=Instant::now();
        let task = crate::lifecycle::spawn(async move {
            let mut retrying = false;
            let mut heartbeat_ready = false;
            let mut presence_seen = false;
            let mut pending_catalog=None;
            loop {
                let catalog_woken=tokio::select! {
                    _=sleep_until(next)=>false,
                    _=health_changed.changed()=>false,
                    _=resources_changed.changed()=>false,
                    _=presence_changed.changed()=>{
                        let online=*presence_changed.borrow_and_update();
                        status.send_replace((heartbeat_ready && online)
                            .then(|| registration.clone()));
                        // Presence reconnection restores scheduler hardware/capacity
                        // through the existing heartbeat, not after the idle cadence.
                        if online {
                            if presence_seen {next=Instant::now();}
                            presence_seen=true;
                        }
                        continue;
                    },
                    _=observed_catalog.changed()=>true,
                };
                let started = Instant::now();
                let opencode=super::opencode_status(&opencode_path).await;
                if catalog_woken || observed_catalog.has_changed().unwrap_or(false) {
                    pending_catalog=observed_catalog.borrow_and_update().clone();
                }
                let claude_usage = quota.borrow().clone();
                match client
                    .heartbeat(
                        runner,
                        &Heartbeat {
                            claude_usage,
                            issues: Some(health.issues()),
                            claude_catalog:if local {pending_catalog.clone()} else {None},
                            resources: factory_platform::resources::latest(),
                            registration_id: registration.registration_id,
                            opencode,
                        },
                    )
                    .await
                {
                    Ok(current) => {
                        heartbeat_ready = true;
                        pending_catalog=None;
                        registration = current;
                        if retrying {
                            println!(
                                "Runner {runner} heartbeat recovered; boot {}",
                                registration.boot_id
                            );
                            retrying = false;
                        }
                        let online=*presence_changed.borrow_and_update();
                        presence_seen|=online;
                        status.send_replace(online.then(||registration.clone()));
                        next = started + cadence.interval(&registration);
                    }
                    Err(error) if retryable(&error) => {
                        heartbeat_ready = false;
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
        if self.task_joined { return Err(ClientError::InvalidResponse); }
        // Presence also owns a status sender, so channel closure cannot signal
        // that the heartbeat task has ended with a permanent error.
        let finished = tokio::select! {
            biased;
            result = &mut self.task => Some(result),
            status = self.ready.wait_for(Option::is_some) => {
                if let Ok(status) = status {
                    return Ok(status.as_ref().expect("ready lease").clone());
                }
                None
            }
        };
        let result = match finished {
            Some(result) => result,
            None => (&mut self.task).await,
        };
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

pub(crate) fn retryable(error: &ClientError) -> bool {
    if registration_lost(error) {return false;}
    match error {
        ClientError::Transport | ClientError::RequestTimeout | ClientError::DesktopSnapshotTimeout => true,
        ClientError::Http { status, .. } => status.is_server_error(),
        ClientError::InvalidResponse | ClientError::DesktopReadTooLarge
            | ClientError::UnsupportedIntentState => false,
    }
}

pub(crate) fn registration_lost(error: &ClientError) -> bool {
    // Only the explicit registration error invalidates the lease; missing routes
    // and missing commands are not registration loss.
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
