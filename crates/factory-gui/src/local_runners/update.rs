//! Headless deployment entry point; retain the normal catalog and control protocol.
use super::*;

pub(super) fn restart_confirmed(
    endpoint: &factory_platform::runner_control::Endpoint,
    expected: Option<InstanceId>,
) -> bool {
    expected.is_none_or(|expected| {
        endpoint.instance_id.as_deref() == Some(expected.to_string().as_str())
    })
}

fn update_runners(runners: Vec<LocalRunner>) -> impl Iterator<Item = LocalRunner> {
    runners.into_iter().filter(|runner| {
        !runner.removed
            && !runner.removing
            && runner.server != crate::persistence::LOCAL_FACTORY_URL
    })
}

fn restart_result(outcome: Outcome) -> Result<()> {
    match outcome {
        Outcome::Finished(_) => Ok(()),
        Outcome::Failed { diagnostic, .. } => bail!("{diagnostic}"),
        Outcome::Waiting(message) | Outcome::ClaudeConsentSaved(message) => bail!("{message}"),
        Outcome::RetryRestore { server } => bail!("Runner restart waiting for {server}"),
    }
}

pub(crate) fn restart_after_update() -> Result<()> {
    let runners: Vec<_> = update_runners(load()?).collect();
    ensure!(
        !runners.is_empty(),
        "No desktop-managed remote runner is configured"
    );
    tokio::runtime::Runtime::new()?.block_on(async {
        for runner in runners {
            restart_result(perform_restart(&runner.server, runner.id).await.outcome)?;
        }
        Ok(())
    })
}

#[cfg(test)]
#[path = "../../tests/unit/local_runners/update.rs"]
mod tests;
