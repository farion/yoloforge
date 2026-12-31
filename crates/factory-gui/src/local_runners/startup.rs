use super::*;
use std::time::Instant;

#[derive(Clone, Debug)]
pub(crate) enum Startup {
    Waiting {
        instance: Option<InstanceId>,
        since: Instant,
        previous_seen: Option<u64>,
        error: Option<String>,
    },
    Failed(String),
}

impl Startup {
    // Runs on the lifecycle worker. A process file alone is not proof of life.
    pub(super) fn confirmed(runner: &LocalRunner, error: Option<&anyhow::Error>) -> Self {
        if let Some(error) = error {
            return Self::Failed(format!("{error:#}"));
        }
        let check = || -> Result<_> {
            let endpoint = control_endpoint(runner, &runner.root()?)?
                .context("Lokale Runner-Steuerung fehlt")?;
            endpoint
                .request("ping")
                .context("Lokaler Runner antwortet nicht")?;
            Ok(endpoint.instance_id.map(|id| id.parse()).transpose()?)
        };
        match check() {
            Ok(instance) => Self::Waiting {
                instance,
                since: Instant::now(),
                previous_seen: None,
                error: None,
            },
            Err(error) => Self::Failed(format!("{error:#}")),
        }
    }

    pub(crate) fn connected(&self, remote: &RunnerView) -> bool {
        let Self::Waiting {
            instance,
            previous_seen,
            ..
        } = self
        else {
            return false;
        };
        if remote.connection != ConnectionState::Online || remote.starting {
            return false;
        }
        match (instance, remote.instance_id) {
            (Some(expected), Some(actual)) => *expected == actual,
            // Older servers omit instance IDs. Never accept their cached
            // pre-restart Online row as confirmation of the replacement.
            _ => previous_seen.is_none_or(|seen| remote.last_seen_unix_ms > seen),
        }
    }

    pub(crate) fn error(&self, online: bool, remote: Option<&RunnerView>) -> Option<String> {
        match self {
            Self::Failed(message)=>Some(message.clone()),
            Self::Waiting {error:Some(message),..}=>Some(message.clone()),
            Self::Waiting {..} if !online=>Some("Keine Verbindung zur Factory".into()),
            Self::Waiting {since,..} if since.elapsed()>=UNREACHABLE_AFTER
                && !remote.is_some_and(|r|r.starting)=>Some(
                    "Lokaler Runner antwortet, aber die Factory hat seine Anmeldung nicht bestätigt. Runner-Protokoll und Zugang prüfen.".into()),
            _=>None,
        }
    }
}

impl LocalRunner {
    pub(crate) fn startup_endpoint(
        &self,
    ) -> Option<(Instant, factory_platform::runner_control::Endpoint)> {
        let Startup::Waiting {
            since, instance, ..
        } = self.startup.as_ref()?
        else {
            return None;
        };
        let endpoint = control_endpoint(self, &self.root().ok()?).ok()??;
        (endpoint.startup_notification && restart_confirmed(&endpoint, *instance))
            .then_some((*since, endpoint))
    }
}

pub(crate) fn reconcile(runners: &mut [LocalRunner], server: &str, views: &[RunnerView]) {
    for runner in runners
        .iter_mut()
        .filter(|r| r.visible(server) && r.startup.is_some())
    {
        if let Some(view) = views.iter().find(|r| r.id == runner.id) {
            if runner
                .startup
                .as_ref()
                .is_some_and(|start| start.connected(view))
            {
                runner.startup = None;
            }
        }
    }
}
