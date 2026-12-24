//! Stop reconciliation precedes both native execution and Git-only publication.
use crate::{agent, archive, compaction, containment, journal::{Journal, Record}, Args};
use anyhow::Result;
use factory_core::*;
use factory_protocol::{client::FactoryClient, *};

pub(crate) fn terminal_ack(record:&mut Record,ack:&RunnerCommand)->bool {
    if !matches!(ack.state,CommandState::Succeeded|CommandState::Failed) {return false;}
    // Keep an already produced local result/snapshot even when the Factory
    // closed the command independently. The server result stays on command.
    if record.result.is_none() {record.result=ack.result.clone();}
    record.command=ack.clone();
    record.reported=true;
    true
}

pub(crate) async fn deliver_retained(client:&FactoryClient,journal:&Journal,mut record:Record,
    args:&Args,registration:RegistrationId)->Result<()> {
    let ack=client.acknowledge(record.command.runner_id,registration,record.command.id,&AckCommand {
        request_id:record.ack_request,ownership_epoch:record.command.ownership_epoch,
    }).await?;
    if terminal_ack(&mut record,&ack) {
        tokio::task::block_in_place(||journal.save(&record))?;
        return Ok(());
    }
    record.command=ack;
    crate::report(client,journal,registration,record,args).await
}

