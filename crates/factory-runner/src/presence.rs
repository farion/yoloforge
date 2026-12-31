//! Read-only, host-local evidence. Never infer service liveness from command state.
use crate::{journal::Journal, setup, Args};
use anyhow::Result;
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, *};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
type ServiceSessions = (
    OpenCodeClient,
    Vec<(CommandId, String, String)>,
    Vec<CommandId>,
);

pub(crate) struct Candidates {
    changes: tokio::sync::watch::Receiver<Option<u64>>,
    observed: Option<u64>,
    commands: Option<Vec<RunnerCommand>>,
}

impl Candidates {
    pub(crate) fn new(
        client: &FactoryClient,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Self {
        Self {
            changes: client.command_changes(runner, registration),
            observed: None,
            commands: None,
        }
    }

    fn needs_read(&self, revision: Option<u64>) -> bool {
        self.commands.is_none() || revision.is_none() || self.observed != revision
    }

    async fn read(&mut self, client: &FactoryClient, runner: RunnerId) -> Result<&[RunnerCommand]> {
        // An update arriving during the HTTP read stays pending in the watch.
        let revision = *self.changes.borrow_and_update();
        if self.needs_read(revision) {
            self.commands = Some(client.runner_presence_candidates(runner).await?);
            self.observed = revision;
        }
        Ok(self.commands.as_deref().unwrap_or_default())
    }

    pub(crate) async fn changed(&mut self) {
        if self.changes.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

pub async fn sync(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    candidates: &mut Candidates,
) -> Result<()> {
    let candidates = candidates.read(client, args.id).await?;
    let mut latest = BTreeMap::new();
    for c in candidates
        .iter()
        .rev()
        .filter(|c| c.runner_id == args.id && c.kind == CommandKind::RunAgent)
    {
        if latest.contains_key(&c.session_root()) {
            continue;
        }
        if let Some(record) = journal.record(c.id)? {
            if record.agent.is_some() {
                latest.insert(c.session_root(), (c, record));
            }
        }
    }
    let mut services: BTreeMap<String, ServiceSessions> = BTreeMap::new();
    for (c, record) in latest.into_values() {
        let Some(execution) = record.agent else {
            continue;
        };
        let effective = setup::effective(args, &record.command)?;
        let Some(path) = effective.opencode_registration else {
            continue;
        };
        let Ok(oc) = OpenCodeClient::from_registration(&path) else {
            continue;
        };
        if oc.endpoint() != execution.endpoint {
            continue;
        }
        services
            .entry(execution.endpoint)
            .or_insert_with(|| (oc, vec![], vec![]))
            .1
            .push((c.id, c.session_id(), execution.workspace.path));
    }
    for c in candidates.iter().filter(|c| {
        c.runner_id == args.id
            && c.kind == CommandKind::PrepareWorkspace
            && c.state == CommandState::Succeeded
    }) {
        let effective = setup::effective(args, c)?;
        if let Some(path) = effective.opencode_registration {
            if let Ok(oc) = OpenCodeClient::from_registration(&path) {
                services
                    .entry(oc.endpoint().to_string())
                    .or_insert_with(|| (oc, vec![], vec![]))
                    .2
                    .push(c.id);
            }
        }
    }
    if let Some(path) = &args.opencode_registration {
        if let Ok(oc) = OpenCodeClient::from_registration(path) {
            services
                .entry(oc.endpoint().to_string())
                .or_insert((oc, vec![], vec![]));
        }
    }
    let mut instances = Vec::new();
    for (endpoint, (oc, commands, mut ids)) in services {
        if !matches!(oc.status().await, OpenCodeStatus::Ready { .. }) {
            continue;
        }
        for (id, session, workspace) in commands {
            if let Ok(Some(value)) = oc.session(&session).await {
                if value["id"] == session && value["location"]["directory"] == workspace {
                    ids.push(id);
                }
            }
        }
        // Endpoint never leaves the runner; hash is scoped to its identity.
        let id = format!(
            "{:x}",
            Sha256::digest(format!("{}/{endpoint}", args.id).as_bytes())
        );
        instances.push(OpenCodeInstance {
            id,
            runner_id: args.id,
            commands: ids,
            observed_unix_ms: 0,
        });
    }
    client
        .report_instances(args.id, registration, &ReportInstances { instances })
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/presence/event_candidates_tests.rs"]
mod event_candidates_tests;
