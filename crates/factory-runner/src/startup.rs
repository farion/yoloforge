use factory_core::{AgentPhase, CommandId, CommandKind, RegistrationId, RunnerCommand};
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, directs, ObserveAgent};
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::watch;

/// In-memory only: a restart or new Factory registration must probe again.
#[derive(Default)]
pub(crate) struct Readiness(Mutex<HashMap<CommandId, (RegistrationId, u64, OpenCodeClient)>>);

impl Readiness {
    pub fn retain(&self, pending: &[RunnerCommand]) {
        self.0
            .lock()
            .unwrap()
            .retain(|id, _| pending.iter().any(|command| command.id == *id));
    }

    pub fn take(
        &self,
        command: &RunnerCommand,
        registration: RegistrationId,
    ) -> Option<OpenCodeClient> {
        self.0
            .lock()
            .unwrap()
            .remove(&command.id)
            .filter(|(lease, epoch, _)| *lease == registration && *epoch == command.ownership_epoch)
            .map(|(_, _, client)| client)
    }

    pub fn keep(
        &self,
        command: &RunnerCommand,
        registration: RegistrationId,
        client: OpenCodeClient,
    ) {
        self.0
            .lock()
            .unwrap()
            .insert(command.id, (registration, command.ownership_epoch, client));
    }
}

pub(crate) fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(crate) async fn report_delivery(
    command: &mut RunnerCommand,
    message: &serde_json::Value,
    factory: Option<(&FactoryClient, RegistrationId)>,
) -> anyhow::Result<()> {
    if command
        .agent_spec
        .as_ref()
        .is_some_and(|s| directs::is_manual_role(&s.role))
        && !command.agent_progress.as_ref().is_some_and(|p| {
            matches!(
                p.phase,
                AgentPhase::Running | AgentPhase::WaitingInput | AgentPhase::Finalizing
            )
        })
    {
        let native_ms = message
            .pointer("/time/created")
            .and_then(|value| value.as_f64())
            .filter(|value| *value > 0.0)
            .map(|ms| ms as u64);
        eprintln!(
            "direct_start event=delivered stream={} command={} observed_ms={} native_ms={}",
            command.stream_id,
            command.id,
            unix_ms(),
            native_ms.map_or_else(|| "-".into(), |ms| ms.to_string())
        );
        // Publish the exact-message receipt before question reads, control
        // checks or transcript uploads can stall the visible marker.
        if let Some((client, registration)) = factory {
            let updated = client
                .observe_agent(
                    command.runner_id,
                    registration,
                    command.id,
                    &ObserveAgent {
                        ownership_epoch: command.ownership_epoch,
                        progress: factory_core::AgentProgress {
                            session_id: command.session_id(),
                            message_id: factory_core::agent_message_id(command.id),
                            phase: AgentPhase::Running,
                            summary: "OpenCode received the prompt".into(),
                        },
                    },
                )
                .await?;
            command.agent_progress = updated.agent_progress;
        }
    }
    Ok(())
}

/// A separate, coalescing lane: slow or failed progress writes never hold up Git
/// or OpenCode, and there is at most one observation in flight for this pass.
#[derive(Default)]
pub(crate) struct Updates(Option<watch::Sender<Option<(&'static str, String)>>>);

impl Updates {
    pub fn new(
        client: &FactoryClient,
        registration: RegistrationId,
        command: &RunnerCommand,
    ) -> Self {
        let enabled = match command.kind {
            CommandKind::PrepareWorkspace => {
                directs::startup_step(command.agent_progress.as_ref()).is_some()
            }
            CommandKind::RunAgent => directs::reports_agent_startup(command),
            _ => false,
        };
        if !enabled {
            return Self::default();
        }
        let (sender, mut receiver) = watch::channel::<Option<(&'static str, String)>>(None);
        let client = client.clone();
        let command = command.clone();
        crate::lifecycle::spawn(async move {
            while receiver.changed().await.is_ok() {
                let step = receiver.borrow_and_update().clone();
                if let Some((step, detail)) = step {
                    let request = ObserveAgent {
                        ownership_epoch: command.ownership_epoch,
                        progress: directs::startup_progress(&command, step, &detail),
                    };
                    let _ = tokio::time::timeout(
                        std::time::Duration::from_secs(2),
                        client.observe_agent(command.runner_id, registration, command.id, &request),
                    )
                    .await;
                }
            }
        });
        Self(Some(sender))
    }

    pub fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub fn show(&self, step: &'static str, detail: &str) {
        if let Some(sender) = &self.0 {
            sender.send_replace(Some((step, detail.chars().take(240).collect())));
        }
    }
}
