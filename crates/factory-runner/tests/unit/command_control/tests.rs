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
