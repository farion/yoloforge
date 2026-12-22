//! Background repair of legacy archives. No view request invokes this work.
use crate::{Args,journal::Journal};
use anyhow::{Context,Result};
use factory_core::{RegistrationId,conversation_order::{ArchiveOrderRepair as Repair,ArchiveOrderReport as Report}};
use factory_opencode::OpenCodeClient;
use factory_protocol::client::FactoryClient;
use std::collections::BTreeMap;

fn captured_positions(messages:&[serde_json::Value])->Result<(BTreeMap<String,u64>,bool)> {
    let mut positions=BTreeMap::new();
    let mut captured=false;
    for (index,message) in messages.iter().enumerate() {
        if message["type"]==factory_core::PUBLICATION_ARCHIVE_TYPE {continue;}
        let Some(id)=message["id"].as_str() else {continue;};
        let mut original=message.clone();
        let native=factory_core::conversation_order::unwrap(&mut original).map_err(anyhow::Error::msg)?;
        captured|=native.is_none();
        positions.insert(id.to_owned(),native.unwrap_or(index as u64));
    }
    // Never mix native log sequences with ordinal offsets from an old capture.
    if captured {
        positions=messages.iter().enumerate().filter(|(_,m)|m["type"]!=factory_core::PUBLICATION_ARCHIVE_TYPE)
            .filter_map(|(i,m)|m["id"].as_str().map(|id|(id.to_owned(),i as u64))).collect();
    }
    Ok((positions,captured))
}

async fn observe(journal:Journal,args:&Args,job:&Repair)->Result<Report> {
    let mut positions=BTreeMap::new();
    if !job.message_ids.is_empty() {
        let client=OpenCodeClient::from_registration(args.opencode_registration.as_ref().context("Native order registration missing")?)?;
        if let Some(native)=client.message_positions(&job.session_id,&job.message_ids).await? {positions=native;}
        if positions.len()!=job.message_ids.len() {
            anyhow::ensure!(positions.is_empty(),"Native order source no longer contains every requested message");
            let captured=tokio::task::block_in_place(||->Result<_> {
                let mut command=Some(job.command_id);
                let mut visited=std::collections::BTreeSet::new();
                while let Some(id)=command {
                    anyhow::ensure!(visited.insert(id),"Repeated ordered archive continuation");
                    if journal.has_conversation_archive(id) {
                        for session in journal.conversation_archive(id)? {
                            let Some(batch)=session.archive.pending.filter(|batch|batch.session_id==job.session_id) else {continue;};
                            let (positions,captured)=captured_positions(&batch.messages)?;
                            if job.message_ids.iter().all(|id|positions.contains_key(id)) {return Ok((positions,captured));}
                        }
                    }
                    command=journal.record(id)?.and_then(|record|record.command.agent_spec)
                        .and_then(|spec|spec.continuation).map(|previous|previous.previous_command_id);
                }
                anyhow::bail!("Complete ordered capture does not contain every requested message")
            })
                .context("Native session and complete local ordered capture are unavailable")?;
            let (mut captured,captured_order)=captured;
            positions=job.message_ids.iter().filter_map(|id|captured.remove(id).map(|pos|(id.clone(),pos))).collect();
            anyhow::ensure!(positions.len()==job.message_ids.len(),"Complete ordered capture does not contain every requested message");
            return Ok(Report {session_id:job.session_id.clone(),positions,captured_order,error:None});
        }
    }
    Ok(Report {session_id:job.session_id.clone(),positions,captured_order:false,error:None})
}

pub(crate) async fn step(factory:&FactoryClient,journal:Journal,args:&Args,registration:RegistrationId)->Result<()> {
    let Some(job)=factory.pending_archive_order(args.id,registration).await? else {return Ok(());};
    let report=match observe(journal,args,&job).await {
        Ok(report)=>report,
        Err(error)=>{
            eprintln!("Conversation order source unavailable for {}: {error:#}",job.session_id);
            Report {session_id:job.session_id.clone(),positions:BTreeMap::new(),
                captured_order:false,error:Some(format!("{error:#}").chars().take(4000).collect())}
        },
    };
    anyhow::ensure!(factory.report_archive_order(args.id,registration,job.command_id,&report).await?,
        "Native order receipt missing");
    Ok(())
}

#[test]
fn legacy_complete_capture_restores_order_without_consulting_clocks_or_revision_sequences() {
    let messages=vec![
        serde_json::json!({"id":"old","time":{"created":999}}),
        serde_json::json!({"id":"tool","content":[{"type":"tool","state":{"status":"completed"}}]}),
        serde_json::json!({"id":"new","time":{"created":1}}),
        serde_json::json!({"id":"answer","time":null}),
    ];
    let (positions,captured)=captured_positions(&messages).unwrap();
    assert!(captured);
    assert_eq!([positions["old"],positions["tool"],positions["new"],positions["answer"]],[0,1,2,3]);
    let mut native=messages;
    for (i,message) in native.iter_mut().enumerate() {factory_core::conversation_order::wrap(message,10+i as u64*7);}
    let (positions,captured)=captured_positions(&native).unwrap();
    assert!(!captured);
    assert_eq!(positions["new"],24);
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn repair_reads_retained_capture_while_the_runner_owns_its_journal_lock() {
    use factory_core::*;
    use clap::Parser;
    use serde_json::json;
    let directory=tempfile::tempdir().unwrap();
    let runner=RunnerId::new();
    let journal=Journal::open(&directory.path().join("runner.sqlite3"),"http://localhost:7432",runner).unwrap();
    let command:RunnerCommand=serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1
    })).unwrap();
    let record=journal.receive(command.clone()).unwrap();
    let job=Repair {command_id:command.id,session_id:command.session_id(),
        message_ids:vec!["msg_first".into(),"msg_second".into()]};
    let mut archive=crate::archive::Cursor::default();
    archive.pending=Some(ArchiveBatch {session_id:job.session_id.clone(),revision:1,
        captured_unix_ms:1,final_scan_complete:true,messages:vec![
            json!({"id":"msg_first","type":"user","text":"first"}),
            json!({"id":"msg_second","type":"assistant","content":[]}),
        ]});
    journal.save_conversation_archive(&record,&[crate::journal::conversation_archive::Session {
        parent:None,title:"Retained".into(),archive,
    }]).unwrap();
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let registration=directory.path().join("registration.json");
    std::fs::write(&registration,json!({"url":format!("http://{}",listener.local_addr().unwrap()),"password":"test"}).to_string()).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,axum::Router::new()).await.unwrap()});
    let mut args=Args::parse_from(["runner","--id",&runner.to_string(),"--name","test","--server","http://localhost:7432"]);
    args.opencode_registration=Some(registration);
    assert!(Journal::open(journal.path(),&args.server,runner).is_err(),"The process lock must remain exclusive");
    let report=observe(journal.maintenance_lane().unwrap(),&args,&job).await.unwrap();
    assert!(report.captured_order);
    assert_eq!(report.positions["msg_first"],0);
    assert_eq!(report.positions["msg_second"],1);
    assert!(Journal::open(journal.path(),&args.server,runner).is_err(),"The reader must not unlock the running journal");
    server.abort();
}
