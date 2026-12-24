use crate::{journal::Journal, Args};
use anyhow::{ensure, Context, Result};
use factory_core::{agent_session_id, RegistrationId, RunnerCommand};
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::{ClientError, FactoryClient}, project_agents::{DeletionReport, SessionDeletion}};

pub(crate) async fn step(factory: &FactoryClient, journal: &Journal, args: &Args, registration: RegistrationId) -> Result<crate::maintenance_queues::Step> {
    let job = match factory.agent_session_deletion(args.id, registration).await {
        Ok(Some(job)) => job,
        // A Runner may be updated before the Factory. A plain 404 from an
        // older server is not a failed deletion job.
        Ok(None) => return Ok(crate::maintenance_queues::Step::Empty),
        Err(ClientError::Http { status: reqwest::StatusCode::NOT_FOUND, code: None, .. }) => {
            tokio::time::sleep(std::time::Duration::from_secs(20)).await;
            return Ok(crate::maintenance_queues::Step::Empty);
        },
        Err(error) => return Err(error.into()),
    };
    let Some(_claim) = journal.claim(None, job.root) else { return Ok(crate::maintenance_queues::Step::Busy); };
    let outcome = delete(journal, args, &job).await;
    factory.report_agent_session_deletion(args.id, registration, job.root, &DeletionReport {
        error: outcome.err().map(|e| format!(
            "Session {}: Löschung wartet. {e:#}. Runner-Zuordnung und OpenCode-Zugriff prüfen; offene Eingaben oder laufende Turns zuerst abschließen. Factory versucht es automatisch erneut.",
            agent_session_id(job.root))),
    }).await?;
    Ok(crate::maintenance_queues::Step::Completed)
}

async fn delete(journal: &Journal, args: &Args, job: &SessionDeletion) -> Result<()> {
    if !job.may_have_native_session { return Ok(()); }
    let record = tokio::task::block_in_place(|| -> Result<Option<crate::journal::Record>> {
        // A failed latest continuation is not the session's creation receipt.
        // Prefer the original root, including for non-Engineer controllers.
        let root = journal.record(job.root)?;
        if root.as_ref().is_some_and(|record| record.agent.is_some()) {
            return Ok(root);
        }
        let latest = journal.record(job.execution)?;
        if latest.as_ref().is_some_and(|record| record.agent.is_some()) || job.execution == job.root {
            Ok(latest)
        } else {
            Ok(root)
        }
    })?;
    delete_record(args, job, record).await
}

