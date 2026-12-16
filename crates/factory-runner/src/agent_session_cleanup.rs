use crate::{journal::Journal, Args};
use anyhow::{ensure, Context, Result};
use factory_core::{agent_session_id, RegistrationId, RunnerCommand};
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::{ClientError, FactoryClient}, project_agents::{DeletionReport, SessionDeletion}};

pub(crate) async fn step(factory: &FactoryClient, journal: &Journal, args: &Args, registration: RegistrationId) -> Result<()> {
    let job = match factory.agent_session_deletion(args.id, registration).await {
        Ok(Some(job)) => job,
        // A Runner may be updated before the Factory. A plain 404 from an
        // older server is not a failed deletion job.
        Ok(None) | Err(ClientError::Http { status: reqwest::StatusCode::NOT_FOUND, code: None, .. }) => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let Some(_claim) = journal.claim(None, job.root) else { return Ok(()); };
    let outcome = delete(journal, args, &job).await;
    factory.report_agent_session_deletion(args.id, registration, job.root, &DeletionReport {
        error: outcome.err().map(|e| e.to_string()),
    }).await?;
    Ok(())
}

async fn delete(journal: &Journal, args: &Args, job: &SessionDeletion) -> Result<()> {
    if !job.may_have_native_session { return Ok(()); }
    let record = tokio::task::block_in_place(|| {
        let latest = journal.record(job.execution)?;
        if latest.as_ref().is_some_and(|record| record.agent.is_some()) || job.execution == job.root {
            Ok(latest)
        } else {
            journal.record(job.root)
        }
    })?
        .context("Runner-Journal für diese OpenCode-Session fehlt")?;
    ensure!(!record.recovery_required && record.command.runner_id == args.id
        && record.command.session_root() == job.root && record.command.ownership_epoch == job.ownership_epoch,
        "Runner-Journal stimmt nicht mit der Session-Zuordnung überein");
    if record.command.agent_spec.as_ref().is_some_and(|spec| spec.profile.provider_id == factory_protocol::models::CLAUDE_AGENT_ACCESS) {
        anyhow::bail!("Diese Session liegt im Claude-Agent-Runtime-Speicher, nicht in OpenCode");
    }
    if engineer_session_never_created(&record.command, record.agent.as_ref().map(|execution| execution.session_attempted)) {
        return Ok(());
    }
    let execution = record.agent.as_ref().context("OpenCode-Lauf fehlt im Runner-Journal")?;
    let effective = crate::setup::effective(args, &record.command)?;
    let api = OpenCodeClient::from_registration(effective.opencode_registration.as_ref().context("OpenCode-Registrierung fehlt")?)?;
    ensure!(api.endpoint() == execution.endpoint, "OpenCode-Endpunkt des Laufs ist nicht verbunden");
    api.delete_idle_factory_session(&agent_session_id(job.root), &job.root.to_string(), |session|
        execution.matches_session_directory(&record.command, session)).await
}

fn engineer_session_never_created(command: &RunnerCommand, session_attempted: Option<bool>) -> bool {
    // The Engineer can replace a root after a failure before session creation.
    // Only the identity-checked original record, saved before creation, can
    // establish that no create call was made. A continuation cannot do so.
    command.id == command.session_root()
        && command.agent_spec.as_ref().is_some_and(|spec| spec.role == factory_protocol::releases::AGENT_ROLE)
        && session_attempted != Some(true)
}

#[test]
fn engineer_cleanup_skips_native_delete_only_for_an_unstarted_root() {
    use factory_core::{CommandId, ExecutionProfile, RunnerId, SessionContinuation, StreamId};
    use serde_json::json;

    let mut command: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"failed", "created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::releases::AGENT_ROLE,"prompt":"Engineer", "profile":ExecutionProfile::default()}
    })).unwrap();
    assert!(engineer_session_never_created(&command, None));
    assert!(engineer_session_never_created(&command, Some(false)));
    assert!(!engineer_session_never_created(&command, Some(true)));

    let root = command.id;
    command.id = CommandId::new();
    command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation { root_command_id: root, previous_command_id: root });
    assert!(!engineer_session_never_created(&command, None));
    assert!(!engineer_session_never_created(&command, Some(false)));
}