pub(crate) async fn reconcile(client: &FactoryClient, journal: &Journal, record: &mut Record,
    args: &Args, registration: RegistrationId,
    live_output: &std::collections::HashMap<CommandId, factory_opencode::LiveOutput>) -> Result<bool> {
    if record.command.kind != CommandKind::RunAgent { return Ok(false); }
    containment::publish_binding(client, journal, record, registration).await?;
    if containment::control(client, journal, record, args, registration).await? { return Ok(true); }
    let Some(control) = client.runner_control(args.id, registration, record.command.id,
        record.command.ownership_epoch).await?
        .filter(|control| control.state != PauseState::Released && control.command_id == Some(record.command.id))
    else { return Ok(false); };
    if record.agent.as_ref().is_some_and(|agent| agent.prompt_attempted && agent.runtime.is_some()) {
        containment::control(client, journal, record, args, registration).await?;
        return Ok(true);
    }
    let (state, mut summary, native_session) = match agent::pause(journal, record, args).await {
        Ok(result) => result,
        Err(error) => {
            client.observe_agent_report(args.id, registration, record.command.id, &ObserveAgentReport {
                ownership_epoch:record.command.ownership_epoch,
                recovery:Some(AgentRecoveryAction::ControlFailure),
                progress:AgentProgress {session_id:record.command.session_id(),message_id:agent_message_id(record.command.id),
                    phase:AgentPhase::Unknown,summary:format!("Der angeforderte Session-Stopp konnte nicht verarbeitet werden: {error:#}")},
            }).await?;
            return Err(error);
        },
    };
    if crate::publication::is_approved_publication(&record.command) && !native_session {
        summary="Git publication held before the next attempt; retained snapshot and pending result are unchanged".into();
    }
    if native_session {
        compaction::process(client, journal, record, args, registration, false).await?;
        if agent::capture(record, args).await.is_ok() {
            tokio::task::block_in_place(|| journal.save(record))?;
        }
        crate::sync_excerpt(client, registration, record).await?;
        archive::step_with_live_output(client, journal, record, args, registration,
            live_output.get(&record.command.id)).await?;
    }
    let reported = client.report_control(args.id, registration, record.command.id, &ReportControl {
        native_session_present:(state == PauseState::SessionInterrupted).then_some(native_session),
        proof:None,control_request:control.request_id,ownership_epoch:record.command.ownership_epoch,state,summary,
    }).await;
    if matches!(&reported, Err(client::ClientError::Http {code:Some(ErrorCode::WorkConflict|ErrorCode::WorkOwnershipChanged),..})) {
        let latest = client.runner_control(args.id, registration, record.command.id, record.command.ownership_epoch).await?;
        if latest.is_some_and(|latest| latest.request_id != control.request_id || latest.state == PauseState::Released) {
            // A newer control superseded this observation while it was in flight.
            // Leave all execution/result receipts untouched and process it next pass.
            return Ok(true);
        }
    }
    reported?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Json, Router};
    use clap::Parser;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    #[test]
    fn terminal_ack_confirms_server_state_without_discarding_an_existing_local_result() {
        let command:RunnerCommand=serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        let local=CommandOutput::Agent {agent:AgentProgress {session_id:command.session_id(),
            message_id:agent_message_id(command.id),phase:AgentPhase::Succeeded,summary:"Retained local work".into()}};
        let mut record:Record=serde_json::from_value(json!({"command":command,"ack_request":RequestId::new(),
            "result_request":RequestId::new(),"result":local,"reported":false})).unwrap();
        assert!(!terminal_ack(&mut record,&command));
        let mut completed=command;
        completed.state=CommandState::Failed;
        completed.result=Some(CommandOutput::Agent {agent:AgentProgress {session_id:completed.session_id(),
            message_id:agent_message_id(completed.id),phase:AgentPhase::Failed,summary:"Command closed by Factory".into()}});
        assert!(terminal_ack(&mut record,&completed));
        assert_eq!(record.result,Some(local));
        assert_eq!(record.command.result,completed.result);
        assert!(record.reported);
    }

    #[tokio::test(flavor="multi_thread",worker_threads=2)]
    async fn pausing_git_only_merger_is_held_without_start_publication_or_native_requests() {
        let temp = tempfile::tempdir().unwrap();
        let runner = RunnerId::new();
        let source = CommandId::new();
        let command:RunnerCommand = serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":"merger","prompt":format!("{DIRECT_MERGE_PREFIX}{source}"),"profile":ExecutionProfile::default()}
        })).unwrap();
        assert!(crate::publication::is_approved_publication(&command));
        let control = StreamControl {stream_id:command.stream_id,request_id:RequestId::new(),command_id:Some(command.id),
            action:ControlAction::Pause,state:PauseState::Requested,summary:"Stop requested".into(),
            previous_status:StreamState::Running,proof:None,retry:None};
        let received = Arc::new(Mutex::new(Vec::new()));
        let reports = received.clone();
        let served_control = control.clone();
        let acknowledged = command.clone();
        // All other routes deliberately return 404: reconciliation must neither
        // authorize a model start nor submit an integration or touch OpenCode.
        let app = Router::new().route("/v1/runners/{runner}/commands/{id}/control",
            get(move || { let control=served_control.clone(); async move {Json(Some(control))} })
            .post(move |Json(report):Json<ReportControl>| {
                let reports=reports.clone();
                let mut control=control.clone();
                async move { control.state=report.state;reports.lock().unwrap().push(report);Json(control) }
            }))
            .route("/v1/runners/{runner}/commands/{id}/ack",
                axum::routing::post(move || {let command=acknowledged.clone();async move {Json(command)}}))
            .route("/v1/runners/{runner}/commands/{id}/termination",get(||async {Json(None::<RuntimeTermination>)}));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let args=Args::parse_from(["runner","--id",&runner.to_string(),"--name","test","--server",&endpoint]);
        let path=temp.path().join("journal");
        let journal=Journal::open(&path,&endpoint,runner).unwrap();
        let mut record=journal.receive(command.clone()).unwrap();
        // This is an existing admitted journal entry, not an accepted command
        // recovered onto a machine which never received it.
        record.recovery_required=false;
        let factory=FactoryClient::new(&endpoint,"test-command-control-token-at-least-32").unwrap();
        for result in [None,Some(CommandOutput::Agent {agent:AgentProgress {
            session_id:command.session_id(),message_id:agent_message_id(command.id),phase:AgentPhase::Succeeded,
            summary:"Locally saved result".into(),
        }})] {
            record.result=result.clone();
            journal.save(&record).unwrap();
            if result.is_some() {
                deliver_retained(&factory,&journal,record.clone(),&args,RegistrationId::new()).await.unwrap();
            } else {
                assert_eq!(crate::process_command(&factory,&journal,&args,RegistrationId::new(),
                    &crate::health::Health::default(),&crate::startup::Readiness::default(),
                    &mut Default::default(),command.clone()).await.unwrap(),crate::dispatch::PassState::Waiting);
            }
            record=journal.record(command.id).unwrap().unwrap();
            assert_eq!(record.result,result,"A pause must not discard a pending result");
            assert!(record.agent.is_none());
            assert!(!record.reported);
        }
        assert_eq!(received.lock().unwrap().len(),2);
        for report in received.lock().unwrap().iter() {
            assert_eq!(report.state,PauseState::HeldBeforeExecution);
            assert!(report.proof.is_none());
        }
        drop(journal);
        let journal=Journal::open(&path,&endpoint,runner).unwrap();
        assert!(journal.record(command.id).unwrap().unwrap().result.is_some());
        server.abort();
    }
}