async fn delete_record(args: &Args, job: &SessionDeletion, record: Option<crate::journal::Record>) -> Result<()> {
    let Some(record) = record.filter(|record| record.agent.is_some()
        || !record.recovery_required && engineer_session_never_created(&record.command,
            record.agent.as_ref().map(|e| e.session_attempted))) else {
        return delete_without_journal(args, job).await;
    };
    ensure!(!record.recovery_required && record.command.runner_id == args.id
        && record.command.session_root() == job.root
        && (record.command.ownership_epoch == job.ownership_epoch
            || job.session_command.as_ref().is_some_and(|root| record.command.id == job.root
                && root.runner_id == record.command.runner_id && root.id == job.root
                && root.ownership_epoch == record.command.ownership_epoch)),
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

/// Do not invent execution receipts or re-enqueue an old command. Reconstruct
/// only the deletion scope from the Factory's original immutable root command.
/// The native API still checks owner, location, activity, inputs and children.
async fn delete_without_journal(args: &Args, job: &SessionDeletion) -> Result<()> {
    let command = job.session_command.as_ref()
        .context("Factory muss die ursprüngliche Session-Zuordnung liefern; Factory aktualisieren")?;
    validate_recovery_command(command, args.id, job.root)?;
    let effective = crate::setup::effective(args, command)?;
    let api = OpenCodeClient::from_registration(effective.opencode_registration.as_ref()
        .context("OpenCode-Registrierung fehlt; Runner-Zugang konfigurieren")?)?;
    // A confirmed 404 is complete even when the checkout and all local receipts
    // have gone. Never infer absence from a transport or authentication error.
    api.delete_idle_factory_session(&agent_session_id(job.root), &job.root.to_string(), |session|
        recovery_location_matches(command, &effective, session)).await
}

fn validate_recovery_command(command: &RunnerCommand, runner: factory_core::RunnerId,
    root: factory_core::CommandId) -> Result<()> {
    ensure!(command.id == root && command.session_root() == root && command.runner_id == runner
        && command.kind == factory_core::CommandKind::RunAgent
        && matches!(command.state, factory_core::CommandState::Succeeded | factory_core::CommandState::Failed),
        "Ursprünglicher Factory-Auftrag gehört nicht zu dieser beendeten Runner-Session");
    ensure!(command.agent_spec.as_ref().is_some_and(|spec|
        spec.profile.provider_id != factory_protocol::models::CLAUDE_AGENT_ACCESS),
        "Session-Provider unterstützt diese OpenCode-Bereinigung nicht");
    Ok(())
}

fn recovery_location_matches(command: &RunnerCommand, args: &Args, session: &serde_json::Value) -> bool {
    let Some(directory) = session["location"]["directory"].as_str() else { return false; };
    let actual = std::path::Path::new(directory);
    if !actual.is_absolute() { return false; }
    if command.agent_spec.as_ref().is_some_and(|spec| spec.role == factory_protocol::releases::AGENT_ROLE) {
        return command.workspace_spec.as_ref().and_then(|spec| spec.setup.as_ref())
            .is_some_and(|setup| {
                let expected = std::path::Path::new(&setup.repository_path);
                expected.is_absolute() && (actual == expected
                    || actual.canonicalize().ok().zip(expected.canonicalize().ok()).is_some_and(|(a,b)| a == b))
            });
    }
    args.workspace_root.as_ref().is_some_and(|root| root.is_absolute()
        && crate::workspace::expected_paths(command, root).iter().any(|expected| actual == expected))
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

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use factory_core::{CommandId, RunnerId, StreamId};
    use serde_json::json;

    fn command() -> RunnerCommand {
        serde_json::from_value(json!({
            "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
            "ownership_epoch":1, "kind":"run_agent", "state":"failed", "created_unix_ms":1,
            "agent_spec":{"role":"orchestrator","prompt":"test","profile":factory_core::ExecutionProfile::default()}
        })).unwrap()
    }

    #[test]
    fn cleanup_recovery_requires_the_original_terminal_runner_command() {
        let original = command();
        let validate = |c: &RunnerCommand| validate_recovery_command(c, original.runner_id, original.id);
        assert!(validate(&original).is_ok());
        let mut foreign = original.clone();
        foreign.runner_id = RunnerId::new();
        assert!(validate(&foreign).is_err());
        foreign = original.clone();
        foreign.id = CommandId::new();
        assert!(validate(&foreign).is_err());
        for state in [factory_core::CommandState::Pending, factory_core::CommandState::Accepted] {
            foreign = original.clone();
            foreign.state = state;
            assert!(validate(&foreign).is_err());
        }
        foreign = original.clone();
        foreign.agent_spec.as_mut().unwrap().profile.provider_id = factory_protocol::models::CLAUDE_AGENT_ACCESS.into();
        assert!(validate(&foreign).is_err());
    }

    /// HTTP fixture only: no journal database or Factory process is started.
    #[tokio::test]
    async fn cleanup_without_journal_recovers_scope_and_completes_missing_sessions_safely() {
        use axum::{extract::{Path, State}, http::StatusCode, response::IntoResponse,
            routing::get, Json, Router};
        use std::sync::{Arc, Mutex};
        #[derive(Default)]
        struct Native {
            session: Option<serde_json::Value>,
            active: bool,
            input: bool,
            children: bool,
            unavailable: bool,
            deletes: usize,
        }
        let native = Arc::new(Mutex::new(Native::default()));
        let router = Router::new()
            .route("/api/session/active", get(|State(s): State<Arc<Mutex<Native>>>| async move {
                let s = s.lock().unwrap();
                let active = s.active.then(|| (s.session.as_ref().unwrap()["id"].as_str().unwrap().to_owned(), json!({})));
                Json(json!({"data":active.into_iter().collect::<std::collections::BTreeMap<_,_>>()}))
            }))
            .route("/api/session/{id}", get(|State(s): State<Arc<Mutex<Native>>>| async move {
                let s = s.lock().unwrap();
                if s.unavailable { return StatusCode::SERVICE_UNAVAILABLE.into_response(); }
                match &s.session {
                    Some(session) => Json(json!({"data":session})).into_response(),
                    None => StatusCode::NOT_FOUND.into_response(),
                }
            }).delete(|State(s): State<Arc<Mutex<Native>>>| async move {
                let mut s = s.lock().unwrap();
                s.deletes += 1;
                s.session = None;
                StatusCode::NO_CONTENT
            }))
            .route("/api/session/{id}/{kind}", get(|State(s): State<Arc<Mutex<Native>>>,
                Path((_id, _kind)): Path<(String,String)>| async move {
                Json(json!({"data":if s.lock().unwrap().input {vec![json!({"id":"input"})]} else {vec![]}}))
            }))
            .route("/api/session", get(|State(s): State<Arc<Mutex<Native>>>| async move {
                Json(json!({"data":if s.lock().unwrap().children {vec![json!({"id":"child"})]} else {vec![]},
                    "cursor":{"next":null}}))
            })).with_state(native.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let dir = tempfile::tempdir().unwrap();
        let registration = dir.path().join("registration.json");
        std::fs::write(&registration, json!({"url":endpoint,"password":"test"}).to_string()).unwrap();
        let command = command();
        let args = Args::parse_from(["factory-runner","--id",&command.runner_id.to_string(),"--name","test",
            "--opencode-registration", registration.to_str().unwrap(),"--workspace-root",dir.path().to_str().unwrap()]);
        let job = SessionDeletion {root:command.id, execution:command.id, ownership_epoch:1,
            may_have_native_session:true, session_command:Some(command.clone())};
        let session = json!({"id":agent_session_id(command.id),"metadata":{"factory_command":command.id.to_string()},
            "location":{"directory":crate::workspace::expected_paths(&command, dir.path())[0]}});
        for _ in 0..2 {
            delete_record(&args, &job, None).await.unwrap(); // already gone, no journal or checkout needed
        }
        for scenario in ["foreign", "location", "active", "input", "children", "unavailable"] {
            {
                let mut s = native.lock().unwrap();
                *s = Native {session:Some(session.clone()), ..Default::default()};
                match scenario {
                    "foreign" => s.session.as_mut().unwrap()["metadata"]["factory_command"] = json!("foreign"),
                    "location" => s.session.as_mut().unwrap()["location"]["directory"] = json!("/foreign"),
                    "active" => s.active = true,
                    "input" => s.input = true,
                    "children" => s.children = true,
                    "unavailable" => s.unavailable = true,
                    _ => unreachable!(),
                }
            }
            assert!(delete_record(&args, &job, None).await.is_err(), "{scenario}");
            assert_eq!(native.lock().unwrap().deletes, 0, "{scenario}");
        }
        *native.lock().unwrap() = Native {session:Some(session.clone()), ..Default::default()};
        for _ in 0..2 { delete_record(&args, &job, None).await.unwrap(); }
        assert_eq!(native.lock().unwrap().deletes, 1);
        let mut stale = job.clone();
        stale.session_command = None;
        assert!(delete_record(&args, &stale, None).await.is_err());
        assert!(!recovery_location_matches(&command, &args, &json!({"location":{"directory":"relative"}})));
        server.abort();
    }
}
